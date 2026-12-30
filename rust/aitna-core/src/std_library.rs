//! The sources of the standard library. `grammar_freeze/gen_std.py` writes this file.

#[rustfmt::skip]
pub(crate) static MODULES: &[(&str, &str)] = &[
    ("metals", include_str!("std/metals.aitna")),
    ("woods", include_str!("std/woods.aitna")),
];
