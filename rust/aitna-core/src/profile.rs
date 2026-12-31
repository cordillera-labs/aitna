//! The TARGET CONSUMER PROFILE table — what each glTF consumer verifiably
//! reads. DATA, not code: one row per profile, one column per capability the
//! GLB writer consults.
//!
//! A GLB is a LOWERING of an aitna program for one consumer (DECISIONS.md, "GLB
//! export lowers per TARGET CONSUMER PROFILE"). The glTF ecosystem is
//! fragmented — `KHR_animation_pointer` is ratified, Babylon and UnityGLTF read
//! it, three.js core does not, Unreal does not, and Godot 4.4 has a live import
//! bug on UV-offset pointer tracks. One universal GLB therefore cannot exist,
//! so the writer asks this table what the target reads and picks the strongest
//! lowering that target supports.
//!
//! # Where the rows come from
//!
//! Every flag reproduces a measured row of the 2026-08-06 flow-animation
//! support survey (16 sources; the matrix is quoted in
//! `agent-plans/2026-08-06-target-consumer-profiles.md` and the evidence with
//! its links in the A5 survey). No flag is a guess about a target nobody
//! measured — where the survey says "partial", "experimental" or "buggy", the
//! flag reads FALSE and [`Profile::note`] states why.
//!
//! # The two pointer flags, and why Godot needs both
//!
//! [`Profile::pointer_emissive`] and [`Profile::pointer_uv`] are separate
//! because one real target reads one and not the other. Godot 4.4 imports
//! `KHR_animation_pointer` (PR #94165), but issue #104728 — open, confirmed on
//! 4.4.1 — shows a UV-offset pointer track on a mesh material fails to resolve
//! (`couldn't resolve track: '…/material:uv1_offset'`). The same file plays in
//! the Khronos sample viewer, so the defect is the importer's. A Godot user who
//! opens a GLB carrying that channel meets a live import error, not a silently
//! ignored extension, so the writer must not emit it for `godot`.
//!
//! # The one quality knob
//!
//! A profile states what a consumer CAN READ. [`Profile::textures`] is the one exception, by a
//! ruling of 2026-12-29: a target of a game engine starts with a lower limit of the automatic
//! texture size. A size that the author gives wins over it.

use crate::raster_budget::Budget;

/// One target consumer, and what it reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    /// The `--target` word. Coarse on purpose: one row per ENGINE, not per
    /// engine version (plan Q1 — start coarse).
    pub name: &'static str,
    /// The consumer implements `KHR_animation_pointer` at all. FALSE for a
    /// target that needs a third-party loader plugin: the writer emits what the
    /// consumer reads out of the box, never what a user could add.
    pub animation_pointer: bool,
    /// A pointer channel onto a MATERIAL factor (`/materials/{i}/emissiveFactor`
    /// and the emissive-strength extension field) resolves.
    pub pointer_emissive: bool,
    /// A pointer channel onto an ANIMATED `KHR_texture_transform` offset
    /// resolves. This is the flag the travelling `flow:` band needs.
    pub pointer_uv: bool,
    /// STATIC `KHR_texture_transform` on a texture reference resolves.
    pub texture_transform: bool,
    /// `KHR_materials_emissive_strength` resolves.
    pub emissive_strength: bool,
    /// The most MORPH TARGETS that a mesh gets, each with an offset of the position and of
    /// the normal. The glTF 2.0 specification (§3.7.2.2) says that a client SHOULD support
    /// eight morphed attributes, so four such targets: the value of each row that no source
    /// raises. three.js (`WebGLMorphtargets.js`, a layer of a texture for each target) and
    /// Godot (`mesh_storage.cpp`, a buffer for each blend shape) have no fixed number. Their
    /// limit is the size of the file: a target takes 24 bytes for each vertex. The documents
    /// of glTFast and UnityGLTF name morph targets and no number.
    pub morph_targets: usize,
    /// `extras` survive the import and a consumer can read them back.
    pub extras: bool,
    /// The limits of the automatic texture sizes.
    pub textures: Budget,
    /// The one fact a reader needs about this row that a boolean cannot hold.
    pub note: &'static str,
}

impl Profile {
    /// True when this profile takes ANY pointer lowering — the test the writer
    /// uses before it spends a per-key re-compile on material animation.
    pub fn takes_pointer(&self) -> bool {
        self.animation_pointer && (self.pointer_emissive || self.pointer_uv)
    }
}

/// The floor: core glTF 2.0 plus the one emissive-strength extension the writer
/// has always emitted. This is the DEFAULT for the CLI and the IDE (plan Q2,
/// RATIFIED) — an export whose consumer nobody named must assume the least.
pub const GENERIC: Profile = Profile {
    name: "generic",
    animation_pointer: false,
    pointer_emissive: false,
    pointer_uv: false,
    texture_transform: false,
    emissive_strength: true,
    morph_targets: 4,
    extras: false,
    textures: Budget::FULL,
    note: "core glTF 2.0 only; a generic viewer (model-viewer class) reads no \
           pointer channel and no texture transform",
};

/// The table. `generic` first, then the named engines in the survey's order.
pub const PROFILES: &[Profile] = &[
    GENERIC,
    Profile {
        name: "three",
        animation_pointer: false,
        pointer_emissive: false,
        pointer_uv: false,
        texture_transform: true,
        emissive_strength: true,
        morph_targets: 16,
        extras: true,
        textures: Budget::FULL,
        note: "three.js core GLTFLoader has NO pointer support — only the \
               third-party needle-tools plugin adds it; node TRS and morph \
               weights are the motion it reads",
    },
    Profile {
        name: "babylon",
        animation_pointer: true,
        pointer_emissive: true,
        pointer_uv: true,
        texture_transform: true,
        emissive_strength: true,
        morph_targets: 4,
        extras: true,
        textures: Budget::FULL,
        note: "native KHR_animation_pointer since Babylon 6.0 (2023), including \
               UV transforms",
    },
    Profile {
        name: "unity",
        animation_pointer: true,
        pointer_emissive: true,
        pointer_uv: true,
        texture_transform: true,
        emissive_strength: true,
        morph_targets: 4,
        extras: true,
        textures: Budget::ENGINE,
        note: "UnityGLTF (Khronos-maintained) reads pointer on import; glTFast, \
               the other common importer, does not",
    },
    Profile {
        name: "unreal",
        animation_pointer: false,
        pointer_emissive: false,
        pointer_uv: false,
        texture_transform: false,
        emissive_strength: true,
        morph_targets: 4,
        extras: false,
        textures: Budget::ENGINE,
        note: "no pointer support shipped as of mid-2025; texture transform and \
               extras are partial, so both read false here",
    },
    Profile {
        name: "godot",
        animation_pointer: true,
        pointer_emissive: true,
        pointer_uv: false,
        texture_transform: true,
        emissive_strength: true,
        morph_targets: 16,
        extras: true,
        textures: Budget::ENGINE,
        note: "Godot 4.4 imports pointer, but issue #104728 (open on 4.4.1) \
               fails to resolve a UV-offset pointer track — a flow band emitted \
               that way is a live import error, not a skipped channel",
    },
    Profile {
        name: "blender",
        animation_pointer: false,
        pointer_emissive: false,
        pointer_uv: false,
        texture_transform: true,
        emissive_strength: true,
        morph_targets: 4,
        extras: false,
        textures: Budget::FULL,
        note: "the Blender importer's pointer support is EXPERIMENTAL (~4.3, \
               open bugs) and this is the round-trip target a person hand-edits \
               after import — fragility costs the most here",
    },
];

/// Look one profile up by its `--target` word.
pub fn by_name(name: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.name == name)
}

/// Every valid `--target` word, in table order — what a caller prints when it
/// refuses an unknown one.
pub fn names() -> Vec<&'static str> {
    PROFILES.iter().map(|p| p.name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_the_floor() {
        let g = by_name("generic").expect("generic is a profile");
        assert_eq!(g, &GENERIC);
        assert!(!g.takes_pointer());
        assert!(!g.texture_transform, "the floor is core glTF 2.0");
    }

    #[test]
    fn only_a_game_engine_has_a_lower_texture_limit() {
        for p in PROFILES {
            let engine = matches!(p.name, "unity" | "unreal" | "godot");
            let limit = if engine { Budget::ENGINE } else { Budget::FULL };
            assert_eq!(p.textures, limit, "{}", p.name);
        }
    }

    #[test]
    fn godot_reads_pointer_but_not_the_uv_track() {
        let g = by_name("godot").expect("godot is a profile");
        assert!(g.animation_pointer && g.pointer_emissive);
        assert!(!g.pointer_uv, "issue #104728 — a UV pointer track fails to import");
        assert!(g.takes_pointer());
    }

    #[test]
    fn a_profile_without_the_pointer_extension_takes_no_pointer_channel() {
        for p in PROFILES.iter().filter(|p| !p.animation_pointer) {
            assert!(!p.takes_pointer(), "{}", p.name);
            assert!(!p.pointer_emissive && !p.pointer_uv, "{}", p.name);
        }
    }

    #[test]
    fn every_name_is_unique_and_resolves() {
        let mut seen = std::collections::BTreeSet::new();
        for p in PROFILES {
            assert!(seen.insert(p.name), "duplicate profile {}", p.name);
            assert_eq!(by_name(p.name), Some(p));
        }
        assert_eq!(names().len(), PROFILES.len());
        assert_eq!(by_name("threejs"), None);
    }
}
