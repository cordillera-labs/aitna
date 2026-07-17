//! Module resolution for Aitna `import` statements — the Rust port of
//! `aitna/modules.py`.
//!
//! ```text
//! import "rel/path" as p     ->   p.tank   (qualified member access)
//! ```
//!
//! `rel/path` resolves relative to the IMPORTING file's directory, with a
//! `.aitna` extension appended if absent. A loaded file's TOP-LEVEL bindings
//! (`let` / `def` / `fn` / `shape`) are its exports; nested imports are not
//! re-exported. Missing files, parse errors, and import cycles are hard errors.
//!
//! This layer is pure (parse + filesystem only, no evaluation, no checking), so
//! the checker ([`crate::sem`]) and any future evaluator can share one resolver
//! and one cycle-detection policy. The checker layers type capture on top.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::ast::Stmt;
use crate::parser::parse;

/// A resolution failure carrying a ready-to-report message (the checker attaches
/// it as an `E-IMPORT`). Mirrors `modules.ImportFailure`.
#[derive(Clone, Debug)]
pub struct ImportFailure {
    pub msg: String,
}

/// A parsed file plus its resolved import edges (`modules.Module`).
pub struct Module {
    /// Absolute, normalised path — the cache key.
    pub path: PathBuf,
    /// Top-level AST of the file.
    pub nodes: Vec<Stmt>,
    /// `alias → child module` for this file's own imports (already resolved).
    pub imports: BTreeMap<String, Rc<Module>>,
}

/// The local name an import binds under: an explicit `as x`, else the path stem
/// (`import "lib/parts"` → `parts`). Mirrors `modules.alias_of`.
pub fn alias_of(alias: Option<&str>, spec: &str) -> String {
    if let Some(a) = alias {
        return a.to_string();
    }
    let stem = spec
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim_end_matches('/')
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(spec);
    stem.strip_suffix(".aitna").unwrap_or(stem).to_string()
}

/// Map an import spec + the importing file's directory to an absolute `.aitna`
/// path — the single import-path choke point (`modules.resolve_path`).
///
/// Quotes are stripped, a missing `.aitna` extension is appended (string-suffix
/// semantics, so `lib/a.b` → `lib/a.b.aitna`), a relative spec is taken relative
/// to `base_dir`, and the result is made absolute and lexically normalised
/// (`.`/`..` collapsed without touching the filesystem, so a missing file still
/// resolves to a stable path to report).
pub fn resolve_path(spec: &str, base_dir: &Path) -> PathBuf {
    let mut p = spec.trim().trim_matches('"').trim_matches('\'').to_string();
    if !p.ends_with(".aitna") {
        p.push_str(".aitna");
    }
    let joined = {
        let pb = PathBuf::from(&p);
        if pb.is_absolute() {
            pb
        } else {
            base_dir.join(pb)
        }
    };
    let abs = if joined.is_absolute() {
        joined
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(joined)
    };
    lexical_normalize(&abs)
}

/// Collapse `.` and `..` components lexically (no filesystem access), keeping the
/// path absolute. `os.path.normpath` parity for the well-behaved absolute paths
/// `resolve_path` produces.
fn lexical_normalize(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out: Vec<Component> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                // Pop a preceding normal component; keep `..` past the root only
                // if there is nothing to pop (defensive — absolute inputs won't).
                match out.last() {
                    Some(Component::Normal(_)) => {
                        out.pop();
                    }
                    _ => out.push(comp),
                }
            }
            other => out.push(other),
        }
    }
    out.iter().map(|c| c.as_os_str()).collect()
}

/// Parse `path` (absolute) and recursively resolve its imports (`modules.load`).
///
/// `cache` memoises by absolute path (a diamond import loads once). `stack` is
/// the active resolution chain: a path already on it is an import cycle. A
/// missing file, parse error, or cycle returns [`ImportFailure`] — propagated up
/// the recursion so the *triggering* import statement gets one diagnostic.
pub fn load(
    path: &Path,
    cache: &mut HashMap<PathBuf, Rc<Module>>,
    stack: &mut Vec<PathBuf>,
) -> Result<Rc<Module>, ImportFailure> {
    if stack.iter().any(|p| p == path) {
        let chain = stack
            .iter()
            .chain(std::iter::once(&path.to_path_buf()))
            .map(|p| basename(p))
            .collect::<Vec<_>>()
            .join(" -> ");
        return Err(ImportFailure {
            msg: format!("import cycle: {chain}"),
        });
    }
    if let Some(m) = cache.get(path) {
        return Ok(m.clone());
    }
    let src = std::fs::read_to_string(path).map_err(|_| ImportFailure {
        msg: format!("cannot find imported file '{}'", path.display()),
    })?;
    let nodes = parse(&src).map_err(|e| ImportFailure {
        msg: format!(
            "imported file '{}' failed to parse: {e}",
            basename(path)
        ),
    })?;

    stack.push(path.to_path_buf());
    let base = path.parent().unwrap_or_else(|| Path::new(""));
    let mut imports: BTreeMap<String, Rc<Module>> = BTreeMap::new();
    let mut err: Option<ImportFailure> = None;
    for st in &nodes {
        if let Stmt::Import { path: spec, alias } = st {
            match load(&resolve_path(spec, base), cache, stack) {
                Ok(child) => {
                    imports.insert(alias_of(alias.as_deref(), spec), child);
                }
                Err(f) => {
                    err = Some(f);
                    break;
                }
            }
        }
    }
    stack.pop();
    if let Some(f) = err {
        return Err(f);
    }

    let module = Rc::new(Module {
        path: path.to_path_buf(),
        nodes,
        imports,
    });
    cache.insert(path.to_path_buf(), module.clone());
    Ok(module)
}

/// The file name (last component) of a path, for cycle-chain / parse messages.
fn basename(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alias_defaults_to_path_stem() {
        assert_eq!(alias_of(None, "lib/parts"), "parts");
        assert_eq!(alias_of(None, "\"lib/parts.aitna\""), "parts");
        assert_eq!(alias_of(Some("p"), "lib/parts"), "p");
    }

    #[test]
    fn resolve_path_appends_extension_and_is_absolute() {
        let base = Path::new("/proj/src");
        assert_eq!(resolve_path("lib/parts", base), Path::new("/proj/src/lib/parts.aitna"));
        // string-suffix semantics: a dotted stem still gets `.aitna` appended.
        assert_eq!(resolve_path("lib/a.b", base), Path::new("/proj/src/lib/a.b.aitna"));
        // an explicit `.aitna` is kept as-is.
        assert_eq!(resolve_path("lib/parts.aitna", base), Path::new("/proj/src/lib/parts.aitna"));
    }

    #[test]
    fn resolve_path_collapses_dot_dot() {
        // `..` is resolved lexically (no filesystem), so a missing file still
        // yields a stable, normalised path to report.
        assert_eq!(
            resolve_path("../lib/parts", Path::new("/proj/src/cases")),
            Path::new("/proj/src/lib/parts.aitna")
        );
        assert_eq!(
            resolve_path("./parts", Path::new("/proj/src")),
            Path::new("/proj/src/parts.aitna")
        );
    }

    #[test]
    fn resolve_path_honours_absolute_spec() {
        assert_eq!(
            resolve_path("/abs/thing", Path::new("/proj/src")),
            Path::new("/abs/thing.aitna")
        );
    }
}
