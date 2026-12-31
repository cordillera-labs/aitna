//! The parse tree produced by the token-PEG.
//!
//! This mirrors the tagged tuples the Python reference (`grammar_peg.py`)
//! returns, but as real Rust enums so a `match` is exhaustive. The shapes are
//! deliberately close to the reference so a later structural-equivalence oracle
//! can canonicalize both to the same S-expression.

use crate::token::Span;
use std::cell::Cell;

/// An expression node: a `kind` plus its source `span`.
///
/// Stage 1 wraps every `ExprKind` with a (currently dummy) [`Span`]; real
/// spans are threaded through the parser in a later stage. Serialization
/// delegates to `kind` (the span is *not* serialized) so `parse --json` stays
/// byte-identical with the pre-span AST.
#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
    /// This expression is the first operand of a `hull`, and the text shows that all
    /// operands lie in one plane `z = c` ([`crate::level`]). It is no part of the AST JSON.
    pub in_plane: Cell<bool>,
    /// The text shows that this operand of a `fill` is an open path ([`crate::level`]).
    pub open_path: Cell<bool>,
}

impl ExprKind {
    /// Wrap this kind with an explicit span.
    pub fn spanned(self, span: Span) -> Expr {
        Expr { kind: self, span, in_plane: Cell::new(false), open_path: Cell::new(false) }
    }
    /// Wrap this kind with a dummy (default) span.
    pub fn bare(self) -> Expr {
        Expr {
            kind: self,
            span: Span::default(),
            in_plane: Cell::new(false),
            open_path: Cell::new(false),
        }
    }
}

impl serde::Serialize for Expr {
    fn serialize<S>(&self, s: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.kind.serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Expr {
    fn deserialize<D>(d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Ok(ExprKind::deserialize(d)?.bare())
    }
}

/// The kind of an expression node (the variants formerly on `Expr`).
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum ExprKind {
    /// Numeric literal (verbatim text, e.g. `"0.36"`, `"25%"`).
    Num(String),
    /// String literal contents.
    Str(String),
    /// A sort name used in expression position (e.g. `Solid`).
    Sort(String),
    /// The empty literal `∅` / `empty`, optionally typed as `empty(Sort)`.
    Empty(Option<String>),
    /// A value reference.
    Name(String),
    /// Prefix operator (`-`, `√`, `∂`, or the `boundary` word), or a postfix
    /// angle unit (`°`, `◌`).
    Unary(String, Box<Expr>),
    /// Infix binary: arithmetic, comparison, or set ops (`∪`/`∩`/`∖` and
    /// the `union`/`intersect`/`difference` words). NOTE: `..` is NOT a `Bin` —
    /// a range is its own first-class node (`Range`), matching the reference AST.
    Bin(String, Box<Expr>, Box<Expr>),
    /// A range constructor `lo..hi` — a first-class node, not a `..` binary
    /// (mirrors the reference `A.Range`). `a..b..c` folds left into a nested
    /// `Range(Range(a,b), c)` (permissive parse; the checker rejects the chain).
    Range(Box<Expr>, Box<Expr>),
    /// Frame/coordinate placement `subject @ coord`.
    At(Box<Expr>, Box<Expr>),
    /// Pipe `lhs |> rhs`.
    Pipe(Box<Expr>, Box<Expr>),
    /// Field access `subject.field`.
    Field(Box<Expr>, String),
    /// Subscript `subject[index]`.
    Subscript(Box<Expr>, Box<Expr>),
    /// A call `head(pos..., named...)`.
    Call {
        head: Box<Expr>,
        pos: Vec<Expr>,
        named: Vec<(String, Expr)>,
    },
    /// A trailing relation clause `head <word> arg` (e.g. `scatter ... on face`,
    /// `x of {…}`).
    Clause {
        word: String,
        head: Box<Expr>,
        arg: Box<Expr>,
    },
    /// A parenthesized tuple with 2+ components `(a, b, c)`.
    Vec(Vec<Expr>),
    /// A bracketed list literal `[a, b, c]`.
    List(Vec<Expr>),
    /// A closure / block `{ params -> body }`.
    /// `{ (name (`:` sort)?),* -> body }`. Each param carries its optional SORT
    /// annotation — the frozen grammar previously discarded it, but it is
    /// load-bearing: a `Frame`-sorted stamp binder receives the copy's frame
    /// value (else the copy index), and E-PORT-PLACED keys on it.
    Closure { params: Vec<(String, Option<String>)>, body: Box<Block> },
}

/// A block body: zero or more locals then a result expression.
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Block {
    pub locals: Vec<Stmt>,
    pub result: Box<Expr>,
}

/// A parameter/DOF domain.
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Domain {
    /// A range domain (a `..` expression).
    Range(Expr),
    /// A choice set `<a, b, c>`.
    Choice(Vec<Expr>),
}

/// The kind tag distinguishing the three `KW NAME '=' expr` statements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum NamedTag {
    Part,
    Anchor,
    Surface,
}

/// A joint degree-of-freedom clause.
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Dof {
    /// Derived (coupled): `name = expr`. `picked`: the formula read a pick, so the option that
    /// is now in it is one of several values (`picks::build` sets it; no source writes it).
    Coupled {
        name: String,
        expr: Expr,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        picked: bool,
    },
    /// A free parameter DOF: `name kind? (in domain)? (rest: expr)?`.
    Param {
        name: String,
        kind: Option<String>,
        domain: Option<Domain>,
        rest: Option<Expr>,
    },
}

/// A statement node: a `kind` plus its source `span`.
///
/// Like [`Expr`], Stage 1 wraps every `StmtKind` with a dummy [`Span`] and
/// delegates serialization to `kind` so `parse --json` is byte-identical.
#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

impl StmtKind {
    /// Wrap this kind with an explicit span.
    pub fn spanned(self, span: Span) -> Stmt {
        Stmt { kind: self, span }
    }
    /// Wrap this kind with a dummy (default) span.
    pub fn bare(self) -> Stmt {
        Stmt {
            kind: self,
            span: Span::default(),
        }
    }
}

impl serde::Serialize for Stmt {
    fn serialize<S>(&self, s: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.kind.serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Stmt {
    fn deserialize<D>(d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Ok(StmtKind::deserialize(d)?.bare())
    }
}

/// The `clip NAME = { … }` that holds an `animate` line. The body of a shape is flat: each line
/// of the block is a statement of the body, so each reader of its `animate` lines sees them.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Clip {
    pub name: String,
    /// The byte where the `clip` starts. Two clips with one name are an error. As the span of a
    /// statement, it is not in the JSON and no part of equality.
    #[serde(skip)]
    pub at: u32,
}

impl PartialEq for Clip {
    fn eq(&self, other: &Clip) -> bool {
        self.name == other.name
    }
}

/// One step of a `sequence`: the clip that it plays. The lines of a step with no name stand in the
/// body before the statement, and their clip is `vocab::step_name`.
pub type Step = Clip;

/// One entry of a `rangeset`: `NAME`, `NAME over lo..hi` or `NAME = value`.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct RangesetAxis {
    /// A joint, a param or a DOF, as in `animate`.
    pub name: String,
    /// The byte where the entry starts. As the span of a statement, it is not in the JSON and no
    /// part of equality.
    #[serde(skip)]
    pub at: u32,
    pub over: Option<Expr>,
    /// The axis is held here.
    pub value: Option<Expr>,
}

impl PartialEq for RangesetAxis {
    fn eq(&self, other: &RangesetAxis) -> bool {
        (&self.name, &self.over, &self.value) == (&other.name, &other.over, &other.value)
    }
}

impl RangesetAxis {
    pub fn exprs(&self) -> impl Iterator<Item = &Expr> {
        self.over.iter().chain(&self.value)
    }
    pub fn exprs_mut(&mut self) -> impl Iterator<Item = &mut Expr> {
        self.over.iter_mut().chain(&mut self.value)
    }
}

/// A statement (top-level, shape body, or block local): the variants formerly
/// on `Stmt`.
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum StmtKind {
    Let {
        name: String,
        /// Optional sort annotation (`let name: Sort = …`). Load-bearing: the
        /// checker validates it against the RHS sort (E-SORT via `check_let_ann`).
        /// The frozen grammar previously discarded it (parsed but dropped).
        ann: Option<String>,
        value: Expr,
    },
    Fn {
        name: String,
        params: Vec<(String, Option<String>)>,
        ret: Option<String>,
        body: Expr,
        /// `(param, its default value)`, in the order of the params.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        defaults: Vec<(String, Expr)>,
    },
    Param {
        name: String,
        kind: Option<String>,
        domain: Option<Domain>,
        default: Option<Expr>,
    },
    Where(Expr),
    /// `part` / `anchor` / `surface` NAME `=` expr.
    Named {
        tag: NamedTag,
        name: String,
        value: Expr,
    },
    /// A top-level value binding `NAME = expr`.
    Def {
        name: String,
        value: Expr,
    },
    Emit(Expr),
    Finish {
        subject: Expr,
        material: Option<Expr>,
        /// The material that fills the part; `material` then covers it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inside: Option<Expr>,
        uv: Option<String>,
    },
    /// `break <part | [parts] | all> with:fracture(…)`: one set of cracks for all the parts.
    Break {
        subject: Expr,
        fracture: Expr,
    },
    Relief {
        /// `emboss` or `engrave`.
        kind: String,
        subject: Expr,
        depth: Option<Expr>,
        material: Option<Expr>,
    },
    Attach {
        subject: Expr,
        to: Option<Expr>,
        by: Option<Expr>,
        at: Option<Expr>,
        roll: Option<Expr>,
        flip: bool,
    },
    Joint {
        name: String,
        kind: String,
        of: Expr,
        on: Option<Expr>,
        to: Option<Expr>,
        by: Option<Expr>,
        reversed: bool,
        dof: Option<Dof>,
    },
    Animate {
        name: String,
        domain: Option<Expr>,
        mode: Option<String>,
        period: Option<Expr>,
        rate: Option<Expr>,
        ease: Option<Expr>,
        /// The clip that holds the line, or `None` outside each clip.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clip: Option<Clip>,
    },
    /// `sequence NAME = [clip, { animate … }]`: clips that play one after the other.
    Sequence {
        name: String,
        steps: Vec<Step>,
    },
    /// `rangeset NAME = [axis, …]`: the axes take each value of their ranges in each combination.
    Rangeset {
        name: String,
        axes: Vec<RangesetAxis>,
    },
    Import {
        path: String,
        alias: Option<String>,
    },
    Shape {
        name: String,
        body: Vec<Stmt>,
    },
}
