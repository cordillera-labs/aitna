//! Module resolution for Aitna `import` statements — the Rust port of
//! `aitna/modules.py`.
//!
//! ```text
//! import "rel/path" as p       ->   p.tank   (qualified member access)
//! import std "surfaces" as sf  ->   a module of the standard library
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
//!
//! A [`Resolver`] carries the resolution policy (the Rust analog of `modules.py`'s
//! `import_root` / `source_overlays` thread-locals, threaded explicitly): an
//! `import_root` confines resolution so no import escapes a workspace, and
//! `overlays` serve in-memory source before the filesystem for an editor / hosted
//! server. The default is unconfined, disk-only local-dev behaviour.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::ast::{Stmt, StmtKind};
use crate::parser::{parse, STD};

/// A resolution failure carrying a ready-to-report message (the checker attaches
/// it as an `E-IMPORT`). Mirrors `modules.ImportFailure`.
#[derive(Clone, Debug)]
pub struct ImportFailure {
    pub msg: String,
}

/// The standard library: `(module name, source)`, in name order. It is versioned with the
/// language and ships in the binary. `grammar_freeze/gen_std.py` writes the table from
/// `aitna/std/`. A module's path is virtual and is the same in both kernels, because the wire
/// holds it (`source_ref.path`). The default is the shipped library.
#[derive(Clone, Copy, Debug)]
pub struct Library(pub &'static [(&'static str, &'static str)]);

/// The directory of the library modules (`modules.STD_ROOT`).
pub(crate) const STD_ROOT: &str = "/@std";

impl Default for Library {
    fn default() -> Self {
        Library(crate::std_library::MODULES)
    }
}

impl Library {
    fn source(&self, name: &str) -> Option<&'static str> {
        self.0.iter().find(|(n, _)| *n == name).map(|(_, src)| *src)
    }

    fn path(&self, name: &str) -> Result<PathBuf, ImportFailure> {
        if self.source(name).is_some() {
            return Ok(PathBuf::from(format!("{STD_ROOT}/{name}.aitna")));
        }
        let has: Vec<String> = self.0.iter().map(|(n, _)| format!("`{n}`")).collect();
        let list = if has.is_empty() { String::new() } else { format!("; it has {}", has.join(", ")) };
        Err(ImportFailure { msg: format!("the standard library has no module `{name}`{list}") })
    }

    /// `{module name: {export: it can be called}}`: what an unknown name can mean.
    pub(crate) fn index(&self) -> BTreeMap<String, crate::signatures::Callable> {
        let exports = |src: &str| {
            parse(src).unwrap_or_default().iter().filter_map(|st| match &st.kind {
                StmtKind::Fn { name, .. } | StmtKind::Shape { name, .. } => Some((name.clone(), true)),
                StmtKind::Let { name, .. } | StmtKind::Def { name, .. } => Some((name.clone(), false)),
                _ => None,
            }).collect()
        };
        self.0.iter().map(|(name, src)| (name.to_string(), exports(src))).collect()
    }
}

/// Import-resolution policy shared down the whole recursion — the Rust analog of
/// `modules.py`'s `import_root` / `source_overlays` thread-locals, threaded
/// explicitly instead. Default is local-dev behaviour: unconfined, disk-only.
///
/// - `import_root` confines resolution: any import that resolves outside the
///   root fails (a hosted/multi-tenant server wraps each request in one so a
///   program can only import within its own workspace — no `../../etc/passwd`
///   traversal). Because every path funnels through [`resolve_path`], the guard
///   cannot be widened by a stray read elsewhere.
/// - `overlays` map an absolute `.aitna` path to in-memory source, consulted
///   before the filesystem — so an editor / server can check unsaved buffers
///   (or a fully virtual workspace) without writing to disk.
#[derive(Clone, Debug, Default)]
pub struct Resolver {
    /// Confine resolution to this root (absolute + normalised), or `None` for
    /// unconfined. Set via [`Resolver::confined`].
    pub import_root: Option<PathBuf>,
    /// Absolute path → in-memory source, consulted before the filesystem.
    pub overlays: HashMap<PathBuf, String>,
    /// What `import std "…"` reads. A module of it is inside each root.
    pub library: Library,
    /// Modules that [`load`] gives as they are, by absolute path: the elaborated modules of
    /// a program with picks ([`crate::picks`]), which hold the variants of that program.
    pub prepared: HashMap<PathBuf, Rc<Module>>,
}

impl Resolver {
    /// Confine import resolution to `root` (absolutised + lexically normalised).
    /// Mirrors the `modules.import_root` context manager.
    pub fn confined(root: &Path) -> Resolver {
        Resolver {
            import_root: Some(absnorm(root)),
            ..Resolver::default()
        }
    }

    /// Register an in-memory source for the `base_dir`-relative import path
    /// `rel` (with or without the `.aitna` suffix — it is normalised the same
    /// way [`resolve_path`] normalises an import spec, so the overlay key
    /// matches what a resolved `import "rel"` produces). Mirrors a
    /// `modules.source_overlays` entry.
    pub fn add_overlay(&mut self, base_dir: &Path, rel: &str, src: &str) {
        let mut p = rel.trim().trim_matches('"').trim_matches('\'').to_string();
        if !p.ends_with(".aitna") {
            p.push_str(".aitna");
        }
        let key = absnorm(&base_dir.join(p));
        self.overlays.insert(key, src.to_string());
    }
}

/// A parsed file plus its resolved import edges (`modules.Module`).
pub struct Module {
    /// Absolute, normalised path — the cache key.
    pub path: PathBuf,
    /// Top-level AST of the file.
    pub nodes: Vec<Stmt>,
    /// The file's source text — the compile passes need it for span → line/col
    /// provenance of the members they harvest across the import boundary.
    pub src: String,
    /// `alias → child module` for this file's own imports (already resolved).
    pub imports: BTreeMap<String, Rc<Module>>,
    /// The picks of the file, when [`crate::picks`] elaborated it.
    pub picks: Option<Rc<crate::pick_rows::FilePicks>>,
}

impl Module {
    /// The identity of a loaded module, for a scope that names one ([`crate::eval::Scope`]).
    pub(crate) fn id(&self) -> usize {
        self.nodes.as_ptr() as usize
    }
}

impl std::fmt::Debug for Module {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Module({})", self.path.display())
    }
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
        .trim_start_matches(STD)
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
/// resolves to a stable path to report). Finally, under an active `import_root`,
/// a path that escapes the root is rejected — confinement lives here, at the one
/// choke point every import funnels through, so it cannot be bypassed.
///
/// A module of the standard library is inside each root. It imports a sibling by its name.
pub fn resolve_path(
    spec: &str,
    base_dir: &Path,
    cfg: &Resolver,
) -> Result<PathBuf, ImportFailure> {
    let mut p = spec.trim().trim_matches('"').trim_matches('\'').to_string();
    if let Some(name) = p.strip_prefix(STD) {
        return cfg.library.path(name);
    }
    if base_dir == Path::new(STD_ROOT) {
        return cfg.library.path(&p);
    }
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
    confine(lexical_normalize(&abs), cfg.import_root.as_deref())
}

/// Enforce an active import root (`modules._confine`): a resolved path that is
/// not under `root` — both already absolute + normalised — fails. `None` =
/// unconfined. Component-wise `starts_with` matches the reference's
/// `os.path.commonpath([root, path]) == root` for these normalised paths (a
/// sibling like `/proj/libextra` is NOT under `/proj/lib`).
fn confine(path: PathBuf, import_root: Option<&Path>) -> Result<PathBuf, ImportFailure> {
    match import_root {
        Some(root) if !path.starts_with(root) => Err(ImportFailure {
            msg: format!(
                "import resolves outside the import root: '{}' not under '{}'",
                path.display(),
                root.display()
            ),
        }),
        _ => Ok(path),
    }
}

/// Absolutise (against the current dir if relative) and lexically normalise a
/// path — the normalisation `resolve_path` output and an import root / overlay
/// key must share so confinement and overlay lookups compare like with like.
fn absnorm(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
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
/// the active resolution chain: a path already on it is an import cycle. `cfg`
/// carries the resolution policy: an `overlays` source is consulted before the
/// filesystem, and child imports resolve under the same `import_root`
/// confinement. A missing file, parse error, cycle, or confinement escape
/// returns [`ImportFailure`] — propagated up the recursion so the *triggering*
/// import statement gets one diagnostic.
pub fn load(
    path: &Path,
    cache: &mut HashMap<PathBuf, Rc<Module>>,
    stack: &mut Vec<PathBuf>,
    cfg: &Resolver,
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
    if let Some(m) = cfg.prepared.get(path).or_else(|| cache.get(path)) {
        return Ok(m.clone());
    }
    // An overlay (in-memory source) is consulted before the filesystem, so an
    // editor / server can resolve unsaved buffers or a fully virtual workspace.
    let std = path.parent().filter(|d| *d == Path::new(STD_ROOT)).and(path.file_stem());
    let std = std.and_then(|n| cfg.library.source(&n.to_string_lossy()));
    let src = match std.map(str::to_string).or_else(|| cfg.overlays.get(path).cloned()) {
        Some(s) => s,
        None => std::fs::read_to_string(path).map_err(|_| ImportFailure {
            msg: format!("cannot find imported file '{}'", path.display()),
        })?,
    };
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
        if let StmtKind::Import { path: spec, alias } = &st.kind {
            let child = resolve_path(spec, base, cfg)
                .and_then(|cp| load(&cp, cache, stack, cfg));
            match child {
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
        src,
        imports,
        picks: None,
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

/// Compile a static shape body to its `AssetIR`. Errors if a construct outside
/// the static subset is encountered (a joint/instance/finish/param statement, or
/// an expression the evaluator does not yet handle).
/// One file's resolved `import`s, in the form the compile passes read them:
/// `alias → module`, with the module carrying its own AST, source text and path.
///
/// The reference resolves an `alias.member` through the SHARED
/// `instancing.resolve_shape_call` / `_lookup_import_fn` pair, so the checker and
/// the evaluator agree on what an alias names. This port keeps the same one map
/// and feeds both consumers from it: [`instance_of`] (an imported SHAPE is
/// harvested against the MODULE's program, source text and path) and
/// [`Env::in_module`] (an imported `fn` runs in the MODULE's file scope,
/// never the importer's).
///
/// Empty when the file has no `import`, when the caller gave no `base_dir`, or
/// when an import fails to resolve — a failed import is the checker's `E-IMPORT`,
/// and the compile then reports the member as unbound exactly as it does today.
///
/// A recursive sub-shape compile loads its own under [`ShapeHome::resolver`].
#[derive(Clone, Default)]
pub struct Imports {
    modules: BTreeMap<String, std::rc::Rc<Module>>,
}

impl Imports {
    /// Resolve every `import` of `program` against `base_dir`, under `resolver`
    /// (import-root confinement / in-memory overlays — [`Resolver::default`]
    /// is disk-only, unconfined, matching the historic behaviour).
    pub fn load(
        program: &[Stmt],
        base_dir: Option<&std::path::Path>,
        resolver: &Resolver,
    ) -> Imports {
        let Some(dir) = base_dir else { return Imports::default() };
        let mut cache = HashMap::new();
        let mut stack = Vec::new();
        let mut out = BTreeMap::new();
        for st in program {
            let StmtKind::Import { path: spec, alias } = &st.kind else { continue };
            let Ok(abs) = resolve_path(spec, dir, resolver) else { continue };
            if let Ok(m) = load(&abs, &mut cache, &mut stack, resolver) {
                out.insert(alias_of(alias.as_deref(), spec), m);
            }
        }
        Imports { modules: out }
    }

    /// Every resolved `(alias, module)` pair, in alias order — the animation
    /// baker registers each one on its own `Env` (`ease: fx.breathe`).
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&String, &std::rc::Rc<Module>)> {
        self.modules.iter()
    }

    /// The modules by alias.
    pub(crate) fn all(&self) -> &BTreeMap<String, std::rc::Rc<Module>> {
        &self.modules
    }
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

    /// Unconfined resolution  — the common case.
    fn rp(spec: &str, base: &str) -> PathBuf {
        resolve_path(spec, Path::new(base), &Resolver::default()).expect("unconfined resolve never fails")
    }

    #[test]
    fn resolve_path_appends_extension_and_is_absolute() {
        assert_eq!(rp("lib/parts", "/proj/src"), Path::new("/proj/src/lib/parts.aitna"));
        // string-suffix semantics: a dotted stem still gets `.aitna` appended.
        assert_eq!(rp("lib/a.b", "/proj/src"), Path::new("/proj/src/lib/a.b.aitna"));
        // an explicit `.aitna` is kept as-is.
        assert_eq!(rp("lib/parts.aitna", "/proj/src"), Path::new("/proj/src/lib/parts.aitna"));
    }

    #[test]
    fn resolve_path_collapses_dot_dot() {
        // `..` is resolved lexically (no filesystem), so a missing file still
        // yields a stable, normalised path to report.
        assert_eq!(rp("../lib/parts", "/proj/src/cases"), Path::new("/proj/src/lib/parts.aitna"));
        assert_eq!(rp("./parts", "/proj/src"), Path::new("/proj/src/parts.aitna"));
    }

    #[test]
    fn resolve_path_honours_absolute_spec() {
        assert_eq!(rp("/abs/thing", "/proj/src"), Path::new("/abs/thing.aitna"));
    }

    #[test]
    fn confinement_allows_inside_and_rejects_escape() {
        let inside = &Resolver::confined(Path::new("/proj/ws"));
        // a path under the root resolves...
        assert_eq!(
            resolve_path("lib/parts", Path::new("/proj/ws/src"), inside).unwrap(),
            Path::new("/proj/ws/src/lib/parts.aitna")
        );
        // ...but a `..` traversal escaping it fails.
        let esc = resolve_path("../../etc/passwd", Path::new("/proj/ws/src"), inside);
        assert!(esc.is_err(), "escape should be rejected, got {esc:?}");
        // a sibling directory sharing a prefix is NOT inside (component-wise).
        let sib = resolve_path("thing", Path::new("/proj/wsextra"), inside);
        assert!(sib.is_err(), "sibling prefix should be rejected, got {sib:?}");
    }

    #[test]
    fn overlay_is_served_before_the_filesystem() {
        // A confined resolver keyed by base-relative overlay: `load` reads the
        // in-memory source, never the disk, so a nonexistent path still loads.
        let base = Path::new("/virtual/ws");
        let mut r = Resolver::confined(base);
        r.add_overlay(base, "parts", "tank = cyl(0.3, 1.0)\n");
        let path = resolve_path("parts", base, &r).unwrap();
        assert_eq!(path, Path::new("/virtual/ws/parts.aitna"));
        let mut cache = HashMap::new();
        let mut stack = Vec::new();
        let m = load(&path, &mut cache, &mut stack, &r).expect("overlay source loads");
        assert_eq!(m.nodes.len(), 1);
    }
}
