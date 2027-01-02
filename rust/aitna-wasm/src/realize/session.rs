//! The IDE's BUILD SESSION: one compile for each edit, which every stage of
//! the live-edit build reads (live-edit plan, step 2).
//!
//! Before the session, one IDE edit compiled the asset three times: in
//! [`crate::ir_wire`], in [`crate::channel_tracks`] and in
//! [`super::realize_glb_with_overlays`]. A [`BuildSession`] holds ONE source
//! state. It parses and compiles that state once, and its methods read that
//! one compile:
//!
//! | Method | Equals, byte for byte |
//! |---|---|
//! | [`BuildSession::ir_wire`] | [`crate::ir_wire`] on the same input |
//! | [`BuildSession::channel_tracks`] | [`crate::channel_tracks`] on the same input, before [`BuildSession::jump_step`] |
//! | [`BuildSession::realize_full`] | [`super::realize_glb_with_overlays`] with no clip list and 24 keys |
//!
//! The session is the LIVE view: it bakes [`PREVIEW_KEYS`] for a clip of any
//! length, so a long loop costs an edit nothing. An export is a build of its own.
//!
//! The `timings` field of an envelope is a measurement and is the one field that
//! differs.
//!
//! The tracks and the clip read the same joint rests, so the session makes the
//! rests once ([`aitna_core::anim::Motion`]). [`BuildSession::motion_step`] makes
//! them one compile at a time. No other call needs it first: a call makes the rests
//! that are not there.
//!
//! Three methods make PREVIEW outputs for the progressive render. The IDE shows
//! them and never exports them ([`RealizeOut::is_final`] is `false`):
//!
//! - [`BuildSession::realize_rest`] is the first frame. It writes the GLB with no
//!   texture channel and no animation, so it compiles nothing and bakes nothing.
//!   Its review says what the GLB leaves out: `omits` holds `"textures"` when a
//!   slot needs a raster, and `"motion"` when the asset has a rig or a channel.
//! - [`BuildSession::realize_mesh`] writes the GLB with every texture channel
//!   left out, so each slot shows its scalar PBR factors. It needs no bake.
//!   When no slot of the asset carries a texture, there is nothing to leave
//!   out, and the method returns the full-quality GLB (`is_final` is `true`).
//! - [`BuildSession::realize_preview`] writes the GLB with every raster baked
//!   at one fixed, small size.
//!
//! The STAGED full bake splits [`BuildSession::realize_full`] in three, so the
//! caller can stop between two materials (live-edit plan, step 2 follow-up):
//!
//! | Method | Does |
//! |---|---|
//! | [`BuildSession::bake_begin`] | prepares the session and plans the bake; returns the stage count |
//! | [`BuildSession::bake_step`] | bakes the rasters of ONE material |
//! | [`BuildSession::bake_finish`] | writes the full-quality GLB from the baked rasters |
//!
//! `bake_finish` returns, byte for byte, what [`BuildSession::realize_full`]
//! returns, in any order of the steps and when a step does not run. A step
//! only moves work from the finish to an earlier call.
//!
//! The session realizes the parts and bakes the node animation ONCE, so the
//! realize outputs share the meshes, the finishes and the clips.

use std::collections::HashMap;
use std::path::PathBuf;

use aitna_core::anim::{MaterialClip, Motion, PhaseArgs};
use aitna_core::ast::Stmt;
use aitna_core::compile::Params;
use aitna_core::finish::PartMaterials;
use aitna_core::ir::AssetIR;
use aitna_core::profile::Profile;
use aitna_core::texbake::TexRes;
use wasm_bindgen::prelude::*;

use super::link;
use super::three::{build_three_scene, Rasters};
use super::{
    assemble, bake_animation_shared, compile_entry, entry_index, fail, material_clips, mesh_cache,
    parse_profile, realize_parts, shape_at, timed, Animation, BakeWarm, PartOut, RealizeOut,
    Realized, NO_ENTRY, PREVIEW_KEYS,
};

/// The texture sizes that [`BuildSession::realize_preview`] takes: the sizes
/// that `aitna export glb --texture-size` takes.
const PREVIEW_SIZES: [u32; 4] = [256, 512, 1024, 2048];

/// The size of a track when the caller names none, as [`crate::channel_tracks`].
const TRACK_SAMPLES: usize = 24;

/// One source state of the IDE, compiled once and read by every build stage.
/// See the module documentation for what each method equals.
#[wasm_bindgen]
pub struct BuildSession {
    src: String,
    path: String,
    /// The values of the params as the caller wrote them.
    params_json: String,
    /// The number params, or the reason `params_json` did not parse. The parse of the source
    /// fills it, because only the program says which value names an option of a pick.
    params: Result<Params, String>,
    /// The virtual workspace (resolver and import base), or the reason
    /// `overlays_json` did not parse.
    workspace: Result<(aitna_core::modules::Resolver, PathBuf), String>,
    /// The parse, made on the first call: the program, or the refusal text
    /// (`parse: …`).
    prog: Option<Result<Vec<Stmt>, String>>,
    /// The compile of the entry shape with the slider binding, made on the
    /// first call that needs it.
    ir: Option<Result<AssetIR, String>>,
    /// The realized parts with their finishes, made once.
    realized: Option<Realized>,
    /// The joint rests of the tracks and of the clip.
    motion: Option<Motion>,
    /// The node animation for each profile name, baked once.
    anim: HashMap<&'static str, Animation>,
    /// The clip that the session plays, when it is not the first one ([`BuildSession::show_clip`]).
    view: Option<String>,
    /// A build of a picture that nobody exports: leave the morph targets out.
    still: bool,
    /// The appearance clips for each profile name that a call asked for.
    mat_clips: HashMap<&'static str, Vec<MaterialClip>>,
    /// The staged full bake that [`BuildSession::bake_begin`] planned.
    staged: Option<Staged>,
    /// The search for the sliders with a program.
    linker: aitna_core::link::Linker,
}

/// A staged full bake: the baked work, and the material for each stage.
struct Staged {
    warm: BakeWarm,
    /// `(part index, slot index)` of the first slot of each material that
    /// needs a raster, in the order the GLB writes the materials.
    units: Vec<(usize, usize)>,
    /// The profile that [`BuildSession::bake_begin`] took.
    profile: &'static Profile,
}

/// The materials of the asset that need a raster, in the order the GLB writer
/// registers them: parts in order, slots in order. A material that no
/// triangle owns is left out, as the writer leaves it out. The result holds
/// the first slot of each material name.
fn raster_units(parts: &[PartOut]) -> Vec<(usize, usize)> {
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut units = Vec::new();
    for (pi, p) in parts.iter().enumerate() {
        let (Some(mesh), Some(pm)) = (&p.mesh, &p.mats) else {
            continue;
        };
        let mut owned = vec![false; pm.slots.len()];
        for i in 0..mesh.tris.len() {
            let si = pm.tri_slot.get(i).copied().unwrap_or(0) as usize;
            if si < owned.len() {
                owned[si] = true;
            }
        }
        for (si, slot) in pm.slots.iter().enumerate() {
            let raster = !slot.tex.is_empty() || slot.flow.is_some() || !slot.decal.is_empty();
            if owned[si] && raster && seen.insert(slot.name.as_str()) {
                units.push((pi, si));
            }
        }
    }
    units
}

/// The virtual workspace of `overlays_json`, as [`super::realize_glb_with_overlays`]
/// and [`crate::workspace`] make it. The error is the JSON parse message.
fn session_workspace(
    path: &str,
    overlays_json: &str,
) -> Result<(aitna_core::modules::Resolver, PathBuf), String> {
    let overlays: HashMap<String, String> = if overlays_json.trim().is_empty() {
        HashMap::new()
    } else {
        serde_json::from_str(overlays_json).map_err(|e| e.to_string())?
    };
    let root = std::path::Path::new(crate::WS_ROOT);
    let mut resolver = aitna_core::modules::Resolver::confined(root);
    for (rel, contents) in &overlays {
        resolver.add_overlay(root, rel, contents);
    }
    let base_dir = root.join(path);
    let base_dir = base_dir.parent().unwrap_or(root).to_path_buf();
    Ok((resolver, base_dir))
}

/// `true` when a slot of a realized part needs a raster: a texture channel, a
/// flow trace or a decal. This is the `textured` test of [`super::build_glb`].
fn needs_raster(parts: &[PartOut]) -> bool {
    parts.iter().any(|p| {
        p.mats.as_ref().is_some_and(|pm| {
            pm.slots
                .iter()
                .any(|s| !s.tex.is_empty() || s.flow.is_some() || !s.decal.is_empty())
        })
    })
}

/// A part's materials with every raster source left out: each slot keeps its
/// name, its identity token and its PBR record, and the writer then writes
/// the scalar factors alone.
fn untextured(pm: &PartMaterials) -> PartMaterials {
    let mut out = PartMaterials {
        slots: pm.slots.clone(),
        tri_slot: pm.tri_slot.clone(),
        uv: Vec::new(),
        slot_uv: HashMap::new(),
        density: pm.density.clone(),
        body: pm.body.clone(),
        error: pm.error.clone(),
    };
    for s in &mut out.slots {
        s.tex.clear();
        s.flow = None;
        s.decal.clear();
    }
    out
}

/// The compile inputs of the entry shape, and its IR. `None` when a step before it
/// refused. It borrows the fields one by one, so a caller can change the others.
#[allow(clippy::type_complexity)]
fn entry_args<'a>(
    prog: &'a Option<Result<Vec<Stmt>, String>>,
    ir: &'a Option<Result<AssetIR, String>>,
    params: &'a Result<Params, String>,
    workspace: &'a Result<(aitna_core::modules::Resolver, PathBuf), String>,
    src: &'a str,
    path: &'a str,
    view: &'a Option<String>,
) -> Option<(PhaseArgs<'a>, &'a AssetIR)> {
    let (Some(Ok(program)), Some(Ok(ir)), Ok(params), Ok((resolver, base_dir))) =
        (prog, ir, params, workspace)
    else {
        return None;
    };
    let (shape, body) = shape_at(program, entry_index(program, path)?);
    let base_dir = Some(base_dir.as_path());
    Some((
        PhaseArgs {
            params,
            shape,
            body,
            src,
            source: Some(path),
            program,
            base_dir,
            resolver,
            view: view.as_deref(),
        },
        ir,
    ))
}

impl BuildSession {
    /// Run one step of the motion. `false` when the session has no motion, when `step`
    /// has nothing left to do, and when it fails.
    fn with_motion(
        &mut self,
        step: impl FnOnce(&mut Motion, &PhaseArgs<'_>, &AssetIR) -> Result<bool, String>,
    ) -> bool {
        if self.params.is_err() || self.workspace.is_err() || self.entry_name().is_err() {
            return false;
        }
        self.compiled();
        let Some((a, ir)) = entry_args(
            &self.prog,
            &self.ir,
            &self.params,
            &self.workspace,
            &self.src,
            &self.path,
            &self.view,
        ) else {
            return false;
        };
        let motion = self
            .motion
            .get_or_insert_with(|| Motion::new(&a, ir, TRACK_SAMPLES, PREVIEW_KEYS));
        if !self.still && !motion.memo.has_morphs() {
            // every profile has targets, and the compiles do not depend on their number
            motion
                .memo
                .set_morphs(super::profile::GENERIC.morph_targets);
        }
        step(motion, &a, ir).unwrap_or(false)
    }

    /// Parse the source once. The result stays in the session.
    fn parsed(&mut self) -> &Result<Vec<Stmt>, String> {
        if self.prog.is_none() {
            let none = aitna_core::modules::Resolver::default();
            let (resolver, base) = match &self.workspace {
                Ok((r, b)) => (r, Some(b.as_path())),
                Err(_) => (&none, None),
            };
            let opened = aitna_core::picks::open(
                &self.src,
                &self.path,
                None,
                &self.params_json,
                base,
                resolver,
            );
            self.prog = Some(match opened {
                Ok(b) => {
                    self.params = Ok(b.params);
                    if let Ok((r, _)) = &mut self.workspace {
                        *r = b.resolver;
                    }
                    Ok(b.program)
                }
                Err(e) => Err(e.to_string()),
            });
        }
        self.prog.as_ref().expect("parsed above")
    }

    /// The entry shape's name by the `/api/ir` rule
    /// ([`aitna_core::ide::pick_shape`]), or the refusal text of the parse or
    /// of the pick.
    fn entry_name(&mut self) -> Result<String, String> {
        if let Err(e) = self.parsed() {
            return Err(e.clone());
        }
        let Some(Ok(prog)) = self.prog.as_ref() else {
            unreachable!("parsed above")
        };
        aitna_core::ide::pick_shape(prog, &self.path, None).map(|(name, _)| name.to_string())
    }

    /// Compile the entry shape once, with the slider binding. The caller has
    /// checked that the params, the workspace and the parse are good and that
    /// the program has an entry shape.
    fn compiled(&mut self) -> &Result<AssetIR, String> {
        if self.ir.is_none() {
            let prog = match self.prog.as_ref() {
                Some(Ok(p)) => p,
                _ => unreachable!("the caller parsed the program"),
            };
            let (Ok(params), Ok((resolver, base_dir))) = (&self.params, &self.workspace) else {
                unreachable!("the caller checked the params and the workspace")
            };
            let entry = entry_index(prog, &self.path).expect("the caller found an entry shape");
            let (name, body) = shape_at(prog, entry);
            let ir = compile_entry(
                name,
                body,
                &self.src,
                &self.path,
                params,
                prog,
                Some(base_dir.as_path()),
                resolver,
            );
            self.ir = Some(ir);
        }
        self.ir.as_ref().expect("compiled above")
    }

    /// Check the inputs of a realize, in the order
    /// [`super::realize_glb_with_overlays`] checks them, and make the realized
    /// parts once. The error is that entry's refusal.
    fn prepare_parts(&mut self, profile: Option<&str>) -> Result<&'static Profile, RealizeOut> {
        if let Err(e) = &self.params {
            return Err(fail(format!("params: {e}")));
        }
        let prof = parse_profile(profile)?;
        if let Err(e) = &self.workspace {
            return Err(fail(format!("overlays: {e}")));
        }
        if let Err(msg) = self.parsed() {
            return Err(fail(msg.clone()));
        }
        let Some(Ok(prog)) = self.prog.as_ref() else {
            unreachable!("parsed above")
        };
        if entry_index(prog, &self.path).is_none() {
            return Err(fail(NO_ENTRY.into()));
        }
        if let Err(msg) = self.compiled() {
            return Err(fail(msg.clone()));
        }
        if self.realized.is_none() {
            let (a, ir) = entry_args(
                &self.prog,
                &self.ir,
                &self.params,
                &self.workspace,
                &self.src,
                &self.path,
                &self.view,
            )
            .expect("checked above");
            mesh_cache::begin_build();
            self.realized = Some(realize_parts(
                ir,
                a.body,
                a.src,
                a.base_dir,
                mesh_cache::realize_part_cached,
                &Default::default(),
            ));
        }
        Ok(prof)
    }

    /// [`BuildSession::prepare_parts`], and make the animation once.
    fn prepare(&mut self, profile: Option<&str>) -> Result<&'static Profile, RealizeOut> {
        let prof = self.prepare_parts(profile)?;
        let (a, ir) = entry_args(
            &self.prog,
            &self.ir,
            &self.params,
            &self.workspace,
            &self.src,
            &self.path,
            &self.view,
        )
        .expect("checked above");
        if !self.anim.contains_key(prof.name) {
            let motion = self
                .motion
                .get_or_insert_with(|| Motion::new(&a, ir, TRACK_SAMPLES, PREVIEW_KEYS));
            motion
                .memo
                .set_morphs(if self.still { 0 } else { prof.morph_targets });
            let mut anim = bake_animation_shared(&a, ir, PREVIEW_KEYS, &mut motion.memo);
            anim.file = !self.still;
            self.anim.insert(prof.name, anim);
        }
        if !self.mat_clips.contains_key(prof.name) {
            let mc = material_clips(
                prof,
                a.shape,
                a.body,
                a.src,
                &self.path,
                a.params,
                a.program,
                a.base_dir,
                a.resolver,
                ir,
                PREVIEW_KEYS,
            );
            self.mat_clips.insert(prof.name, mc);
        }
        Ok(prof)
    }

    /// Run `f` with the materials of the realized parts [`untextured`].
    fn without_rasters(&mut self, f: &dyn Fn(&Self) -> RealizeOut) -> RealizeOut {
        let parts = &mut self.realized.as_mut().expect("prepared").parts;
        let saved: Vec<Option<PartMaterials>> = parts
            .iter_mut()
            .map(|p| {
                let orig = p.mats.take();
                p.mats = orig.as_ref().map(untextured);
                orig
            })
            .collect();
        let out = f(self);
        let parts = &mut self.realized.as_mut().expect("prepared").parts;
        for (p, orig) in parts.iter_mut().zip(saved) {
            p.mats = orig;
        }
        out
    }

    /// Write the GLB of the prepared session at `texture_size`. `warm` is the
    /// work of a staged full bake, or `None`.
    fn write(
        &self,
        prof: &'static Profile,
        texture_size: Option<u32>,
        warm: Option<BakeWarm>,
    ) -> RealizeOut {
        let (Some(Ok(ir)), Some(real), Some(anim), Ok((_, base_dir))) = (
            self.ir.as_ref(),
            self.realized.as_ref(),
            self.anim.get(prof.name),
            &self.workspace,
        ) else {
            unreachable!("the caller prepared the session")
        };
        let mat_clips = self.mat_clips.get(prof.name).map_or(&[][..], Vec::as_slice);
        assemble(
            &ir.shape,
            real,
            anim,
            mat_clips,
            Some(base_dir.as_path()),
            prof,
            &texture_size.map_or(TexRes::Auto, TexRes::Px).into(),
            false,
            warm,
        )
    }
}

#[wasm_bindgen]
impl BuildSession {
    /// Hold one source state. The arguments read like those of
    /// [`super::realize_glb_with_overlays`]: `path` names the buffer and picks
    /// the entry shape, `params_json` is the slider binding, `overlays_json`
    /// the workspace map. The constructor never throws and does no work: each
    /// method reports a bad input the way its one-call equivalent reports it.
    #[wasm_bindgen(constructor)]
    pub fn new(src: &str, path: &str, params_json: &str, overlays_json: &str) -> BuildSession {
        BuildSession {
            src: src.to_string(),
            path: path.to_string(),
            params_json: params_json.to_string(),
            params: aitna_core::picks::values_from_json(params_json).map(|_| Params::new()),
            workspace: session_workspace(path, overlays_json),
            prog: None,
            ir: None,
            realized: None,
            motion: None,
            anim: HashMap::new(),
            view: None,
            still: false,
            mat_clips: HashMap::new(),
            staged: None,
            linker: aitna_core::link::Linker::new(params_json),
        }
    }

    /// Leave the morph targets out of the clip, for a rebuild of the live view that plays a
    /// channel. Call it before the first build.
    pub fn skip_shapes(&mut self) {
        self.still = true;
    }

    /// Play the clip `name` and not the first one: the tables, the preview clip and the links are of that
    /// clip. A name that the program does not have gives the first one. Call it before the first build.
    pub fn show_clip(&mut self, name: String) {
        self.view = Some(name);
    }

    /// The rows of the review on the motion that a GLB for `profile` cannot show
    /// (`E-ANIM-TARGET`), as a JSON array. The direct viewport writes no GLB, so it asks.
    pub fn motion_notes(&mut self, profile: Option<String>) -> String {
        let Ok(prof) = self.prepare(profile.as_deref()) else {
            return "[]".into();
        };
        let anim = &self.anim[prof.name];
        let mut notes = super::motion_notes(anim);
        let parts = self.realized.as_ref().map_or(&[][..], |r| &r.parts);
        let far = super::marks::stretched(parts, &anim.clips).into_iter();
        notes.extend(far.map(super::stretch_note));
        serde_json::json!(notes).to_string()
    }

    /// The `/api/ir` envelope, equal to [`crate::ir_wire`] on the same input.
    pub fn ir_wire(&mut self) -> Result<String, JsError> {
        crate::with_timings(|| {
            if let Err(e) = &self.params {
                return Err(JsError::new(e));
            }
            if let Err(e) = &self.workspace {
                return Err(JsError::new(e));
            }
            let mut env = match self.entry_name() {
                Err(msg) => serde_json::json!({ "error": msg }),
                Ok(name) => {
                    self.compiled();
                    match self.ir.as_ref().expect("compiled above") {
                        Err(msg) => serde_json::json!({ "error": msg }),
                        Ok(ir) => match aitna_core::ide::ir_envelope_of(ir, &name, &self.src) {
                            Ok(v) => v,
                            Err(msg) => serde_json::json!({ "error": msg }),
                        },
                    }
                }
            };
            if let Some(Ok(program)) = &self.prog {
                env = crate::with_seeds(env, program);
            }
            crate::relativize_paths(&mut env);
            Ok(env)
        })
    }

    /// Make some of the joint rests that the tracks and the clip read: at most one
    /// compile. Returns the stage record of the call (`aitna_core::timings`) as
    /// JSON, or an empty string when nothing is left to do. An error stops the
    /// steps; [`BuildSession::channel_tracks`] and the clip then report it.
    pub fn motion_step(&mut self) -> String {
        let (more, t) = aitna_core::timings::collect(crate::clock, || self.step_motion());
        if more {
            t.to_json().to_string()
        } else {
            String::new()
        }
    }

    /// The body of [`BuildSession::motion_step`]: `true` when it did something.
    fn step_motion(&mut self) -> bool {
        self.with_motion(|m, a, ir| m.step(a, ir))
    }

    /// Search the tracks for the jumps of the coupled joints: at most one compile.
    /// Returns what [`BuildSession::motion_step`] returns. After the last step,
    /// [`BuildSession::channel_tracks`] has two samples at each jump. No clip reads
    /// them, so the IDE takes these steps last.
    pub fn jump_step(&mut self) -> String {
        let (more, t) = aitna_core::timings::collect(crate::clock, || {
            self.with_motion(|m, a, _| m.jump_step(a))
        });
        if more {
            t.to_json().to_string()
        } else {
            String::new()
        }
    }

    /// The `/api/tracks` envelope, equal to [`crate::channel_tracks`] on the
    /// same input. The table binds the slider values of the session, and it
    /// reads the one compile of the session as its base IR.
    pub fn channel_tracks(&mut self, samples: usize) -> Result<String, JsError> {
        crate::with_timings(|| {
            if let Err(e) = &self.workspace {
                return Err(JsError::new(e));
            }
            let n = if samples == 0 { TRACK_SAMPLES } else { samples };
            if let Err(e) = &self.params {
                return Ok(serde_json::json!({ "error": format!("params: {e}") }));
            }
            if let Err(msg) = self.entry_name() {
                return Ok(serde_json::json!({ "error": msg }));
            }
            self.compiled();
            if let Some(Err(msg)) = &self.ir {
                return Ok(serde_json::json!({ "error": msg }));
            }
            let (a, ir) = entry_args(
                &self.prog,
                &self.ir,
                &self.params,
                &self.workspace,
                &self.src,
                &self.path,
                &self.view,
            )
            .expect("checked above");
            let motion = self
                .motion
                .get_or_insert_with(|| Motion::new(&a, ir, n, PREVIEW_KEYS));
            Ok(match motion.tracks(&a, &self.path, ir) {
                Ok(t) => t.browser_json().map_err(|e| JsError::new(&e.to_string()))?,
                Err(msg) => serde_json::json!({ "error": msg }),
            })
        })
    }

    /// The full-quality GLB and its review: the bytes and the review text of
    /// [`super::realize_glb_with_overlays`] with no clip list and
    /// `{"count": 24}` keys, on the same input and `profile`.
    pub fn realize_full(&mut self, profile: Option<String>) -> RealizeOut {
        timed(|| match self.prepare(profile.as_deref()) {
            Err(out) => out,
            Ok(prof) => self.write(prof, None, None),
        })
    }

    /// Plan a STAGED full bake and return the number of stages. Call
    /// [`BuildSession::bake_step`] with each index below that number, in any
    /// order, then [`BuildSession::bake_finish`]. The count is 0 when the
    /// session cannot realize (the finish then reports the refusal) or when no
    /// material needs a raster. A second call plans again.
    pub fn bake_begin(&mut self, profile: Option<String>) -> u32 {
        self.staged = None;
        let Ok(prof) = self.prepare(profile.as_deref()) else {
            return 0;
        };
        let (Some(real), Ok((_, base_dir))) = (self.realized.as_ref(), &self.workspace) else {
            return 0;
        };
        let units = raster_units(&real.parts);
        let warm = BakeWarm::new(&real.parts, Some(base_dir.as_path()), prof);
        let n = units.len() as u32;
        self.staged = Some(Staged {
            warm,
            units,
            profile: prof,
        });
        n
    }

    /// Bake the rasters of material `index` of the staged bake. Returns the
    /// stage record of the call (`aitna_core::timings`) as JSON, or an empty
    /// string when there is no such stage. A repeated call is cheap: the
    /// bake is in the memo.
    pub fn bake_step(&mut self, index: u32) -> String {
        let (Some(st), Some(real), Ok((_, base_dir))) = (
            self.staged.as_mut(),
            self.realized.as_ref(),
            &self.workspace,
        ) else {
            return String::new();
        };
        let Some(&(pi, si)) = st.units.get(index as usize) else {
            return String::new();
        };
        let prof = st.profile;
        let Some(slot) = real.parts[pi].mats.as_ref().map(|pm| &pm.slots[si]) else {
            return String::new();
        };
        let warm = &mut st.warm;
        let ((), t) = aitna_core::timings::collect(crate::clock, || {
            warm.bake_material(slot, Some(base_dir.as_path()), prof);
        });
        t.to_json().to_string()
    }

    /// Write the full-quality GLB of the staged bake: the bytes and the review
    /// of [`BuildSession::realize_full`]. A staged bake planned for another
    /// profile is dropped, and the call then bakes in full.
    pub fn bake_finish(&mut self, profile: Option<String>) -> RealizeOut {
        timed(|| match self.prepare(profile.as_deref()) {
            Err(out) => out,
            Ok(prof) => {
                let warm = match self.staged.take() {
                    Some(st) if st.profile.name == prof.name => Some(st.warm),
                    _ => None,
                };
                self.write(prof, None, warm)
            }
        })
    }

    /// The direct Three.js snapshot of this session ([`super::three`]), for the
    /// live viewport. `stage` is `"rest"` (no raster), `"preview"` (each raster at
    /// `size`) or `"full"`. `known_json` is the list of the resource keys that the
    /// caller shows now: the snapshot sends the bytes of the others only. With
    /// `shaders` false each pattern bakes, for a driver that refuses a shader. The
    /// `omits` list of the review holds `"textures"` when a slot waits for its
    /// raster, and the caller then asks for the next stage.
    pub fn realize_three(
        &mut self,
        stage: &str,
        size: u32,
        known_json: &str,
        shaders: bool,
    ) -> Result<super::ThreeSceneOut, JsError> {
        let rasters = match stage {
            "rest" => Rasters::None,
            "preview" => Rasters::Preview(size.clamp(16, 2048)),
            "full" => Rasters::Full,
            _ => return Err(JsError::new(&format!("three: unknown stage `{stage}`"))),
        };
        let known: Vec<String> = serde_json::from_str(known_json)
            .map_err(|e| JsError::new(&format!("three: known keys: {e}")))?;
        let known = known.into_iter().collect();
        let (out, t) = aitna_core::timings::collect(crate::clock, || {
            if let Err(out) = self.prepare_parts(None) {
                return Err(out.refusal());
            }
            let (Some(Ok(ir)), Some(real), Ok((_, base_dir))) =
                (&self.ir, &self.realized, &self.workspace)
            else {
                unreachable!("prepared")
            };
            build_three_scene(
                &ir.shape,
                real,
                Some(base_dir.as_path()),
                rasters,
                &known,
                shaders,
            )
        });
        let mut out = out.map_err(|e| JsError::new(&e))?;
        out.timings = t.to_json().to_string();
        Ok(out)
    }

    /// Search for the sliders that need no compile: at most one compile. Returns what
    /// [`BuildSession::motion_step`] returns. The IDE takes these steps after the last
    /// stage of the build, so they cost the build nothing.
    pub fn link_step(&mut self) -> String {
        let (more, t) = aitna_core::timings::collect(crate::clock, || self.step_link());
        if more {
            t.to_json().to_string()
        } else {
            String::new()
        }
    }

    fn step_link(&mut self) -> bool {
        if self.params.is_err() || self.workspace.is_err() || self.entry_name().is_err() {
            return false;
        }
        self.compiled();
        let args = entry_args(
            &self.prog,
            &self.ir,
            &self.params,
            &self.workspace,
            &self.src,
            &self.path,
            &self.view,
        );
        args.is_some_and(|(a, ir)| self.linker.step(&a, ir))
    }

    /// The link of the snapshot ([`super::link`]) after the last
    /// [`BuildSession::link_step`], as JSON: `{link, refused}`. `link` is `null` when no
    /// slider has one, and `refused` holds `[param, reason]` for each other param.
    /// `shaders` is the one of [`BuildSession::realize_three`]. A second call has no link.
    /// `again` is `true` when there is no answer yet: take the steps again, and call this again.
    pub fn slider_link(&mut self, shaders: bool) -> String {
        let mut refused = self.linker.refused().to_vec();
        let out = match (self.linker.take(), self.prepare_parts(None)) {
            (Some(traced), Ok(_)) => {
                let (Some(Ok(ir)), Some(real), Ok((_, base_dir))) =
                    (&self.ir, &self.realized, &self.workspace)
                else {
                    unreachable!("prepared")
                };
                let base = Some(base_dir.as_path());
                match aitna_core::shader::keep_means(|| {
                    link::build(traced, ir, &real.parts, base, shaders, &mut refused)
                }) {
                    Ok(link) => link,
                    Err((live, picks)) => {
                        self.linker.again(live, picks);
                        return serde_json::json!({ "again": true }).to_string();
                    }
                }
            }
            _ => None,
        };
        serde_json::json!({ "link": out, "refused": refused }).to_string()
    }

    /// The FIRST FRAME: the GLB at the rest pose, with no texture channel and no
    /// animation. It needs the meshes and nothing else. The review says what is left
    /// out (`omits`). [`RealizeOut::is_final`] is `false`.
    pub fn realize_rest(&mut self, profile: Option<String>) -> RealizeOut {
        timed(|| {
            let prof = match self.prepare_parts(profile.as_deref()) {
                Err(out) => return out,
                Ok(prof) => prof,
            };
            let Some(Ok(ir)) = self.ir.as_ref() else {
                unreachable!("prepared")
            };
            let moves = !ir.joints.is_empty() || !ir.channels.is_empty();
            let (shape, still) = (ir.shape.clone(), Animation::default());
            let textures = needs_raster(&self.realized.as_ref().expect("prepared").parts);
            let mut out = self.without_rasters(&|s| {
                let (Some(real), Ok((_, base_dir))) = (s.realized.as_ref(), &s.workspace) else {
                    unreachable!("prepared")
                };
                assemble(
                    &shape,
                    real,
                    &still,
                    &[],
                    Some(base_dir.as_path()),
                    prof,
                    &Default::default(),
                    false,
                    None,
                )
            });
            let omits: Vec<&str> = [(textures, "textures"), (moves, "motion")]
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, w)| *w)
                .collect();
            out.note("omits", serde_json::json!(omits));
            out.final_quality = false;
            out
        })
    }

    /// The mesh PREVIEW: the GLB with every texture channel left out, so a
    /// slot shows its scalar PBR factors and no raster is baked. When no slot
    /// needs a raster, this IS the full-quality GLB of
    /// [`BuildSession::realize_full`], and [`RealizeOut::is_final`] says so.
    pub fn realize_mesh(&mut self, profile: Option<String>) -> RealizeOut {
        timed(|| {
            let prof = match self.prepare(profile.as_deref()) {
                Err(out) => return out,
                Ok(prof) => prof,
            };
            if !needs_raster(&self.realized.as_ref().expect("prepared").parts) {
                return self.write(prof, None, None);
            }
            let mut out = self.without_rasters(&|s| s.write(prof, None, None));
            out.final_quality = false;
            out
        })
    }

    /// The second PREVIEW: the GLB with every raster baked at the fixed size
    /// `texture_size` (256, 512, 1024 or 2048) instead of the automatic size.
    /// [`RealizeOut::is_final`] is `false`.
    pub fn realize_preview(&mut self, profile: Option<String>, texture_size: u32) -> RealizeOut {
        timed(|| {
            if !PREVIEW_SIZES.contains(&texture_size) {
                return fail("texture-size: expected 256, 512, 1024, or 2048".into());
            }
            let prof = match self.prepare(profile.as_deref()) {
                Err(out) => return out,
                Ok(prof) => prof,
            };
            let mut out = self.write(prof, Some(texture_size), None);
            out.final_quality = false;
            out
        })
    }
}
