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
pub const STAMP_HEADS: &[&str] =
    &["place", "map", "ring", "radial", "linear", "grid", "chain", "scatter"];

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

/// The most copies that one array makes, the arrays inside it included. The
/// reference holds the same value (`vocab.MAX_COPIES`). The largest corpus array
/// has 210. Without a limit `grid(rows: 100000, cols: 100000)` asked for 1.4 TB and
/// the process ended.
pub const MAX_COPIES: usize = 10_000;

/// The `at:` of an `attach` that is no `(u, v)` pair (`vocab.py::ATTACH_AT`, AF-60).
pub const ATTACH_AT: &str =
    "attach `at:` takes a `(u, v)` pair; for the center of the face write `at:(0.5, 0.5)`";

/// `I-SEAT-TANGENT`: `to:` is a frame that a curved face gave (`vocab.py::SEAT_TANGENT`).
pub fn seat_tangent(fix: &str) -> String {
    format!(
        "`to:` is a frame that `@` took from a curved face. A frame names no host, so the part does not \
         sink into the face: it touches at one line or one point, and its rim stands off. To seat the rim \
         on the face, write {fix} (--no-improve to silence.)"
    )
}

/// `I-SEAT-TANGENT` for a joint (`vocab.py::SEAT_TANGENT_JOINT`).
pub fn seat_tangent_joint(host: &str, at: &str, host_decl: &str) -> String {
    format!(
        "a joint seats on a frame, so the part does not sink into this curved face: it touches at one line \
         or one point, and its rim stands off. For a rim on the face, make a fixed foot, \
         `attach foot to: {host} at: {at} by: (planar(normal: (0, 0, -1)) on foot)`{host_decl}, and put this \
         joint on its other face, `to: ((planar(normal: (0, 0, 1)) on foot) @ center)` (--no-improve to silence.)"
    )
}

/// The most definitions that one evaluation is inside at one time: a `let`, a `param`, a
/// `part`, the body of a `fn` and an instance each count as one. The reference holds the
/// same value (`vocab.MAX_NESTED`). The deepest corpus program has fewer than 20.
/// Without a limit a `fn` that calls itself ended the process with a stack overflow.
pub const MAX_NESTED: usize = 256;

/// A wrong `corner:` of a `sweep` (`vocab.SWEEP_CORNER`).
pub const SWEEP_CORNER: &str =
    "`corner:` of a `sweep` takes `miter`, `pivot` or `fillet(r)`, where `r` is a length";

/// `corner: pivot` with a profile that makes no solid (`vocab.PIVOT_FILLED`).
pub const PIVOT_FILLED: &str = "`corner: pivot` turns a filled profile, which makes a solid: write `disc(r)` \
     or `quad(w, d)`. A path or a point as the profile takes `miter` or `fillet(r)`";

/// `bend` with no path, or with a value that is not one (`vocab.BEND_NEEDS_PATH`).
pub const BEND_NEEDS_PATH: &str = "E-SORT: `bend` needs ONE path in `along:`, for example \
                                   `s |> bend(along: arc((0, 0, 0), 1, 0, pi / 2))`";

/// The refusal of an evaluation that is over [`MAX_NESTED`] (`vocab.TOO_NESTED`).
pub const TOO_NESTED: &str = "E-CONSTR: the evaluation is inside more than 256 definitions — a `fn` or \
                              a shape uses itself with no end, or a chain of `let`s is too long";

/// The refusal of an evaluation that is within [`MAX_NESTED`] and needs more stack than
/// this build has: its expressions are too large.
pub const TOO_LARGE: &str = "E-CONSTR: the evaluation needs more memory for its nested definitions than \
                             this program has — make the chain of `fn`s and `let`s shorter";

/// The E-CONSTR message for a `fn` or a shape whose value needs itself each time
/// (`vocab.endless_msg`).
pub fn endless_msg(kind: &str, name: &str) -> String {
    format!(
        "`{kind} {name}` needs its own value each time, directly or through another {kind}, \
         so it has no end — a copy that stops is under a count: `map(count: min(n, 1)) of {{ … }}`"
    )
}

/// One count argument of a head: its name, its positional slot and its default.
pub type CopyCount = (&'static str, Option<usize>, f64);

/// The count arguments of each head that makes copies (`vocab.COPY_COUNTS`).
pub fn copy_counts(head: &str) -> &'static [CopyCount] {
    match head {
        "grid" => &[("rows", Some(0), 1.0), ("cols", Some(1), 1.0)],
        "linear" | "ring" | "radial" | "map" | "chain" => &[("count", Some(0), 0.0)],
        "scatter" => &[("count", None, 12.0)],
        _ => &[],
    }
}

/// The E-ARG message for a `head` that makes the product of `counts` copies, or
/// `None` when that is within [`MAX_COPIES`]. Twin of `vocab.copies_over`.
pub fn copies_over(head: &str, counts: &[f64]) -> Option<String> {
    const CAP: f64 = 1e15;
    let mut n: u128 = 1;
    for &c in counts {
        let c = if c.is_nan() || c > CAP { CAP + 1.0 } else { c.round_ties_even().max(0.0) };
        n = (n * c as u128).min(CAP as u128 + 1);
    }
    if n <= MAX_COPIES as u128 {
        return None;
    }
    let shown = if n > CAP as u128 { "more than 10^15".to_string() } else { n.to_string() };
    Some(format!("`{head}` makes {shown} copies, and the limit is {MAX_COPIES} for one array"))
}

/// [`copies_over`] as a result, for an evaluator.
/// `vocab.ORGANIC_CELLS`: the settings of `dist: voronoi` and `dist: poisson`.
pub(crate) const ORGANIC_CELLS: [&str; 2] = ["count", "seed"];

/// The `dist:` of a `fracture` or a `panel` that does not write it (`vocab.py::cell_dist`).
pub(crate) fn cell_dist(named: &[(String, crate::ast::Expr)]) -> &'static str {
    if named.iter().any(|(k, _)| ORGANIC_CELLS.contains(&k.as_str())) { "voronoi" } else { "grid" }
}

/// The parts that the target of a `break` names, or `None` (`vocab.py::break_names`).
pub(crate) fn break_names(target: &crate::ast::Expr, parts: &[&str]) -> Option<Vec<String>> {
    use crate::ast::ExprKind;
    let name = |e: &crate::ast::Expr| match &e.kind {
        ExprKind::Name(n) if parts.contains(&n.as_str()) => Some(n.clone()),
        _ => None,
    };
    let names: Vec<String> = match &target.kind {
        ExprKind::Name(n) if n == "all" && !parts.contains(&"all") => parts.iter().map(|p| p.to_string()).collect(),
        ExprKind::List(items) => items.iter().map(name).collect::<Option<_>>()?,
        _ => vec![name(target)?],
    };
    (!names.is_empty()).then_some(names)
}

/// The texts of the errors of `break` (`vocab.py`).
pub(crate) const CLIP_SYNTAX: &str = "a clip is `clip NAME = { … }`, with one `animate` on each line: \
     `clip wave = { animate swing once period: 2 }`";
pub(crate) const SEQUENCE_SYNTAX: &str = "a sequence is `sequence NAME = [ … ]`, a list of clips that play one after \
     the other. A step is the name of a clip or a block of `animate` lines: \
     `sequence grab = [close, { animate arm once period: 1 }]`";
/// The clip of the lines of step `k` (from 1) of `sequence`, when the step has no name. The name of a
/// clip has no space, so the two are never mixed up.
pub(crate) fn step_name(k: usize, sequence: &str) -> String {
    format!("step {k} of {sequence}")
}
/// A clip in a message: "the clip `lift`", or "step 2 of `extend`".
pub(crate) fn clip_words(clip: &str) -> String {
    match clip.rsplit_once(" of ") {
        Some((step, sequence)) => format!("{step} of `{sequence}`"),
        None => format!("the clip `{clip}`"),
    }
}
/// The other words that an author can write for a `rangeset`. `WORD NAME = [` is no statement.
pub(crate) const RANGESET_WORDS: [&str; 4] = ["poses", "motion", "mode", "moveset"];
pub(crate) const RANGESET_SYNTAX: &str = "`rangeset NAME = [ … ]` lists the joints and params that move together. An entry is \
     `lift`, `lift over 0..1` or `lift = 0.5`: `rangeset work = [turn, reach over 0..0.8, lift = 45°]`";
/// Does the name of an `animate` line or of an entry of a `rangeset` go into an instance, as
/// `left.shoulder` does?
pub(crate) fn is_member(name: &str) -> bool {
    name.contains('.')
}
/// `path` is `left.shoulder`: the part `left`, and a name inside its shape.
fn in_part(path: &str) -> (&str, &str) {
    path.rsplit_once('.').unwrap_or(("", path))
}
/// `path` goes into a part that is not there.
pub(crate) fn member_no_part(path: &str, part: &str) -> String {
    format!("`{path}`: no part has the name `{part}`. Write the name of a part, a dot and a joint of its shape: `left.shoulder`")
}
/// No joint of the shape in the part has this name. `joints` are the names that it has.
pub(crate) fn member_unknown(path: &str, joints: &[String]) -> String {
    let (part, name) = in_part(path);
    let has = match joints {
        [] => String::new(),
        _ => format!(". Its joints are {}", ticked(&joints.iter().map(String::as_str).collect::<Vec<_>>())),
    };
    format!("`{path}`: the part `{part}` has no joint `{name}`{has}")
}
/// The name is a param of the shape in the part.
pub(crate) fn member_param(path: &str) -> String {
    let (part, name) = in_part(path);
    format!(
        "`{path}` is a param of the shape in `{part}`, and only a joint of a part can move from here. Give \
         the param in the call: `part {part} = …({name}: q)`, with a param `q` \
         of this shape, and write `q` here"
    )
}
/// The joint follows a formula of its shape.
pub(crate) fn member_follows(path: &str) -> String {
    let (part, _) = in_part(path);
    format!(
        "the joint `{path}` follows a formula of its shape, so no line can move it. Give the param of that formula in the \
         call: `part {part} = …(bend: q)`, with a param `q` of this shape, and write `q` here"
    )
}
/// The names in a GLB of the motion outside each clip. A clip of the program has none of them.
pub(crate) const CLIP_NAMES: [&str; 4] = ["loop", "once", "material", "material_once"];
pub(crate) fn clip_name_error(name: &str) -> String {
    format!(
        "the name `{name}` belongs to the motion outside each clip in the exported file. Give \
         it another name"
    )
}
pub(crate) fn clip_again(name: &str) -> String {
    format!("two clips have the name `{name}`. Put their lines in one block, or rename one of them")
}
pub(crate) fn sequence_again(name: &str) -> String {
    format!("a clip or a sequence of this shape has the name `{name}` already. Give this one another name")
}
pub(crate) fn sequence_in_sequence(name: &str) -> String {
    format!("`{name}` is a sequence, and a step is a clip. Write the clips of `{name}` in this list")
}
/// A step names no clip of the shape.
pub(crate) fn no_clip(name: &str, clips: &[&str]) -> String {
    let have = clips.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ");
    let have = if clips.is_empty() { have } else { format!(" The clips are {have}") };
    format!("no clip of this shape has the name `{name}`.{have}")
}
pub(crate) fn step_without_end(clip: &str) -> String {
    format!(
        "{} repeats, so it has no end and the next step never starts. Write `once` on the line \
         that ends the step",
        clip_words(clip)
    )
}
/// W-ANIM-JUMP: step `k` starts `channel` at another value than the step before left it at. `held`
/// is the number of that step, and the value.
pub(crate) fn sequence_jump(sequence: &str, channel: &str, held: (usize, &str), k: usize, start: &str) -> String {
    let (k0, held) = held;
    format!(
        "in the sequence `{sequence}`, `{channel}` jumps: step {k0} leaves it at {held}, and step {k} starts it at \
         {start}. A clip starts at the first value of its range, so write `over {held}..…` in step {k}. To keep the \
         jump, write `# aitna-ignore: W-ANIM-JUMP` on the line of step {k}"
    )
}
pub(crate) fn rangeset_again(name: &str) -> String {
    format!("two rangesets have the name `{name}`. Rename one of them")
}
fn ticked(names: &[&str]) -> String {
    names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
}
pub(crate) fn rangeset_unknown(name: &str) -> String {
    format!(
        "no joint and no param of this shape has the name `{name}`. An entry of a `rangeset` is a joint, the DOF of \
         a joint or a param"
    )
}
/// Two or more joints have the DOF `name`.
pub(crate) fn rangeset_many(name: &str, joints: &[&str]) -> String {
    format!(
        "{} joints have a DOF with the name `{name}`. Write the one that you mean: {}",
        joints.len(),
        ticked(joints)
    )
}
/// The entry `name` is a joint, or the DOF of one, that follows a formula.
pub(crate) fn rangeset_follows(name: &str, joint: &str, params: &[&str]) -> String {
    let what = if name == joint { "the joint" } else { "the DOF of the joint" };
    let fix = if params.is_empty() {
        "Its formula has no param, so it does not move".into()
    } else {
        format!("Write the param that it follows: {}", ticked(params))
    };
    format!("`{name}` is {what} `{joint}`, and it follows a formula. {fix}")
}
pub(crate) fn rangeset_twice(axis: &str, name: &str) -> String {
    let also = if axis == name { String::new() } else { format!(" (`{name}` is its DOF)") };
    format!("this set has `{axis}` already{also}. One set gives an axis one range or one value")
}
pub(crate) fn rangeset_no_range(name: &str) -> String {
    format!(
        "`{name}` has no range, so nobody can say which poses it takes. Give one here, `{name} over 0..1`, or hold it, \
         `{name} = 0`"
    )
}
pub(crate) fn rangeset_outside(name: &str, value: &str, lo: &str, hi: &str) -> String {
    format!("`{name}` goes from {lo} to {hi}, and this set asks for {value}. A set cannot leave the range of its axis")
}
pub(crate) fn rangeset_sort(name: &str, what: &str, got: &str) -> String {
    format!("`{name}`: {what}, got {got}")
}
pub(crate) const RANGESET_OVER: &str = "`over` needs a range, `lo..hi`";
pub(crate) const RANGESET_VALUE: &str = "`=` needs a number";

/// The other words that an author can write for a `loadout`: a named set of values for the params.
pub(crate) const LOADOUT_WORDS: [&str; 4] = ["preset", "variant", "config", "configuration"];
pub(crate) const LOADOUT_SYNTAX: &str = "`loadout NAME = [ … ]` gives params their values. An entry is `param = value`: \
     `loadout scout = [leg_length = 1.4, livery = glacier]`";
/// `default` is each param at its default, and `--loadout all` is each loadout.
pub(crate) const LOADOUT_NAMES: [&str; 2] = ["default", "all"];
pub(crate) fn loadout_name(name: &str) -> String {
    let what = if name == "default" { "the model with each param at its default" } else { "all loadouts together" };
    format!("`{name}` already means {what}. Give this loadout another name")
}
pub(crate) fn loadout_again(name: &str) -> String {
    format!("two loadouts have the name `{name}`. Rename one of them")
}
/// `joint`: the name is a joint, or the DOF of one.
pub(crate) fn loadout_unknown(name: &str, params: &[&str], joint: bool) -> String {
    if joint {
        return format!(
            "`{name}` is a joint, and a loadout gives values to params. For the joints and params that move \
             together, write a `rangeset`"
        );
    }
    let has = if params.is_empty() { String::new() } else { format!(". Its params are {}", ticked(params)) };
    format!("no param of this shape has the name `{name}`{has}")
}
/// The name goes into an instance.
pub(crate) fn loadout_member(path: &str) -> String {
    let (part, name) = in_part(path);
    format!(
        "`{path}` goes into the part `{part}`, and a loadout sets the params of its own shape. Give the param in \
         the call: `part {part} = …({name}: q)`, with a param `q` of this shape, and write `q` here"
    )
}
pub(crate) fn loadout_twice(name: &str) -> String {
    format!("this loadout has `{name}` already. One loadout gives a param one value")
}
pub(crate) fn loadout_value(name: &str) -> String {
    format!(
        "`{name}` has no value. An entry of a `loadout` is `{name} = value`. For the joints and params that move \
         together, write a `rangeset`"
    )
}
pub(crate) fn loadout_option(name: &str, said: &str, options: &[&str]) -> String {
    format!("`{said}` is no option of `{name}`. Its options are {}", ticked(options))
}
pub(crate) fn loadout_constant(name: &str, params: &[&str]) -> String {
    format!(
        "the value of `{name}` reads {}. A loadout is one fixed model, so write a \
         value that no param changes",
        ticked(params)
    )
}
pub(crate) fn loadout_outside(name: &str, value: &str, lo: &str, hi: &str) -> String {
    format!("`{name}` goes from {lo} to {hi}, and this loadout gives it {value}")
}
pub(crate) fn loadout_whole(name: &str, kind: &str, value: &str) -> String {
    format!("`{name}` is a {kind}, so it takes a whole number from 0 up, and not {value}")
}
/// A line of a clip, and a line outside each clip that moves the same thing.
pub(crate) fn clip_and_outside(name: &str, clip: &str, other: &str, what: &str) -> String {
    format!(
        "animate '{name}' in {} moves {what}, and the line `animate {other}` outside \
         the clips moves it too. A player runs the lines outside under each clip, so it would get two \
         motions. Put that line in each clip that needs it, or remove it",
        clip_words(clip)
    )
}
/// A line on a joint, and a line on a param that its DOF follows, in one clip.
pub(crate) fn param_and_joint(name: &str, other: &str, what: &str) -> String {
    format!(
        "animate '{name}' moves {what}, and `animate {other}` moves it too. A joint has one motion: \
         animate the param or the joint, and not both"
    )
}
/// Two lines outside the clips on the params of one joint. One plays one time and one repeats.
pub(crate) fn once_and_loop(name: &str, other: &str, what: &str) -> String {
    format!(
        "animate '{name}' moves {what}, and `animate {other}` moves it too. One of the lines plays one time \
         and the other repeats, so the export makes two animations, and a joint can be in one of them. Give \
         both lines one mode, or put them in one `clip NAME = {{ … }}`"
    )
}
/// Two clips of the assembly whose names in the file are equal. A path is the instances from the
/// root and the clip.
pub(crate) fn clip_twice(name: &str, a: &[String], b: &[String]) -> String {
    let of = |p: &[String]| match p {
        [inst @ .., clip] if !inst.is_empty() => format!("the clip `{clip}` of the instance `{}`", inst.join(".")),
        _ => format!("the clip `{name}` of this shape"),
    };
    format!("E-NAME: two clips get the name `{name}` in the file: {} and {}. Rename one of them", of(a), of(b))
}
/// A clip of each of two instances moves one param of their shape (`vocab.py::clip_of_two`).
pub(crate) fn clip_of_two(clock: &str, a: &[String], b: &[String]) -> String {
    let mut names = clock.rsplit('.');
    let (param, shape) = (names.next().unwrap_or(clock), names.next().unwrap_or(clock));
    let of = |p: &[String]| match p {
        [inst @ .., clip] => format!("the clip `{clip}` of `{}`", inst.join(".")),
        [] => String::new(),
    };
    format!(
        "E-ANIM: {} and {} move `{param}`, a param of the shape `{shape}`. All instances of a shape share \
         such a motion, so a player cannot run one of the two clips alone. Give the param in the call, \
         `{shape}({param}: q)` with a param `q` of this shape, and put `animate q` in a clip here",
        of(a),
        of(b)
    )
}
pub(crate) const BREAK_SYNTAX: &str =
    "a `break` names its parts and its cracks: `break crate with: fracture(count: 20, seed: 3)`";
pub(crate) const BREAK_FORM: &str = "a `break` takes parts of this shape and its cracks: \
     `break crate with: fracture(count: 20)`, `break [board, inlay] with: fracture(…)` or `break all with: fracture(…)`";
pub(crate) const MAP_OF_PIECES: &str = "the pieces of a `fracture` exist only in the mesh, so `map` cannot give you \
     each one. For pieces that a game can move, write `break <part> with: fracture(…)`";
pub(crate) fn break_twice(part: &str) -> String {
    format!("part `{part}` breaks two times. Its pieces come from one set of cracks: name it once")
}
pub(crate) fn break_joint(parts: &[String]) -> String {
    let parts: Vec<String> = parts.iter().map(|p| format!("`{p}`")).collect();
    format!(
        "a `break` holds parts that move against each other ({}), and one piece cannot do that. \
         Write a `break` for each of them",
        parts.join(", ")
    )
}

pub fn check_copies(head: &str, counts: &[i64]) -> Result<(), String> {
    let counts: Vec<f64> = counts.iter().map(|&c| c as f64).collect();
    copies_over(head, &counts).map_or(Ok(()), |m| Err(format!("E-ARG: {m}")))
}

/// The refusal of an array that is over [`MAX_COPIES`] through the arrays inside it
/// (`vocab.nested_copies_over`).
pub fn check_nested_copies(head: &str, total: usize) -> Result<(), String> {
    if total <= MAX_COPIES {
        return Ok(());
    }
    Err(format!(
        "E-ARG: `{head}` makes more than {MAX_COPIES} copies with the arrays inside it, and \
         the limit is {MAX_COPIES} for one array"
    ))
}

/// The message for a retired head, `skin` or `field` (`vocab.py::RETIRED`).
pub fn retired(head: &str) -> &'static str {
    if head == "field" {
        return "remove `field(…)`: every solid has a distance now";
    }
    "`skin` is retired: `loft([a, b, c])` makes one smooth surface through its sections, and \
     `ruled: true` joins them with straight walls"
}

/// The E-SORT text for `of [link(), cube(0.1)]` (`vocab.py::MIXED_CYCLE`, AF-231).
pub const MIXED_CYCLE: &str = "`of [ … ]` has a shape and plain geometry in one list, and a plain \
                               copy has no part name beside the parts of the shape: put the plain \
                               geometry in a shape of its own, `stud = shape { part body = … }`, \
                               and list `stud`";

/// The words of the language that NO kernel builds, each with the spelling to use now
/// (`vocab.py::UNBUILT`). A use is E-UNBUILT, and a binding of a [`RESERVED_UNBUILT`] name is E-BIND.
pub const UNBUILT: &[(&str, &str)] = &[
    ("superfrustum", "`cone`, `loft([...])` or `hull`"),
    ("mesh", "the solid itself"),
];

/// The ones that no binding can take (`vocab.py::RESERVED_UNBUILT`); a `let mesh = …` is legal.
pub const RESERVED_UNBUILT: &[&str] = &["superfrustum"];

/// The E-UNBUILT text of `head`, or `None` for a word that is not in [`UNBUILT`]
/// (`vocab.py::unbuilt_error`).
pub fn unbuilt_error(head: &str) -> Option<String> {
    let (_, instead) = UNBUILT.iter().find(|(w, _)| *w == head)?;
    Some(format!("`{head}` is reserved and is not built yet; use {instead}"))
}

/// The name of item `i` (from 0) of a list in a message (`vocab.py::ordinal`).
pub(crate) fn ordinal(i: usize) -> String {
    const NAMES: [&str; 10] = [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
        "tenth",
    ];
    NAMES.get(i).map_or_else(|| format!("no. {}", i + 1), |s| s.to_string())
}

/// Easing family names — a bare use is an `Ease` value (`easing.FAMILIES`).
pub(crate) fn is_ease_family(word: &str) -> bool {
    EASING_FAMILIES.contains(&word)
}

/// The words that [`is_ease_family`] knows.
pub(crate) const EASING_FAMILIES: &[&str] = &[
    "linear", "sine", "quad", "cubic", "quart", "quint", "expo", "circ", "back", "elastic",
    "bounce", "spring",
];

/// Every built-in operator / combinator / selector head a user calls
/// (`vocab.OPERATOR_HEADS`, the union of `GEOM_PRIM_HEADS`, the layout heads,
/// the detail heads, `SURFACE_SELECTORS`, plus the explicit boolean / solid-op /
/// selector / combinator / transform literals). A CALLABLE binding may not take
/// one of these names: E-SHADOW-HEAD in this checker, and a refusal in the
/// evaluator (`eval.rs::refuse_callable_head`). Frozen from the reference union;
/// kept sorted. `run_tests.py` compares the two sets.
pub(crate) const OPERATOR_HEADS: &[&str] = &[
    "annulus", "arc", "bend", "bevel", "box", "bridge", "cap", "caps", "catmull", "chain", "circle",
    "clamp", "cone", "conical", "connect", "cube", "cyl", "cylindrical", "difference", "disc",
    "edges", "elbow", "extrude",
    "faces", "fill", "fracture", "grid", "halfspace", "hull", "inset", "intersect", "linear",
    "loft", "map", "mirror", "mix", "move", "ngon", "offset", "panel", "place", "planar", "plane",
    "polygon", "polyline", "prism", "quad", "radial", "rect", "remap", "revolve", "ring", "rotate",
    "rotx", "roty", "rotz", "round", "scale", "scatter", "section", "sector", "segment", "shell",
    "skin", "smoothmin", "smoothstep", "sphere", "spherical", "square", "superfrustum", "sweep",
    "thicken", "tubular", "union", "weld",
];

/// The severity tier of a diagnostic code, faithful to `checker.py`
/// `Diagnostic.severity`: the HARD set is `error`; then by prefix `S-`→`style`,
/// `I-`→`improve`, `N-`→`notice`, and everything else (`W-`, plus any `E-` not
/// in HARD) → `lint`. The IDE / service consumes this per-diagnostic so it can
/// gutter-mark by tier; `valid` = parsed AND no `error`-tier diagnostic.
///
/// The HARD list here is the full `checker.py` set (line 32) — it includes
/// `E-RANGE-CHAIN`, which the module-aggregation [`HARD`] const above omits
/// because that code is emitted by the AST-shape layer, never the sem layer, so
/// it never reaches the import-aggregation path. Severity spans BOTH layers, so
/// it must classify `E-RANGE-CHAIN` as an error.
pub fn severity(code: &str) -> &'static str {
    const HARD_SEV: &[&str] = &[
        "E-PARSE", "E-DELIM", "E-NAME", "E-BIND", "E-SORT", "E-CAP", "E-DOF",
        "E-DOF-DRIVER",
        "E-CONSTR", "E-ANIM", "E-ARG", "E-IMPORT", "E-INSTANCE", "E-CALL",
        "E-REL-OVERRIDE", "E-REL-CYCLE", "E-REL-AMBIG", "E-PORT-DEFAULT",
        "E-REL-SUBJECT", "E-PORT-MISSING", "E-PORT-SUBJECT", "E-RESEAT",
        "E-REL-CSG", "E-PORT-VARIANT", "E-PORT-PLACED", "E-FINISH-NOWITH",
        "E-RELIEF-NODEPTH", "E-RANGE-CHAIN", "E-UNIT-DIV", "E-POLYGON-FLAT", "E-DECODE",
        "E-TEX-CHANNEL", "E-TEX-METRIC", "E-SHADOW-HEAD", "E-UNBUILT", "E-IGNORE",
    ];
    if HARD_SEV.contains(&code) {
        "error"
    } else if code.starts_with("S-") {
        "style"
    } else if code.starts_with("I-") {
        "improve"
    } else if code.starts_with("N-") {
        "notice"
    } else {
        "lint"
    }
}

/// The `k` of the name `‹k›` of an open pick (`picks::open_name`).
pub(crate) fn open_index(name: &str) -> Option<usize> {
    name.strip_prefix('‹')?.strip_suffix('›')?.parse().ok()
}

/// `text` with the name of each variant changed back to the name of its shape.
pub fn plain(text: &str) -> String {
    if !text.contains('‹') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('‹') {
        let (before, mark) = rest.split_at(i);
        out.push_str(before);
        let inner = &mark['‹'.len_utf8()..];
        match inner.find(|c: char| !c.is_ascii_digit() && c != ',') {
            Some(j) if inner[j..].starts_with('›') => rest = &inner[j + '›'.len_utf8()..],
            _ => {
                out.push('‹');
                rest = inner;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `PARAM_KIND_SORT` (checker.py 270): a `param`/joint-DOF `kind:` KEYWORD
/// (lowercase — `param x: distance`, distinct from the `ANN_SORT` CAPITALIZED
/// annotation names above, `let x: Distance`) → its distinct numeric Type
/// sort. Ported alongside the decision-3/4 `at:`/`spread:` coordinate-space
/// gates (DECISIONS.md 2026-07-29), which need a `param x: distance`'s NAME
/// to actually infer DISTANCE — found via `fuzz_sem`'s superset gate: every
/// `bind(name, "param"/"dof", …)` site in this file had been hardcoding
/// `Type::new(SCALAR)`, discarding `kind` entirely, so EVERY declared param/
/// DOF kind (not just Distance) was invisible to sort inference on the Rust
/// side — a pre-existing, general port gap, not scoped to this slice's
/// gates. Fixed at its root (this table + the four `bind` call sites that
/// read it) rather than worked around locally, matching the reference
/// exactly; `choice` resolves to its set's elem, SCALAR here (the reference's
/// own fallback) since Rust's Dof/Param nodes don't carry a choice set.
/// The `kind_name` words, exactly as `checker.PARAM_KINDS` holds them (all
/// lowercase). Used to decide whether a spelling needs case normalization.
pub(crate) const PARAM_KIND_WORDS: &[&str] = &[
    "angle", "distance", "length", "count", "index", "scale", "ratio", "bool", "choice",
];

/// Is `name` the clock of an instance (`gun.flex`)? No name of a param has a dot.
pub(crate) fn is_clock_name(name: &str) -> bool {
    name.contains('.')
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
