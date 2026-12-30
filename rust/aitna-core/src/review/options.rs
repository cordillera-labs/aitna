//! The review of each OPTION of a pick (`param handle: Solid in <knob, lever> = knob`).
//!
//! The review of a program sees one option of each pick: the one of the build. This module
//! builds and reviews the model once more for each OTHER option, one pick at a time, with the
//! other params as they are. It does not build the pairs of two picks: the count of the builds
//! is the sum of the options and not their product.
//!
//! A row that the build itself has is not repeated, so the answer holds what an option adds.
//! An option that changes materials alone adds nothing, so it is not built ([`Target::form`]).
//! `aitna/bpy/render.py::option_advisories` is the reference side.

use std::path::Path;

use serde_json::{json, Map, Value};

use super::{review, Advisory, Motion, Options, Tier};
use crate::modules::Resolver;
use crate::picks;

/// One option that is not the option of the build.
pub struct OptionReview {
    pub param: String,
    pub option: String,
    /// The advisories that the build does not have.
    pub advisories: Vec<Advisory>,
    /// Why the option does not build.
    pub error: Option<String>,
}

impl OptionReview {
    pub fn to_json(&self) -> Value {
        json!({
            "param": self.param,
            "option": self.option,
            "error": self.error,
            "advisories": self.advisories.iter().map(|a| json!({
                "code": a.code,
                "stage": a.stage(),
                "parts": a.parts,
                "msg": format!("with `{}` = `{}`: {}", self.param, self.option, a.msg),
            })).collect::<Vec<_>>(),
        })
    }
}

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
}

impl Target<'_> {
    fn run(&self, values: &Map<String, Value>) -> Result<Vec<Advisory>, String> {
        let text = Value::Object(values.clone()).to_string();
        let b = picks::open(self.src, self.path, self.shape, &text, self.base_dir, self.resolver)
            .map_err(|e| e.to_string())?;
        let (shape, body) = crate::ide::pick_shape(&b.program, self.path, self.shape)?;
        let (ir, declines) = crate::seat_declines::collect(|| {
            crate::compile::compile_static_with_params(
                shape, body, self.src, Some(self.path), &b.params, &b.program, self.base_dir, &b.resolver,
            )
        });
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
        };
        Ok(review(&ir, body, self.tier, &declines, Some(&motion), self.opts).advisories)
    }

    /// The compiled asset without what no rule of the review reads: the materials and the
    /// values of the params. Two options with one form have one review.
    fn form(&self, values: &Map<String, Value>) -> Result<Value, String> {
        let text = Value::Object(values.clone()).to_string();
        let b = picks::open(self.src, self.path, self.shape, &text, self.base_dir, self.resolver)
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

    /// The advisories of the build itself.
    pub fn build(&self) -> Result<Vec<Advisory>, String> {
        self.run(&picks::values_from_json(self.values)?)
    }

    /// Review each other option of each pick. `base` is the review of the build itself.
    pub fn options(&self, base: &[Advisory]) -> Vec<OptionReview> {
        if self.tier == Tier::Off {
            return Vec::new();
        }
        let values = picks::values_from_json(self.values).unwrap_or_default();
        let mut out = Vec::new();
        let others = picks::other_options(self.src, self.path, self.shape, &values);
        let form = if others.is_empty() { None } else { self.form(&values).ok() };
        for (param, option) in others {
            let mut v = values.clone();
            v.insert(param.clone(), json!(option));
            let same = form.is_some() && self.form(&v).ok() == form;
            let made = if same { Ok(Vec::new()) } else { self.run(&v) };
            let (advisories, error) = match made {
                Ok(a) => (a.into_iter().filter(|a| !base.contains(a)).collect(), None),
                Err(e) => (Vec::new(), Some(e)),
            };
            out.push(OptionReview { param, option, advisories, error });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "pin = cube(0.2)\nbar = cube((3, 0.2, 0.2))\nmodel = shape {\n  \
        param p: Solid in <pin, bar> = pin\n  part a = p\n  part b = cube(0.2) |> move((1.2, 0, 0))\n}\n";

    fn run(values: &str) -> Vec<OptionReview> {
        let none = Resolver::default();
        let t = Target {
            src: SRC, path: "model.aitna", shape: None, values, base_dir: None, resolver: &none,
            tier: Tier::Animation, opts: Options::default(),
        };
        let base = t.build().unwrap();
        t.options(&base)
    }

    #[test]
    fn a_row_that_an_option_adds_names_the_option() {
        let out = run("");
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].param.as_str(), out[0].option.as_str()), ("p", "bar"));
        let j = out[0].to_json();
        let rows = j["advisories"].as_array().unwrap();
        assert!(rows.iter().any(|a| a["code"] == "W-OVERLAP"), "{j}");
        assert!(rows.iter().all(|a| a["msg"].as_str().unwrap().starts_with("with `p` = `bar`: ")), "{j}");
        // the build of the other option has the row, so the option of the default adds none of it
        let out = run("{\"p\": \"bar\"}");
        assert_eq!(out[0].option, "pin");
        assert!(out[0].advisories.iter().all(|a| a.code != "W-OVERLAP"));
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
            let none = Resolver::default();
            let t = Target {
                src: &src, path: "m.aitna", shape: None, values: "", base_dir: None, resolver: &none,
                tier: Tier::Animation, opts: Options::default(),
            };
            let pick = |c: &str| t.form(json!({ "c": c }).as_object().unwrap()).unwrap();
            pick("red") == pick("blue")
        };
        assert!(same("cube(0.2)"));
        assert!(!same("cube(0.2) |> move(c)"));
    }
}
