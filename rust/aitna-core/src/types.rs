//! Aitna sorts, capability facets and subtyping — the type foundation the
//! semantic checker builds on (operational semantics §2).
//!
//! A faithful port of `aitna/types.py`. A [`Type`] is a *sort* (the dimension of
//! a value) plus a set of capability *facets* plus, for a `Group`, its element
//! type. [`subtype`] is the `<:` relation (same sort, capability-superset);
//! [`accepts`] is the requirement check used at operand slots. The semantic
//! checker's `infer` produces `Type`s and the E-SORT / E-DOF / coplanarity rows
//! read them.
//!
//! Sorts and facets are interned string constants (matching the Python
//! reference's string tags) so a later structural-equivalence oracle can compare
//! the two engines' inferred types by their canonical strings.

// ===================== Sorts (the dimension of a value) =====================

/// A 0-D location.
pub const POINT: &str = "Point";
/// A 1-D curve.
pub const PATH: &str = "Path";
/// A 2-D face/ribbon/shell.
pub const SURFACE: &str = "Surface";
/// A 3-D body.
pub const SOLID: &str = "Solid";
/// An oriented 0-D frame (position + basis).
pub const FRAME: &str = "Frame";
/// A set of frames.
pub const FRAMESET: &str = "FrameSet";
/// A group of separable parts.
pub const GROUP: &str = "Group";
/// The empty value `∅`, optionally typed (`elem` carries the inhabited sort).
pub const EMPTY: &str = "Empty";
/// A rotation line (pivot + direction) — split from `Path` by operation, not
/// geometry (D7): hinge/spin rotate *about* an `Axis`; slide/travel move *along*
/// a `Path`. `Axis`→`Path` is the explicit `path(<axis>)` coercion, never a
/// silent subtype.
pub const AXIS: &str = "Axis";

// Non-geometry value sorts used for arithmetic / params / predicates.
/// An untagged number.
pub const SCALAR: &str = "Scalar";
/// A 2-D or 3-D vector literal.
pub const VEC: &str = "Vec";
/// A boolean.
pub const BOOL: &str = "Bool";
/// An anchor value.
pub const ANCHORV: &str = "Anchor";
/// An animation easing curve `[0,1]→ℝ` (§9) — a value sort, not geometry.
pub const EASE: &str = "Ease";
/// A backend-agnostic PBR material description.
pub const MATERIAL: &str = "Material";
/// An image- or procedure-backed map a material channel can carry.
pub const TEXTURE: &str = "Texture";
/// A literal text value (an asset path today).
pub const STRING: &str = "String";
/// A first-class 1-D interval value `lo..hi`, carrying its element kind in
/// `elem` (a numeric `Type`). A value sort, not geometry and not itself numeric.
pub const RANGE: &str = "Range";

// Param kinds are DISTINCT numeric types (local info explicit at the binding).
/// An angle (radians).
pub const ANGLE: &str = "Angle";
/// A signed displacement.
pub const DISTANCE: &str = "Distance";
/// A non-negative extent.
pub const LENGTH: &str = "Length";
/// A cardinal count.
pub const COUNT: &str = "Count";
/// A 0-based index.
pub const INDEX: &str = "Index";
/// A multiplicative factor.
pub const SCALE: &str = "Scale";
/// A `0..1` (or `%`) proportion.
pub const RATIO: &str = "Ratio";

/// Every kind plus the untagged literal `Scalar` is "numeric" (interconverts
/// freely for arithmetic; the kind is carried for readability + domain/lint
/// semantics). Mirrors `types.NUMERIC`.
pub const NUMERIC: &[&str] = &[SCALAR, ANGLE, DISTANCE, LENGTH, COUNT, INDEX, SCALE, RATIO];

/// True iff `sort` is one of the [`NUMERIC`] kinds.
pub fn is_numeric(sort: &str) -> bool {
    NUMERIC.contains(&sort)
}

/// `Shape` = the UNION of the geometric sorts — the family the cheatsheet's
/// Sorts table enumerates and calls "`Shape` = any of these". It is NOT a sort:
/// the op-sem §2 sort grammar has no `Shape` production, and adding one would
/// need cross-sort subtyping, which §2 refuses. It is a PREDICATE over sorts.
/// `Empty` belongs (`∅` inhabits every geometric type, §2). `Axis` does not — a
/// rotation line is a joint handle, split from `Path` by OPERATION (DECISIONS
/// D7). Mirrors `types.SHAPE_SORTS`.
pub const SHAPE_SORTS: &[&str] = &[POINT, PATH, SURFACE, SOLID, FRAME, FRAMESET, GROUP, EMPTY];

/// True iff `t` is a GEOMETRIC value — its sort is in [`SHAPE_SORTS`], and a
/// `Group` also carries a geometric element.
///
/// The recursion is the point: a group of solids is a form, a group of numbers
/// is not. An UNKNOWN element (`None`, or an `Any` element) passes — the checker
/// never guesses. Mirrors `types.is_shape`.
pub fn is_shape(t: &Type) -> bool {
    if !SHAPE_SORTS.contains(&t.sort.as_str()) {
        return false;
    }
    match (t.sort.as_str(), &t.elem) {
        (GROUP, Some(e)) if e.sort != ANY => is_shape(e),
        _ => true,
    }
}

/// The topological dimension of a geometric sort, or `None` for value sorts.
/// Mirrors `types.DIM` (`Point`/`Frame`→0, `Path`/`Axis`→1, `Surface`→2,
/// `Solid`→3).
pub fn dim(sort: &str) -> Option<u8> {
    match sort {
        POINT | FRAME => Some(0),
        PATH | AXIS => Some(1),
        SURFACE => Some(2),
        SOLID => Some(3),
        _ => None,
    }
}

// ===================== Capability facets =====================

/// A `halfspace`, moved or not: it has no end, so a `hull` refuses it.
pub const UNBOUNDED: &str = "Unbounded";
/// A faces selector facet.
pub const FACES: &str = "Faces";
/// An edges selector facet.
pub const EDGES: &str = "Edges";
/// A planar surface/path.
pub const PLANAR: &str = "Planar";
/// A closed path/surface.
pub const CLOSED: &str = "Closed";
/// A one-sided surface.
pub const ONESIDED: &str = "OneSided";
/// A two-sided surface.
pub const TWOSIDED: &str = "TwoSided";
/// A framed path/surface (usable as a sweep rail).
pub const FRAMED: &str = "Framed";
/// A uniform selection.
pub const UNIFORM: &str = "Uniform";
/// A face/edge lying on a `Solid`'s boundary (a true B-rep feature), as opposed
/// to a free `Surface`/`Path`. Required of bevel/round edge selectors (§10).
pub const INCIDENT: &str = "Incident";
/// A `Group` of separable parts actuated by joints (§4.1). Group-only: anything
/// that collapses `Group`→`Solid` drops it for free by sort change.
pub const RIGGED: &str = "Rigged";
/// A `Solid` built along a 1-D rail (a sweep), so it can be sampled by
/// `tube @ t` → an oriented `Frame` at arc-length fraction `t`.
pub const SPINE: &str = "Spine";
/// A profile embedded in a host face's `(u,v)` chart (§3.9) — a mark that
/// conforms to and rides the host surface; consumed by `emboss`/`engrave` and
/// `finish`, refused by booleans/attach/transforms.
pub const CHARTED: &str = "Charted";
/// A plain number that is an integer (`3`, `2 * 3`, `floor(x)`): a count times one is still a
/// count. A facet of the TYPE, so a name for the value does not change what the checker says.
pub const WHOLE: &str = "Whole";
/// A number that has no fraction and is no plain integer: `2 * n`, `i - 1`. It fits where a count
/// is expected, and it changes no kind.
pub const INTEGRAL: &str = "Integral";
/// A vector whose x, y or z has no fraction. `.x` of it is `Integral`.
pub const WHOLE_PARTS: [&str; 3] = ["WholeX", "WholeY", "WholeZ"];
/// A vector with a count in it, `(n, 0, 0)`.
pub const COUNTED: &str = "Counted";

use std::collections::BTreeSet;

/// A value's type: its sort, its capability facets, and (for a `Group`) its
/// element type.
///
/// Facets are held in a `BTreeSet` so a `Type`'s string form is deterministic
/// (sorted), matching the Python reference's `",".join(sorted(...))`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Type {
    /// The sort tag (one of the sort constants above).
    pub sort: String,
    /// The capability facets carried by this value.
    pub facets: BTreeSet<String>,
    /// For a `Group`, the element type; for an `Empty`, the inhabited sort.
    pub elem: Option<Box<Type>>,
}

impl Type {
    /// A bare type of `sort` with no facets and no element.
    pub fn new(sort: &str) -> Type {
        Type {
            sort: sort.to_string(),
            facets: BTreeSet::new(),
            elem: None,
        }
    }

    /// A copy carrying exactly `fs` as its facets (replacing any current set).
    pub fn with_facets<I, S>(&self, fs: I) -> Type
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        Type {
            sort: self.sort.clone(),
            facets: fs.into_iter().map(|s| s.as_ref().to_string()).collect(),
            elem: self.elem.clone(),
        }
    }

    /// A copy with `fs` removed from its facets.
    pub fn drop<I, S>(&self, fs: I) -> Type
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let rm: BTreeSet<String> = fs.into_iter().map(|s| s.as_ref().to_string()).collect();
        Type {
            sort: self.sort.clone(),
            facets: self.facets.difference(&rm).cloned().collect(),
            elem: self.elem.clone(),
        }
    }

    /// A copy with `fs` added to its facets.
    pub fn add<I, S>(&self, fs: I) -> Type
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut facets = self.facets.clone();
        facets.extend(fs.into_iter().map(|s| s.as_ref().to_string()));
        Type {
            sort: self.sort.clone(),
            facets,
            elem: self.elem.clone(),
        }
    }

    /// True iff facet `f` is present.
    pub fn has(&self, f: &str) -> bool {
        self.facets.contains(f)
    }

    /// True iff this is a geometry sort (`Point`/`Path`/`Surface`/`Solid`/
    /// `Frame`/`FrameSet`/`Group`/`Empty`). Mirrors `Type.is_geometry`.
    pub fn is_geometry(&self) -> bool {
        matches!(
            self.sort.as_str(),
            POINT | PATH | SURFACE | SOLID | FRAME | FRAMESET | GROUP | EMPTY
        )
    }
}

impl std::fmt::Display for Type {
    /// The canonical string, byte-identical to Python `Type.__str__`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.sort == GROUP {
            let inner = match &self.elem {
                Some(t) => t.to_string(),
                None => "?".to_string(),
            };
            let tail = if self.facets.is_empty() {
                String::new()
            } else {
                format!("{{{}}}", joined(&self.facets))
            };
            return write!(f, "Group({inner}){tail}");
        }
        if self.sort == EMPTY {
            let s = self.elem.as_ref().map(|t| t.sort.as_str()).unwrap_or("?");
            return write!(f, "∅:{s}");
        }
        if self.facets.is_empty() {
            write!(f, "{}", self.sort)
        } else {
            write!(f, "{}{{{}}}", self.sort, joined(&self.facets))
        }
    }
}

/// `",".join(sorted(facets))` — the `BTreeSet` iterates in sorted order already.
fn joined(facets: &BTreeSet<String>) -> String {
    facets.iter().cloned().collect::<Vec<_>>().join(",")
}

/// `T(sort, *facets)` — a `Type` of `sort` carrying `facets`, no element.
/// Mirrors the `types.T` constructor.
pub fn t(sort: &str, facets: &[&str]) -> Type {
    Type {
        sort: sort.to_string(),
        facets: facets.iter().map(|s| s.to_string()).collect(),
        elem: None,
    }
}

/// `group_of(elem, *facets)` — a `Group` with element type `elem`.
pub fn group_of(elem: Type, facets: &[&str]) -> Type {
    Type {
        sort: GROUP.to_string(),
        facets: facets.iter().map(|s| s.to_string()).collect(),
        elem: Some(Box::new(elem)),
    }
}

/// `range_of(elem)` — a `Range` value carrying its element kind (a numeric
/// `Type`) in `elem`.
pub fn range_of(elem: Option<Type>) -> Type {
    Type {
        sort: RANGE.to_string(),
        facets: BTreeSet::new(),
        elem: elem.map(Box::new),
    }
}

/// The universal top type `Any` — the checker's fallback when a node's sort is
/// unknown (the reference uses `T("Any")`; `Any` participates in no subtyping
/// beyond identity but silences downstream E-SORT).
pub const ANY: &str = "Any";

/// `a <: b` — same sort, capability-superset (§2). `Empty(S)` inhabits any `S`.
/// Faithful port of `types.subtype`.
pub fn subtype(a: &Type, b: &Type) -> bool {
    if a.sort == EMPTY {
        return b.sort == EMPTY
            || a.elem.as_ref().map(|e| e.sort == b.sort).unwrap_or(false)
            || b.sort == a.sort;
    }
    if a.sort != b.sort {
        return false;
    }
    if !b.facets.is_subset(&a.facets) {
        return false;
    }
    if a.sort == GROUP {
        return match (&a.elem, &b.elem) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(ae), Some(be)) => subtype(ae, be),
        };
    }
    true
}

/// Does `got` satisfy a requirement of `want_sort` carrying `want_facets`?
/// Faithful port of `types.accepts`.
pub fn accepts(want_sort: &str, want_facets: &[&str], got: &Type) -> bool {
    if got.sort == EMPTY {
        return got.elem.as_ref().map(|e| e.sort == want_sort).unwrap_or(true);
    }
    if got.sort != want_sort {
        return false;
    }
    want_facets.iter().all(|f| got.facets.contains(*f))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dim_and_numeric_tables() {
        assert_eq!(dim(SOLID), Some(3));
        assert_eq!(dim(SURFACE), Some(2));
        assert_eq!(dim(PATH), Some(1));
        assert_eq!(dim(AXIS), Some(1));
        assert_eq!(dim(POINT), Some(0));
        assert_eq!(dim(FRAME), Some(0));
        assert_eq!(dim(SCALAR), None);
        assert!(is_numeric(ANGLE));
        assert!(is_numeric(SCALAR));
        assert!(!is_numeric(EASE));
    }

    #[test]
    fn facet_ops_are_immutable_copies() {
        let s = t(SURFACE, &[PLANAR]);
        assert!(s.has(PLANAR));
        let closed = s.add([CLOSED]);
        assert!(closed.has(PLANAR) && closed.has(CLOSED));
        assert!(!s.has(CLOSED)); // original untouched
        let bare = closed.drop([PLANAR, CLOSED]);
        assert!(bare.facets.is_empty());
        let only = s.with_facets([INCIDENT]);
        assert!(only.has(INCIDENT) && !only.has(PLANAR));
    }

    #[test]
    fn display_matches_python() {
        // bare sort
        assert_eq!(t(SCALAR, &[]).to_string(), "Scalar");
        // faceted sort — sorted facet list
        assert_eq!(t(SURFACE, &[PLANAR, CLOSED]).to_string(), "Surface{Closed,Planar}");
        // group with element
        assert_eq!(group_of(t(SOLID, &[]), &[]).to_string(), "Group(Solid)");
        assert_eq!(
            group_of(t(SOLID, &[]), &[RIGGED]).to_string(),
            "Group(Solid){Rigged}"
        );
        assert_eq!(group_of_none().to_string(), "Group(?)");
        // typed empty
        let mut e = Type::new(EMPTY);
        e.elem = Some(Box::new(t(SOLID, &[])));
        assert_eq!(e.to_string(), "∅:Solid");
        assert_eq!(Type::new(EMPTY).to_string(), "∅:?");
    }

    fn group_of_none() -> Type {
        Type {
            sort: GROUP.to_string(),
            facets: BTreeSet::new(),
            elem: None,
        }
    }

    #[test]
    fn subtype_same_sort_facet_superset() {
        // superset of required facets <: fewer facets
        let rich = t(SURFACE, &[PLANAR, CLOSED]);
        let poor = t(SURFACE, &[PLANAR]);
        assert!(subtype(&rich, &poor)); // rich has all of poor's facets
        assert!(!subtype(&poor, &rich)); // poor lacks Closed
        // different sort never subtypes
        assert!(!subtype(&t(SOLID, &[]), &t(SURFACE, &[])));
    }

    #[test]
    fn subtype_empty_inhabits_any_sort() {
        let mut empty_solid = Type::new(EMPTY);
        empty_solid.elem = Some(Box::new(t(SOLID, &[])));
        assert!(subtype(&empty_solid, &t(SOLID, &[])));
        assert!(subtype(&empty_solid, &Type::new(EMPTY)));
        // untyped empty inhabits Empty and (via b.sort==a.sort) nothing else
        assert!(subtype(&Type::new(EMPTY), &Type::new(EMPTY)));
    }

    #[test]
    fn subtype_group_element_covariant() {
        let g_solid = group_of(t(SOLID, &[]), &[]);
        let g_any = Type {
            sort: GROUP.to_string(),
            facets: BTreeSet::new(),
            elem: None,
        };
        assert!(subtype(&g_solid, &g_any)); // b.elem None → any element ok
        assert!(!subtype(&g_any, &g_solid)); // a.elem None, b wants Solid
    }

    #[test]
    fn accepts_matches_reference() {
        assert!(accepts(SURFACE, &[PLANAR], &t(SURFACE, &[PLANAR, CLOSED])));
        assert!(!accepts(SURFACE, &[CLOSED], &t(SURFACE, &[PLANAR])));
        assert!(!accepts(SOLID, &[], &t(SURFACE, &[])));
        // typed empty accepts its inhabited sort; untyped empty accepts anything
        let mut e = Type::new(EMPTY);
        e.elem = Some(Box::new(t(SOLID, &[])));
        assert!(accepts(SOLID, &[], &e));
        assert!(!accepts(SURFACE, &[], &e));
        assert!(accepts(SURFACE, &[], &Type::new(EMPTY)));
    }
}
