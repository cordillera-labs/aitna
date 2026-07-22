//! Vocabulary predicates ported from `aitna/vocab.py` — the geometry-trait tables
//! the chart kernel consults. This slice ports only the flat-surface-prim
//! classifiers (`SURFACE_PRIM_KINDS` / `is_chartable_flat_kind`, `vocab.py:218-232`);
//! the rest of `PRIM_TRAITS` lives inline in the checker (`sem.rs`) and grows here
//! as later chart tiers need it.

/// The 2-D planar surface-prim kinds (`PRIM_TRAITS` where `dim==2 and planar`) —
/// what `_is_surface_value` accepts as a mountable bare prim and `surface_chart`
/// routes to `_flat_chart` (`vocab.py:218`).
pub const SURFACE_PRIM_KINDS: &[&str] = &["disc", "quad", "ngon", "polygon", "annulus", "sector"];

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
