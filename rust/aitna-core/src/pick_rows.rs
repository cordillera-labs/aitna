//! What the check of an imported file reads of its picks. [`crate::picks`] makes it, and a module carries it.

use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use crate::token::Span;

/// A row that this module reports: code, text, place, and the shape it is in.
#[derive(Clone, Debug)]
pub struct Row {
    pub code: &'static str,
    pub msg: String,
    pub span: Span,
}

/// What the check of an imported file needs ([`crate::modules::Module::picks`]).
pub struct FilePicks {
    pub rows: Vec<Row>,
    /// The name of each variant → the options that are not the defaults, for a message.
    pub variants: BTreeMap<String, String>,
    pub shapes: Rc<Vec<ShapePicks>>,
}

/// The picks of one shape, as the checker reads them.
pub struct ShapePicks {
    pub shape: String,
    /// `(name, name of the default option, a statement reads it)`.
    pub picks: Vec<(String, String, bool)>,
    /// The names that hold a pick: the picks, and each part or `let` that is one.
    pub units: HashSet<String>,
}
