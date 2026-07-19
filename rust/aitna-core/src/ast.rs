//! The parse tree produced by the token-PEG.
//!
//! This mirrors the tagged tuples the Python reference (`grammar_peg.py`)
//! returns, but as real Rust enums so a `match` is exhaustive. The shapes are
//! deliberately close to the reference so a later structural-equivalence oracle
//! can canonicalize both to the same S-expression.

/// An expression node.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Expr {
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
    /// Prefix operator: `-`, `√`, `∂`, or the `boundary` word.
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
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Block {
    pub locals: Vec<Stmt>,
    pub result: Box<Expr>,
}

/// A parameter/DOF domain.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Domain {
    /// A range domain (a `..` expression).
    Range(Expr),
    /// A choice set `<a, b, c>`.
    Choice(Vec<Expr>),
}

/// The kind tag distinguishing the three `KW NAME '=' expr` statements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum NamedTag {
    Part,
    Anchor,
    Surface,
}

/// A joint degree-of-freedom clause.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Dof {
    /// Derived (coupled): `name = expr`.
    Coupled { name: String, expr: Expr },
    /// A free parameter DOF: `name kind? (in domain)? (rest: expr)?`.
    Param {
        name: String,
        kind: Option<String>,
        domain: Option<Domain>,
        rest: Option<Expr>,
    },
}

/// A statement (top-level, shape body, or block local).
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Stmt {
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
        uv: Option<String>,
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
