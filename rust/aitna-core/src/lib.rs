//! `aitna-core` — a Rust reference core for the Aitna language.
//!
//! This is the port described in the Rust-core plan: a faithful
//! reimplementation of the frozen grammar (`spec/GRAMMAR_SPEC.md`, executable
//! form in `grammar_freeze/grammar_peg.py`). It covers the front stage — lexer
//! and PEG parser — conformance-tested against the Python reference over the
//! corpus, plus the checker. The checker is in two layers: [`checker::check`]
//! owns the four AST-shape CHECKER-layer rules of `grammar_freeze/classify.py`
//! (decidable from the parse tree alone), and [`sem::check`] is the semantic
//! layer built on [`types`] — a symbol table + sort-inference `infer` engine
//! covering E-NAME (name resolution), E-SORT (dimension-by-sort plus arg-sort),
//! E-DOF (dof-unit consistency), E-CAP (capability facets on the inferred sort),
//! and E-ARG (argument shape: arity, unknown named channel, positional-where-
//! named, enum-word slots). With a filesystem root ([`sem::check_in`]) it also
//! resolves the module system — [`modules`] loads + recursively checks imported
//! files, and qualified member accesses type against their exports (E-IMPORT for
//! a missing file / parse error / cycle / broken module). Planar-weld
//! coplanarity is a build-time side-condition the static checker cannot see, so
//! — like the reference — it is deferred.
//!
//! Pipeline: [`lexer::lex`] resolves source into a significant-newline token
//! stream, [`parser::parse`] runs the token-PEG, then [`checker::check`] +
//! [`sem::check`] report the diagnostics the grammar parses permissively.
#![forbid(unsafe_code)]

/// The animation baker — `animate` channels resolved, classified and sampled
/// into the node-space curves a glTF animation replays.
mod advisory;
pub mod anim;
/// The bake unwrap — one material laid out on its parts with no shared texel,
/// and the per-texel bake of a field over that layout.
mod arrange;
pub mod atlas;
pub mod ast;
pub mod bend;
/// The exact box of a `bend`.
pub mod bent_extent;
pub mod bevel;
pub mod branch;
pub mod bridge;
pub mod chart;
pub mod checker;
mod clock;
pub mod compile;
pub mod csg;
mod csg_store;
pub mod decal;
pub mod curve;
/// The exact range of a joint DOF that a formula gives.
mod dof_range;
/// Whether a `param` reaches a shape through its DOF expressions alone.
mod depth;
pub mod detail;
pub mod dof_reach;
/// Easing curves — the pure `[0,1] → ℝ` shapers an `animate … ease:` names.
pub mod easing;
/// Checker-gated structured source edits for the static IDE.
pub mod edit;
pub mod edges;
pub mod eval;
/// Exact coplanarity and the exact coincident region — the shared kernel of
/// `W-ZFIGHT`, ported from `aitna/coplanar.py`.
pub mod exact2d;
/// The exact comparison of two values (EQUAL / APART / UNDECIDED), the API of
/// the `W-ZFIGHT` exact layer's Part 1.
pub mod exact;
/// The algebraic tier: exact arithmetic in `Q(zeta_N)(sqrt p ...)`.
pub mod exact_field;
/// Constructive reals: the numeric engine of the exact value layer.
pub mod exact_real;
/// The number of the exact value layer (`W-ZFIGHT` Part 2): an exact value
/// with its lowering, or an INEXACT f64.
pub mod exactnum;
/// The exact extent of a boolean of solids on one axis.
pub mod columns;
/// The exact box of a shape: `bounds(s)`.
pub mod extent;
/// The finish manifest, resolved onto realized meshes — material slots, their
/// PBR records, and the slot each triangle carries.
pub mod finish;
pub mod fmath;
/// The memo of repeated user `fn` calls inside one evaluation environment.
pub mod fn_defaults;
pub mod fn_memo;
mod fold;
pub mod geo;
pub mod geom;
/// SHA-256, for the IDE cache keys the Python service also computes.
pub mod hash;
/// The 3-D convex hull of a point cloud: the operator `hull`, and the point-in-hull
/// test of `I-CARRY`.
pub mod hull;
mod hull_points;
/// The web IDE's server envelopes (`/api/ir`, the geometry rebuild key).
pub mod ide;
/// Instance-context records — the OPT-IN authoring overlay of AF-14, collected
/// while the static compile stamps a distribution.
pub mod instance_records;
pub mod ir;
/// The IR 6.0 wire of exact values: the `$x` side records and their rewrite.
pub mod wire6;
/// Which `hull(…)` gives a flat region: the level of an expression in the text.
pub mod level;
pub mod lexer;
/// From a param to the numbers that it reaches, as a program (instant sliders).
pub mod link;
pub mod loft;
pub mod mass;
pub mod mesh;
pub mod pieces;
pub mod mat4;
pub mod net;
/// Where the parts of a model are: `aitna measure`.
pub mod measure;
pub mod modules;
/// The IDE's authored-structure tree (`/api/outline`) — the structure pane and
/// the shape list, read off the parse tree's spans.
pub mod outline;
/// The exact outlines of flat regions.
pub mod outlines;
pub mod outline2;
pub mod parser;
pub mod part_motion;
mod normal_field;
pub mod pathmath;
mod pick_rows;
/// A `param` that picks a named thing.
pub mod picks;
/// A minimal PNG encoder — the container [`texbake`] writes a baked pattern into.
pub mod png;
/// Numeric-literal roles for the IDE hover annotation (`/api/probe`).
pub mod probe;
/// The build-time geometry review.
pub mod review;
/// Span-exact direct-modelling rewrites for the static IDE.
pub mod rewrite;
/// The TARGET CONSUMER PROFILE table — what each glTF consumer verifiably
/// reads, which is what a GLB writer lowers against.
pub mod profile;
pub mod pyjson;
/// The pure-math realizer — Geo → triangle mesh (no CSG kernel).
pub mod raster_budget;
pub mod realize;
mod param_domain;
mod param_fault;
pub mod region;
pub mod relations;
// relief builds on `chart`/`geo` and serialises through serde_json, so it belongs to
// the same gated tier as them — ungated it silently broke the lean (no-feature) build.
pub mod relief;
pub mod rigmath;
pub mod sdf;
pub mod seat;
/// The seat-decline side channel `I-SEAT-APPROX` reads.
pub mod seat_declines;
mod seat_tangent;
pub mod seeds;
/// Face SELECTION on a realized mesh — the provenance id and the resolvers a
/// `finish` target reads.
pub mod select;
pub mod sem;
pub mod shade;
pub mod shape_motion;
pub mod shader;
mod signature_table;
mod signcall;
mod std_library;
mod signatures;
mod source_text;
pub use signatures::nearest_name;
pub mod solidify;
mod symmetry;
pub mod tape;
/// Blender-free face-selector synthesis for IDE paint authoring.
pub mod sweep_law;
pub mod frame_law;
pub mod pivot_law;
pub mod rounded;
pub mod frame_reads;
pub mod synthesize;
/// The procedural-pattern rasterizer — a `TextureDef` baked to a raster the GLB
/// can carry.
pub mod suppress;
pub mod texbake;
pub mod texeval;
/// The decode elaboration of image leaves (texture-sort plan §2.6, R15).
pub mod texdecode;
pub mod texture_sizes;
/// Stage timings of the build pipeline: the one definition of each stage that
/// the CLI `--timings` record and the wasm `timings` envelope field read.
pub mod timings;
pub mod token;
mod tree;
pub mod types;
pub mod units;
mod tube;
pub use aitna_measure::norm as vecnorm;
pub mod vocab;

pub use checker::{check, Code, Diagnostic};
pub use mat4::Mat4;
pub use parser::{parse, parse_expr, ParseError};
