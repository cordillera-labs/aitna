//! The review of each OPTION of a pick (`param handle: Solid in <knob, lever> = knob`).
//!
//! The review of a program sees one option of each pick: the one of the build. This module
//! builds and reviews the model once more for each OTHER option, one pick at a time, with the
//! other params as they are. It does not build the pairs of two picks: the count of the builds
//! is the sum of the options and not their product.
//!
//! It does the same for each `loadout` of the shape, which is a whole model: the values of the list,
//! and each other param at its default. A review of a build with values of its own leaves them out.
//!
//! A row that the build itself has is not repeated, so the answer holds what an option adds.
//! An option that changes materials alone adds nothing, so it is not built ([`Common::form`]).
//! The reviews run beside each other and share the shapes of the parts ([`Shapes`]); the rows
//! come in the order of the options.
//! `aitna/bpy/render.py::option_advisories` is the reference side.

use std::path::Path;

use serde_json::{json, Map, Value};

use super::{review_with, shapes, Advisory, Motion, Options, Review, Shapes, Tier};
use crate::modules::Resolver;
use crate::picks;

/// A model that is not the build: another option of one pick, or a loadout.
#[derive(Clone, Debug, PartialEq)]
pub enum Other {
    Option { param: String, option: String },
    Loadout(crate::ir::LoadoutRec),
}

/// The review of one [`Other`].
pub struct OptionReview {
    pub of: Other,
    /// The advisories that the build does not have.
    pub advisories: Vec<Advisory>,
    /// Why the option does not build.
    pub error: Option<String>,
}

impl OptionReview {
    pub fn to_json(&self) -> Value {
        let (mut out, with) = match &self.of {
            Other::Option { param, option } => (json!({ "param": param, "option": option }), format!("`{param}` = `{option}`")),
            Other::Loadout(l) => (json!({ "loadout": l.name }), format!("the loadout `{}`", l.name)),
        };
        let row = |a: &Advisory| json!({
            "code": a.code, "stage": a.stage(), "parts": a.parts, "msg": format!("with {with}: {}", a.msg),
        });
        out["error"] = json!(self.error);
        out["advisories"] = self.advisories.iter().map(row).collect::<Vec<_>>().into();
        out
    }
}

/// [`super::Early`], with the name of the shape.
pub type EarlyBuild<'a> = Option<&'a dyn Fn(&str, Review)>;

/// What to review: the inputs of [`picks::open`], and the tier.
pub struct Target<'a> {
    pub src: &'a str,
    pub path: &'a str,
    pub shape: Option<&'a str>,
    pub values: &'a str,
    pub base_dir: Option<&'a Path>,
    pub resolver: &'a Resolver,
    pub tier: Tier,
    pub opts: Options,
    /// The shapes of the review of the build, or none yet.
    pub shapes: &'a Shapes,
}

/// The part of a [`Target`] that each review shares, and that can go to another thread.
#[derive(Clone, Copy)]
struct Common<'a> {
    src: &'a str,
    path: &'a str,
    shape: Option<&'a str>,
    base_dir: Option<&'a Path>,
    tier: Tier,
    opts: Options,
    shapes: &'a Shapes,
}

impl Common<'_> {
    /// The review, and the name of the shape that it is of.
    fn run(
        &self,
        values: &Map<String, Value>,
        resolver: &Resolver,
        early: EarlyBuild<'_>,
    ) -> Result<(String, Review), String> {
        let text = Value::Object(values.clone()).to_string();
        let b = picks::open(self.src, self.path, self.shape, &text, self.base_dir, resolver)
            .map_err(|e| e.to_string())?;
        let (shape, body) = crate::ide::pick_shape(&b.program, self.path, self.shape)?;
        let compile = || {
            crate::compile::compile_static_with_params(
                shape, body, self.src, Some(self.path), &b.params, &b.program, self.base_dir, &b.resolver,
            )
        };
        let ((ir, reads), declines) = crate::seat_declines::collect(|| crate::frame_reads::collect(compile));
        let ir = ir?;
        let motion = Motion {
            shape,
            body,
            src: self.src,
            source: Some(self.path),
            params: &b.params,
            program: &b.program,
            base_dir: self.base_dir,
            resolver: &b.resolver,
            reads: Some(&reads),
        };
        let tell = early.map(|f| move |r: Review| f(shape, r));
        let early = tell.as_ref().map(|f| f as &dyn Fn(Review));
        let out = review_with(&ir, body, self.tier, &declines, Some(&motion), self.opts, self.shapes, early);
        Ok((shape.to_string(), out))
    }

    /// The compiled asset without what no rule of the review reads: the materials and the
    /// values of the params. Two options with one form have one review.
    fn form(&self, values: &Map<String, Value>, resolver: &Resolver) -> Result<Value, String> {
        let text = Value::Object(values.clone()).to_string();
        let b = picks::open(self.src, self.path, self.shape, &text, self.base_dir, resolver)
            .map_err(|e| e.to_string())?;
        let (shape, body) = crate::ide::pick_shape(&b.program, self.path, self.shape)?;
        let mut ir = crate::compile::compile_static_with_params(
            shape, body, self.src, Some(self.path), &b.params, &b.program, self.base_dir, &b.resolver,
        )?;
        ir.param_values.clear();
        for f in ir.finishes.iter_mut().filter_map(Value::as_object_mut) {
            f.remove("material");
        }
        serde_json::to_value(&ir).map_err(|e| e.to_string())
    }

    /// The model `other` in the place of the build with `values`.
    fn option(&self, other: &Other, values: &Map<String, Value>, resolver: &Resolver, base: &[Advisory]) -> OptionReview {
        let v = match other {
            Other::Option { param, option } => {
                let mut v = values.clone();
                v.insert(param.clone(), json!(option));
                v
            }
            Other::Loadout(l) => l.values.clone().into_iter().collect(),
        };
        let of = other.clone();
        let same = matches!((self.form(values, resolver), self.form(&v, resolver)), (Ok(a), Ok(b)) if a == b);
        if same {
            return OptionReview { of, advisories: Vec::new(), error: None };
        }
        let (advisories, error) = match self.run(&v, resolver, None) {
            Ok((_, r)) => (r.advisories.into_iter().filter(|a| !base.contains(a)).collect(), None),
            Err(e) => (Vec::new(), Some(e)),
        };
        OptionReview { of, advisories, error }
    }
}

impl<'a> Target<'a> {
    fn common(&self) -> Common<'a> {
        let Target { src, path, shape, base_dir, tier, opts, shapes, .. } = *self;
        Common { src, path, shape, base_dir, tier, opts, shapes }
    }

    /// The review of the build itself, and the name of the shape that it is of.
    /// `early` gets the name and the rows that are there before the end ([`super::Early`]).
    pub fn build(&self, early: EarlyBuild<'_>) -> Result<(String, Review), String> {
        self.common().run(&picks::values_from_json(self.values)?, self.resolver, early)
    }

    fn others(&self) -> (Map<String, Value>, Vec<Other>) {
        let values = picks::values_from_json(self.values).unwrap_or_default();
        if self.tier == Tier::Off {
            return (values, Vec::new());
        }
        let options = picks::other_options(self.src, self.path, self.shape, &values);
        let mut others: Vec<Other> = options.into_iter().map(|(param, option)| Other::Option { param, option }).collect();
        if values.is_empty() {
            let all = crate::compile::loadouts(self.src, self.path, self.shape, self.base_dir, self.resolver);
            others.extend(all.unwrap_or_default().into_iter().map(Other::Loadout));
        }
        (values, others)
    }

    /// How many other models there are: the number of the rows of [`Target::options`].
    pub fn count(&self) -> usize {
        self.others().1.len()
    }

    /// The row `at` of [`Target::options`], for a caller that shows each row when it is there.
    pub fn option(&self, base: &[Advisory], at: usize) -> Option<OptionReview> {
        let (values, others) = self.others();
        Some(self.common().option(others.get(at)?, &values, self.resolver, base))
    }

    /// Review each other option of each pick, and each loadout. `base` is the review of the build itself.
    pub fn options(&self, base: &[Advisory]) -> Vec<OptionReview> {
        let (values, others) = self.others();
        let common = self.common();
        let one = |other: &Other, resolver: &Resolver| common.option(other, &values, resolver, base);
        if !self.resolver.prepared.is_empty() {
            return others.iter().map(|o| one(o, self.resolver)).collect();
        }
        // A resolver with prepared modules cannot go to another thread, and this one has
        // none: each job makes its own from the other three fields.
        let Resolver { import_root, overlays, library, prepared: _ } = self.resolver;
        shapes::map_on_all_cores(&others, |other| {
            let own = Resolver {
                import_root: import_root.clone(),
                overlays: overlays.clone(),
                library: *library,
                prepared: Default::default(),
            };
            one(other, &own)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "pin = cube(0.2)\nbar = cube((3, 0.2, 0.2))\nmodel = shape {\n  \
        param p: Solid in <pin, bar> = pin\n  part a = p\n  part b = cube(0.2) |> move((1.2, 0, 0))\n}\n";

    fn run(values: &str) -> Vec<OptionReview> {
        let (none, shapes) = (Resolver::default(), Shapes::default());
        let t = Target {
            src: SRC, path: "model.aitna", shape: None, values, base_dir: None, resolver: &none,
            tier: Tier::Animation, opts: Options::default(), shapes: &shapes,
        };
        let base = t.build(None).unwrap().1.advisories;
        let out = t.options(&base);
        // one at a time gives the same rows
        assert_eq!(t.count(), out.len());
        assert!(t.option(&base, out.len()).is_none());
        for (at, o) in out.iter().enumerate() {
            assert_eq!(t.option(&base, at).unwrap().to_json(), o.to_json());
        }
        out
    }

    #[test]
    fn a_row_that_an_option_adds_names_the_option() {
        let out = run("");
        assert_eq!(out.len(), 1);
        let option = |o: &str| Other::Option { param: "p".into(), option: o.into() };
        assert_eq!(out[0].of, option("bar"));
        let j = out[0].to_json();
        let rows = j["advisories"].as_array().unwrap();
        assert!(rows.iter().any(|a| a["code"] == "W-OVERLAP"), "{j}");
        assert!(rows.iter().all(|a| a["msg"].as_str().unwrap().starts_with("with `p` = `bar`: ")), "{j}");
        // the build of the other option has the row, so the option of the default adds none of it
        let out = run("{\"p\": \"bar\"}");
        assert_eq!(out[0].of, option("pin"));
        assert!(out[0].advisories.iter().all(|a| a.code != "W-OVERLAP"));
    }

    /// Each loadout is a model: its row has what the model with the defaults does not have. A build
    /// with values of its own has no such rows.
    #[test]
    fn a_loadout_is_reviewed_as_a_model() {
        let src = SRC.replace("  part a", "  param x: distance in 0..2 = 1.2\n  loadout wide = [x = 1.3, p = bar]\n  loadout plain = [x = 1.2]\n  part a").replace("1.2, 0, 0", "x, 0, 0");
        let (none, shapes) = (Resolver::default(), Shapes::default());
        let rows = |values: &str| -> Vec<Value> {
            let t = Target {
                src: &src, path: "model.aitna", shape: None, values, base_dir: None, resolver: &none,
                tier: Tier::Animation, opts: Options::default(), shapes: &shapes,
            };
            let base = t.build(None).unwrap().1.advisories;
            t.options(&base).iter().map(OptionReview::to_json).filter(|r| r.get("loadout").is_some()).collect()
        };
        let r = rows("");
        assert_eq!((&r[0]["loadout"], &r[1]["loadout"]), (&json!("wide"), &json!("plain")));
        assert!(r[0]["advisories"][0]["msg"].as_str().unwrap().starts_with("with the loadout `wide`: "), "{r:?}");
        assert_eq!(r[1]["advisories"], json!([]));
        assert!(rows("{\"x\": 1}").is_empty());
    }

    /// A pick of a colour or of a material does not change the form. A pick that also moves a
    /// piece does.
    #[test]
    fn an_option_that_changes_a_material_has_the_form_of_the_build() {
        let same = |part: &str| {
            let src = format!(
                "let red: Vec3 = (0.5, 0, 0)\nlet blue: Vec3 = (0, 0, 0.5)\nm = shape {{\n  \
                 param c: Vec3 in <red, blue> = red\n  part a = {part}\n  \
                 finish a with: material(base_colour: c)\n}}\n"
            );
            let (none, shapes) = (Resolver::default(), Shapes::default());
            let t = Target {
                src: &src, path: "m.aitna", shape: None, values: "", base_dir: None, resolver: &none,
                tier: Tier::Animation, opts: Options::default(), shapes: &shapes,
            };
            let pick = |c: &str| t.common().form(json!({ "c": c }).as_object().unwrap(), &none).unwrap();
            pick("red") == pick("blue")
        };
        assert!(same("cube(0.2)"));
        assert!(!same("cube(0.2) |> move(c)"));
    }

    #[test]
    fn a_directive_for_another_option_is_not_an_unused_one() {
        let none = Resolver::default();
        let codes = |src: &str| {
            let shapes = Shapes::default();
            let t = Target {
                src, path: "model.aitna", shape: None, values: "", base_dir: None, resolver: &none,
                tier: Tier::Animation, opts: Options::default(), shapes: &shapes,
            };
            // an answer before the last one leaves the question open
            let early = |_: &str, r: Review| assert!(r.advisories.iter().all(|a| a.code != "W-IGNORE"));
            t.build(Some(&early)).unwrap().1.advisories.into_iter().map(|a| a.code).collect::<Vec<_>>()
        };
        let src = SRC.replace("part a = p", "part a = p  # aitna-ignore: W-OVERLAP");
        assert!(!codes(&src).contains(&"W-IGNORE".to_string()));
        let plain = src.replace("  param p: Solid in <pin, bar> = pin\n", "").replace("= p ", "= pin ");
        assert!(codes(&plain).contains(&"W-IGNORE".to_string()));
    }
}
