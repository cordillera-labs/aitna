//! The decals of the live viewport: MASKS over a host that keeps its own look.
//!
//! The raster of a GLB holds the decals and their host together (`aitna_core::decal`). So a new
//! colour of either one is a new raster there. The viewport takes the two apart. The host shows
//! as it does with no decal: a number, a pattern shader or a raster. Each MATERIAL of the decals
//! has a mask, and its look is numbers:
//!
//! ```text
//! c = (1 - w₀ - w₁ - …)·host + w₀·c₀ + w₁·c₁ + … + paint
//! ```
//!
//! `wᵢ` is the part of the pixel that shows material `i`: the cover of its marks, less what the
//! decals above them hide. So the masks hold the order of the stack, and `c` is linear in each
//! colour. The base colour, the roughness, the metal and the light all take this formula.
//! `paint` is the part of the channels that a texture or a picture gives, already times its mask.
//!
//! [`split`] says which slots have this form. Any other one takes the raster of the GLB.

use std::path::Path;

use aitna_core::decal::{color_image, data_image, Place};
use aitna_core::finish::Slot;
use aitna_core::link;
use aitna_core::texbake::{Image, TexRes};
use serde_json::{json, Value};

use super::{decal_layers, DecalLayer, DecalPaint, DecalPaints, MetricSets};

/// The most materials of the decals of one slot: two textures of three masks.
const MAX_MATERIALS: usize = 6;

/// The attribute with the raster coordinate of the decals, on a host that needs its own `uv`.
pub(super) const ATTRIBUTE: &str = "aitnaMark";

/// Do the decals of `slot` lie on a plain colour?
fn on_a_number(slot: &Slot) -> bool {
    slot.tex.is_empty() && slot.flow.is_none()
}

/// The name of the UV that the masks of a [`split`] slot read. On a plain colour it is the
/// `TEXCOORD_0` of the GLB, so the pieces of a `break` have it too.
pub(super) fn uv_of(slot: &Slot) -> &'static str {
    if on_a_number(slot) {
        "uv"
    } else {
        ATTRIBUTE
    }
}

/// Does the viewport show the decals of `slot` as masks? The bumps of a decal need the tangent
/// frame of a host with no texture.
pub(super) fn split(slot: &Slot) -> bool {
    let bumps = |d: &aitna_core::decal::Decal| d.mat.get("normal").is_some_and(|v| !v.is_null());
    !slot.decal.is_empty()
        && slot.flow.is_none()
        && materials(slot).len() <= MAX_MATERIALS
        && (on_a_number(slot) || !slot.decal.iter().any(bumps))
}

/// `slot` as the viewport shows it below its masks.
pub(super) fn host(slot: &Slot) -> Slot {
    let mut slot = slot.clone();
    slot.decal.clear();
    slot
}

/// The materials of the decals of `slot`, in the order of the stack.
pub(super) fn materials(slot: &Slot) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for d in &slot.decal {
        if !out.contains(&d.mid.as_str()) {
            out.push(&d.mid);
        }
    }
    out
}

/// The numbers of the materials, two rows for each: the colour and the roughness, then the light
/// and the metal. A channel with a texture has 0 here, and `paint` holds it.
pub(super) fn rows(slot: &Slot, base_dir: Option<&Path>) -> Value {
    // `sheets` reports the textures
    let layers = decal_layers(slot, base_dir, &mut MetricSets::default());
    let flat = |p: &DecalPaint| match p {
        DecalPaint::Flat(c) => *c,
        DecalPaint::Tex(_) => [0.0; 3],
    };
    let mut out: Vec<[f64; 4]> = Vec::new();
    for mid in materials(slot) {
        let k = (slot.decal.iter().position(|d| d.mid == mid)).expect("a material of a decal");
        let l = &layers[k];
        let unit = |x: f64| link::clamp(x, 0.0, 1.0);
        let c = match slot.decal[k].tex {
            Some(_) => [0.0; 3],
            None => flat(&l.color).map(unit),
        };
        let g = flat(&l.emission);
        out.push([c[0], c[1], c[2], unit(flat(&l.roughness)[0])]);
        out.push([g[0], g[1], g[2], unit(flat(&l.metallic)[0])]);
    }
    json!(out)
}

/// The record of the masks for the manifest. `add` takes an image and gives its texture index.
pub(super) fn record(
    slot: &Slot,
    base_dir: Option<&Path>,
    size: TexRes,
    sets: &mut MetricSets,
    add: &mut dyn FnMut(Image) -> usize,
) -> Value {
    let p = DecalPaints::new(slot, base_dir, size, sets);
    let mids = materials(slot);
    let of: Vec<usize> = (slot.decal.iter())
        .map(|d| mids.iter().position(|m| *m == d.mid).expect("in the list"))
        .collect();
    let mut tex = |img: Image| json!({ "index": add(img) });
    let masks: Vec<Value> = (0..mids.len().div_ceil(3))
        .map(|i| {
            let px = p.stack.bake(p.size, [0.0; 3], |k, at| {
                let mut own = [0.0; 3];
                if of[k] / 3 == i {
                    own[of[k] % 3] = 1.0;
                }
                (own, p.alpha(k, at))
            });
            tex(data_image(p.size, &px))
        })
        .collect();
    let mut rec = json!({ "uv": uv_of(slot), "masks": masks, "rows": rows(slot, base_dir) });

    // the channels that a texture gives, each one times its mask
    let textured = |f: &dyn Fn(&DecalLayer) -> bool| p.layers.iter().any(f);
    let is_tex = |p: &DecalPaint| matches!(p, DecalPaint::Tex(_));
    let paint = |l: &DecalLayer, c: &DecalPaint, at: &Place| match c {
        DecalPaint::Tex(_) => l.at(c, at),
        DecalPaint::Flat(_) => [0.0; 3],
    };
    if p.pictures.iter().any(Option::is_some) || textured(&|l| is_tex(&l.color)) {
        let px = (p.stack).bake(p.size, [0.0; 3], |k, at| match &p.pictures[k] {
            Some(_) => p.base(k, at),
            None => (paint(&p.layers[k], &p.layers[k].color, at), p.alpha(k, at)),
        });
        rec["colour"] = tex(color_image(p.size, &px));
    }
    if textured(&|l| is_tex(&l.roughness) || is_tex(&l.metallic)) {
        let px = p.stack.bake(p.size, [0.0; 3], |k, at| {
            let l = &p.layers[k];
            let of = |c: &DecalPaint| if is_tex(c) { l.scalar(c, at) } else { 0.0 };
            ([0.0, of(&l.roughness), of(&l.metallic)], p.alpha(k, at))
        });
        rec["gloss"] = tex(data_image(p.size, &px));
    }
    if textured(&|l| is_tex(&l.emission)) {
        let px = p.stack.bake(p.size, [0.0; 3], |k, at| {
            (
                paint(&p.layers[k], &p.layers[k].emission, at),
                p.alpha(k, at),
            )
        });
        rec["light"] = tex(color_image(p.size, &px));
    }
    if textured(&|l| l.normal.is_some()) {
        let height = |k: usize, at: &Place| {
            let l = &p.layers[k];
            l.normal.as_ref().map_or(0.0, |n| l.scalar(n, at))
        };
        let img = (p.stack).bake_normal(p.size, height, |k, at| p.alpha(k, at));
        rec["bumps"] = tex(img);
    }
    rec
}
