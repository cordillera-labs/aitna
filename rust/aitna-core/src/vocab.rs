//! Vocabulary predicates ported from `aitna/vocab.py` — the geometry-trait tables
//! the chart kernel consults. This slice ports only the flat-surface-prim
//! classifiers (`SURFACE_PRIM_KINDS` / `is_chartable_flat_kind`, `vocab.py:218-232`);
//! the rest of `PRIM_TRAITS` lives inline in the checker (`sem.rs`) and grows here
//! as later chart tiers need it.

/// The 2-D planar surface-prim kinds (`PRIM_TRAITS` where `dim==2 and planar`) —
/// what `_is_surface_value` accepts as a mountable bare prim and `surface_chart`
/// routes to `_flat_chart` (`vocab.py:218`).
pub const SURFACE_PRIM_KINDS: &[&str] = &["disc", "quad", "ngon", "polygon", "annulus", "sector"];

/// `vocab.STAMP_HEADS` (`vocab.py:100`): the stamping combinators that lay down
/// a FrameSet and stamp a body per frame. `sem::check_instances` keys instance
/// detection on this set, and `outline` marks a part that carries one.
pub const STAMP_HEADS: &[&str] = &[
    "place", "map", "ring", "radial", "linear", "grid", "chain", "scatter",
];

/// A flat surface prim (`dim==2 and planar`), holed or not — i.e. a member of
/// [`SURFACE_PRIM_KINDS`] (`is_flat_surface_kind`, `vocab.py:222`). What
/// `_is_surface_value` / `surface_chart` accept as a mountable bare prim.
pub fn is_flat_surface_kind(kind: &str) -> bool {
    SURFACE_PRIM_KINDS.contains(&kind)
}

/// A flat surface with a SINGLE chart — excludes the holed `annulus` and the
/// centre-in-the-void `sector` (both flat but not simply-connected)
/// (`is_chartable_flat_kind`, `vocab.py:228-232`).
pub fn is_chartable_flat_kind(kind: &str) -> bool {
    matches!(kind, "disc" | "quad" | "ngon" | "polygon")
}

/// `_hash01` (`vocab.py:64`): a DETERMINISTIC pseudo-random float in `[0,1)` from
/// its args — FNV-1a mix + an avalanche finalizer, the seeded RNG scatter/`_rand`
/// build on. Every op is u32 modular (`wrapping_*`), matching Python's `& 0xFFFFFFFF`.
///
/// The quantization `int(round(a*1000.0))` is Python's builtin `round` — round-half-
/// to-EVEN (banker's), NOT `f64::round` (half-away). A single wrong bit here changes
/// EVERY placement, so `round_ties_even` is load-bearing (RESEARCH.md; precedent
/// `relief::py_round_i64`). The `as i64 as u32` cast wraps negatives the two's-
/// complement way Python's `& 0xFFFFFFFF` does.
pub fn hash01(args: &[f64]) -> f64 {
    let mut h: u32 = 2166136261;
    for &a in args {
        let x = (a * 1000.0).round_ties_even() as i64 as u32;
        h = (h ^ x).wrapping_mul(16777619);
    }
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 13;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 16;
    (h as f64) / 4294967296.0
}

#[cfg(test)]
mod hash_tests {
    use super::hash01;
    /// Locks `hash01` against the reference `_vocab._hash01` (hand-computed via
    /// CPython): the exact values scatter's `jittered` coords + `quarter` yaw read
    /// for `seed=1`. A drift here means a u32-wrap or banker's-round divergence.
    #[test]
    fn hash01_matches_reference() {
        // _hash01(0, 8) — jittered ju at idx 0, seed*7+1 for seed=1.
        assert_eq!(hash01(&[0.0, 8.0]), 0.42104746820405126);
        // _hash01(0, 10) — density cull key (seed*7+3); ≤ 1.0 always.
        assert_eq!(hash01(&[0.0, 10.0]), 0.018799907062202692);
        // _hash01(3, 6) — yaw key at i=3 (seed+5): int(0.5366*4)=2 → θ=π.
        assert_eq!(hash01(&[3.0, 6.0]), 0.5366103239357471);
    }
}
