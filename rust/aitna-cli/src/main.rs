//! `aitna` — the command-line front-end for the Rust language core.
//!
//! The same `aitna-core` crate powers this native binary and the wasm module
//! (`aitna-wasm`); this is the CLI half of the "drops into both" target.
//!
//! `help.rs` has the page of each command, and `args.rs` its options.

mod args;
mod help;

use std::path::Path;
use std::process::ExitCode;

use args::Args;

use aitna_core::token::Span;

/// A precomputed index of line-start byte offsets for O(log n) byte→(line, col)
/// conversion.
///
/// Matches the Python IDE service contract (`aitna/service.py` `/api/check`
/// emits diagnostics with 1-based `line` and **char-based** `col`): line 1
/// starts at byte 0, and `col` counts Unicode scalar values (chars) from the
/// line start, NOT bytes. The lexer's byte spans are half-open `[start, end)`,
/// so converting `end` yields an exclusive `end_col` that lines up with the
/// reference parser's `end_col = col + char_width` (`parser.py::_tok_end`).
struct LineIndex<'a> {
    src: &'a str,
    /// Byte offset of the start of each line (`starts[0] == 0`; each subsequent
    /// entry is the byte just past a `\n`).
    starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    fn new(src: &'a str) -> Self {
        let mut starts = vec![0usize];
        for (i, b) in src.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        LineIndex { src, starts }
    }

    /// Byte offset → (line, col), both 1-based; `col` counts chars (Unicode
    /// scalar values) from the line start. A default/zero offset maps to
    /// (1, 1); offsets past EOF clamp to the source length. Offsets that land
    /// mid-char (should not happen — token spans are char-aligned) walk back to
    /// the enclosing char boundary rather than panicking.
    fn line_col(&self, off: u32) -> (u32, u32) {
        let mut off = (off as usize).min(self.src.len());
        while off > 0 && !self.src.is_char_boundary(off) {
            off -= 1;
        }
        // Greatest line-start <= off. `starts[0] == 0 <= off` always, so the
        // `Err` branch's `i` is >= 1.
        let line_idx = match self.starts.binary_search(&off) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let line_start = self.starts[line_idx];
        let col = self.src[line_start..off].chars().count() + 1;
        (line_idx as u32 + 1, col as u32)
    }

    /// A half-open byte `Span` → the IDE's diagnostic span object:
    /// `{"line", "col", "end_line", "end_col"}` (1-based line, char-based col;
    /// end is exclusive). Key names + basing match `service.py` exactly.
    fn span_json(&self, sp: Span) -> serde_json::Value {
        let (line, col) = self.line_col(sp.start);
        let (end_line, end_col) = self.line_col(sp.end);
        serde_json::json!({
            "line": line,
            "col": col,
            "end_line": end_line,
            "end_col": end_col,
        })
    }
}

/// The help on stderr, for a command line that names no command.
fn usage() -> ExitCode {
    eprint!("{}", help::TOP);
    ExitCode::from(2)
}

/// A page of the help on stdout: that of the first word that has one, or the first page.
fn print_help(command: &str) -> ExitCode {
    print!("{}", help::page(command).unwrap_or_else(|| help::TOP.into()));
    ExitCode::SUCCESS
}

/// The stack of the thread that runs a command. The compiler descends once for each nested
/// definition and expression, and the main thread has 8 MiB. The system gives the pages
/// when they are used.
const STACK: usize = 256 << 20;

fn main() -> ExitCode {
    let work = || {
        aitna_core::eval::set_stack_budget(STACK - (STACK >> 2));
        run()
    };
    let thread = std::thread::Builder::new().stack_size(STACK).spawn(work);
    match thread.map(|t| t.join()) {
        Ok(Ok(code)) => code,
        Ok(Err(_)) => ExitCode::from(101), // it panicked, and the message is on stderr
        Err(e) => {
            eprintln!("aitna: no thread for the command: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> ExitCode {
    // A debug switch of the evaluator (`aitna_core::fn_memo`): the output is the
    // same in each mode, and `verify` panics where a kept result is wrong.
    match std::env::var("AITNA_FN_MEMO").as_deref() {
        Err(_) | Ok("on") => {}
        Ok("off") => aitna_core::fn_memo::set_mode(aitna_core::fn_memo::Mode::Off),
        Ok("verify") => aitna_core::fn_memo::set_mode(aitna_core::fn_memo::Mode::Verify),
        Ok(other) => {
            eprintln!("aitna: AITNA_FN_MEMO is on, off or verify, not {other:?}");
            return ExitCode::from(2);
        }
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return usage();
    }
    let cmd = args[0].as_str();
    let rest = &args[1..];
    let run: fn(&Args) -> ExitCode = match cmd {
        "parse" => cmd_parse,
        "check" => cmd_check,
        "module-info" => cmd_module_info,
        "ir" => cmd_ir,
        "compile" => cmd_compile,
        "realize" => cmd_realize,
        "review" => cmd_review,
        "measure" => cmd_measure,
        "materials" => cmd_materials,
        "textures" => cmd_textures,
        "anim" => cmd_anim,
        "dump" => cmd_dump,
        "export" => return cmd_export(rest),
        "-V" | "--version" | "version" => |_| {
            println!("aitna {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        },
        // `aitna help review` is `aitna review --help`
        "-h" | "--help" | "help" => |args| match args.files.first() {
            Some(word) if help::page(word).is_none() => unknown_command(word),
            word => print_help(word.map_or("", String::as_str)),
        },
        other => return unknown_command(other),
    };
    match Args::read(cmd, rest) {
        Err(code) => code,
        Ok(args) if args.help => print_help(cmd),
        Ok(args) if args.files.is_empty() && !args.has("--tree") && help::page(cmd).is_some() => {
            eprintln!("aitna {cmd}: name a file, for example `aitna {cmd} model.aitna`. See `aitna {cmd} --help`");
            ExitCode::from(2)
        }
        Ok(args) => run(&args),
    }
}

fn unknown_command(word: &str) -> ExitCode {
    let near = aitna_core::nearest_name(word, help::WORDS).map_or(".".to_string(), |n| format!("; did you mean `{n}`?"));
    eprintln!("aitna: unknown command {word:?}{near} See `aitna --help`");
    ExitCode::from(2)
}

/// `aitna ir <wire.json>...` — read an `aitna_ir` wire file and re-emit it in
/// canonical form (validates the version + confirms a lossless round-trip).
fn cmd_ir(args: &Args) -> ExitCode {
    let check = args.has("--check");
    let files = &args.files;
    let mut had_error = false;
    for path in files {
        let text = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
        };
        match aitna_core::ir::AssetIR::from_wire(&text) {
            Ok(ir) => {
                let wire = ir.to_wire();
                if check {
                    if wire == text {
                        println!("{path}: OK — round-trips byte-for-byte");
                    } else {
                        eprintln!("{path}: DRIFT — re-emitted wire differs");
                        had_error = true;
                    }
                } else {
                    print!("{wire}");
                }
            }
            Err(e) => {
                eprintln!("{path}: {e}");
                had_error = true;
            }
        }
    }
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// `aitna compile [--json] <file|dir>...` — parse + compile each source file's
/// top-level shapes to the canonical IR wire and print them. This exposes the
/// `parse → compile_static → to_wire()` path (the same the `eval_geo` byte-exact
/// goldens exercise) to the whole-corpus Python↔Rust differential
/// (`grammar_freeze/ir_equiv.py`), where `aitna ir` only ROUND-TRIPS an existing
/// wire.
///
/// A FILE argument prints each shape's wire (human form: `path::shape → N lines`);
/// a DIRECTORY is walked recursively for `*.aitna` and emitted as **NDJSON** — one
/// line per top-level shape, in (relpath, source-order) — so the whole corpus is a
/// single subprocess (mirrors `module-info`'s batch shape). Each line carries the
/// path RELATIVE to the walked directory (which the differential arranges to be the
/// repo-relative path, so the wire's `source`/`source_ref.path` provenance matches
/// the reference by construction).
///
/// Each shape line is one of:
///   `{"path", "shape", "wire": "<canonical wire string>"}`            — compiled
///   `{"path", "shape", "error": "<message>"}`                         — SKIP: a
///       construct outside the ported static subset (joint/instance-only tail,
///       texture, import, Weld/Smin/… — the compile returns Err or panics; either
///       way the batch continues, never aborts).
/// A file that will not PARSE emits a single `{"path", "parse_error": "<message>"}`.
/// Provenance (`source` + every `*_source_ref`) is emitted (source = the relpath),
/// so the differential can gate byte-exact and separate a provenance-only delta.
///
/// A FILE argument that the checker refuses emits `{"path", "error", "errors": […]}`, the
/// rows of `check`, and no wire. A file with an error line gives exit code 1. A DIRECTORY is
/// the batch of the differential, whose corpus holds refused programs on purpose: it does not
/// ask the checker, and its exit code is 0.
///
/// `--params` sets the params of the entry-point shape.
fn cmd_compile(args: &Args) -> ExitCode {
    let as_json = args.has("--json");
    let params = args.value("--params").unwrap_or("");
    if let Err(e) = aitna_core::picks::values_from_json(params) {
        eprintln!("aitna compile: --params: {e}");
        return ExitCode::from(2);
    }
    let paths = &args.files;
    let mut had_error = false;
    for path in paths {
        let p = Path::new(path);
        if p.is_dir() {
            let mut files = Vec::new();
            if let Err(e) = collect_aitna(p, &mut files) {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
            files.sort();
            for file in files {
                let rel = file.strip_prefix(p).unwrap_or(&file);
                compile_file_emit(&file, &rel.to_string_lossy(), as_json, params, false);
            }
        } else {
            had_error |= !compile_file_emit(p, path, as_json, params, true);
        }
    }
    // In a directory, a per-shape compile error (an unported construct) is an expected
    // SKIP, NOT a process failure: the batch differential reads a full stream even when
    // the tail is unported.
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Compile every top-level shape in one source file and emit its wire (or a
/// structured SKIP line) under the relative key `rel`. Never aborts the batch: a
/// compile `Err` OR a panic in an unported code path becomes an `error` line. The answer is
/// false after such a line.
fn compile_file_emit(path: &Path, rel: &str, as_json: bool, params: &str, checked: bool) -> bool {
    use aitna_core::ast::StmtKind;

    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            emit_parse_error(rel, &format!("{e}"), as_json);
            return false;
        }
    };
    let prog = match aitna_core::parse(&src) {
        Ok(p) => p,
        Err(e) => {
            emit_parse_error(rel, &e.message(), as_json);
            return false;
        }
    };
    let errors = if checked { check_errors(&src, &path.to_string_lossy()) } else { Vec::new() };
    if !errors.is_empty() {
        let msg = refusal_line(&errors);
        if as_json {
            println!("{}", serde_json::json!({ "path": rel, "error": msg, "errors": errors }));
        } else {
            println!("{rel}: REFUSED — {msg}");
        }
        return false;
    }
    // `import "lib/x" as h` resolves relative to THIS file's directory, exactly as
    // the checker resolves it (`sem::check_in`'s `base_dir`).
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let entry = entry_shape(&prog, path).map(|(name, _)| name.to_string());
    let mut whole = true;
    for st in &prog {
        let (name, body) = match &st.kind {
            StmtKind::Shape { name, body } => (name.as_str(), body.as_slice()),
            _ => continue,
        };
        // Guard the compile: an unported construct may `return Err(..)` OR panic
        // (an `unreachable!`/`todo!` on a not-yet-ported path). Either is a SKIP —
        // catch the panic so one shape can't kill the whole-corpus batch.
        let params = if entry.as_deref() == Some(name) { params } else { "" };
        let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            compile_with(name, body, &src, rel, params, &prog, base_dir)
        }));
        match compiled {
            Ok(Ok(ir)) => {
                let wire = match ir.try_to_wire() {
                    Ok(w) => w,
                    Err(msg) => {
                        emit_shape_error(rel, name, &msg, as_json);
                        whole = false;
                        continue;
                    }
                };
                if as_json {
                    let env = serde_json::json!({
                        "path": rel,
                        "shape": name,
                        "wire": wire,
                    });
                    println!("{env}");
                } else {
                    println!("{rel}::{name} → {} wire lines", wire.lines().count());
                }
            }
            Ok(Err(msg)) => {
                emit_shape_error(rel, name, &msg, as_json);
                whole = false;
            }
            Err(panic) => {
                let msg = panic
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "panic".to_string());
                emit_shape_error(rel, name, &format!("panic: {msg}"), as_json);
                whole = false;
            }
        }
    }
    whole
}

/// The ENTRY POINT of a file: the shape named like the file, else the LAST shape defined —
/// `render.py::main_shape`, which the golden bake used.
fn entry_shape<'a>(prog: &'a [aitna_core::ast::Stmt], path: &Path) -> Option<(&'a str, &'a [aitna_core::ast::Stmt])> {
    let shapes = || {
        prog.iter().filter_map(|st| match &st.kind {
            aitna_core::ast::StmtKind::Shape { name, body } => Some((name.as_str(), body.as_slice())),
            _ => None,
        })
    };
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string());
    shapes().find(|(n, _)| Some(*n) == stem.as_deref()).or_else(|| shapes().last())
}

/// The IR of one shape of the file, with `params` (a JSON object, or an empty text) set.
fn compile_with(
    name: &str,
    body: &[aitna_core::ast::Stmt],
    src: &str,
    rel: &str,
    params: &str,
    prog: &[aitna_core::ast::Stmt],
    base_dir: &Path,
) -> Result<aitna_core::ir::AssetIR, String> {
    let none = std::collections::BTreeMap::new();
    if params.is_empty() {
        return aitna_core::compile::compile_static_in(name, body, src, Some(rel), &none, prog, Some(base_dir));
    }
    if let Some(why) = bad_param(src, rel, name, body, params, base_dir) {
        return Err(why);
    }
    let b = aitna_core::picks::open(src, rel, Some(name), params, Some(base_dir), &Default::default())
        .map_err(|e| e.to_string())?;
    let (name, body) = aitna_core::ide::pick_shape(&b.program, rel, Some(name))?;
    aitna_core::compile::compile_static_with_params(
        name, body, src, Some(rel), &b.params, &b.program, Some(base_dir), &b.resolver,
    )
}

/// The first row of [`check_errors`] in one line, and how many more there are.
fn refusal_line(errors: &[serde_json::Value]) -> String {
    let e = &errors[0];
    let more = if errors.len() > 1 { format!("; {} more", errors.len() - 1) } else { String::new() };
    let word = |k: &str| e[k].as_str().unwrap_or_default().to_string();
    format!("{}: {} (line {}){more}", word("code"), word("msg"), e["line"])
}

/// `aitna realize --json <file|dir>` — realize each source file's ENTRY-POINT
/// shape and print its parts as world-space triangle meshes.
///
/// The emission is the contract `grammar_freeze/mesh_equiv.py` documents and
/// grades against the Blender-baked metric goldens. A FILE prints one JSON
/// object; a DIRECTORY is walked recursively for `*.aitna` and printed as
/// NDJSON, one object per file, with the path RELATIVE to the walked directory.
///
///   `{"aitna_realize":1, "path", "shape", "parts":[{"name","positions","triangles"}]}`
///   `{"aitna_realize":1, "path", "error": "…"}`            — the whole asset
///   a part the realizer cannot handle: `{"name", "error": "why"}`
///
/// A FILE argument that the checker refuses has no mesh: its line has `error`, and `errors`
/// with the rows of `check`. A file with an `error` for the whole asset gives exit code 1. In a
/// directory nothing asks the checker, and the exit code is 0 even when every asset errored:
/// an unported construct is a SKIP for the differential — the `compile --json` rule.
///
/// `--params` sets the params of the entry-point shape.
fn cmd_realize(args: &Args) -> ExitCode {
    let params = args.value("--params").unwrap_or("");
    if let Err(e) = aitna_core::picks::values_from_json(params) {
        eprintln!("aitna realize: --params: {e}");
        return ExitCode::from(2);
    }
    let paths = &args.files;
    let mut had_error = false;
    for path in paths {
        let p = Path::new(path);
        if p.is_dir() {
            let mut files = Vec::new();
            if let Err(e) = collect_aitna(p, &mut files) {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
            files.sort();
            for file in files {
                let rel = file.strip_prefix(p).unwrap_or(&file);
                println!("{}", realize_file_envelope(&file, &rel.to_string_lossy(), params, false));
            }
        } else {
            let env = realize_file_envelope(p, path, params, true);
            if let Some(why) = env["error"].as_str() {
                eprintln!("aitna realize: {path}: {why}");
                had_error = true;
            }
            println!("{env}");
        }
    }
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// `aitna measure <file.aitna>`: where did each part land?
fn cmd_measure(args: &Args) -> ExitCode {
    let [file] = args.files.as_slice() else {
        eprintln!("aitna measure: name one file and no more. See `aitna measure --help`");
        return ExitCode::from(2);
    };
    let asked = if args.value("--loadout") == Some("all") {
        Err("--loadout: name one loadout".to_string())
    } else {
        loadout_builds(args, Path::new(file))
    };
    let asked = asked.and_then(|mut builds| {
        let text = builds.pop().map_or_else(|| args.value("--params").unwrap_or("").to_string(), |b| b.1);
        aitna_core::picks::values_from_json(&text).map_err(|e| format!("--params: {e}"))
    });
    let values = match asked {
        Ok(v) => v,
        Err(e) => {
            eprintln!("aitna measure: {e}");
            return ExitCode::from(2);
        }
    };
    let two = match (args.value("--from"), args.value("--to")) {
        (Some(a), Some(b)) => Some((a, b)),
        (None, None) => None,
        (a, _) => {
            let (has, needs) = if a.is_some() { ("--from", "--to") } else { ("--to", "--from") };
            eprintln!("aitna measure: {has} needs {needs}: name the two parts. See `aitna measure --help`");
            return ExitCode::from(2);
        }
    };
    let mut only: Vec<&str> = args.all("--part").flatten().collect();
    if let (Some((a, b)), true) = (two, only.is_empty()) {
        only = vec![a, b];
    }
    match measure_file(file, values.clone(), &only, two) {
        Ok((shape, m)) => {
            if args.has("--json") {
                let mut v = m.to_json();
                v["aitna_measure"] = 1.into();
                v["path"] = file.as_str().into();
                v["shape"] = shape.into();
                v["params"] = values.into();
                println!("{v}");
            } else {
                let set: Vec<String> = values.iter().map(|(k, v)| format!("{k} = {v}")).collect();
                let at = if set.is_empty() { String::new() } else { format!(" at {}", set.join(", ")) };
                print!("{shape}{at}\n{}", m.text());
            }
            if m.failed() { ExitCode::FAILURE } else { ExitCode::SUCCESS }
        }
        Err(why) => {
            eprintln!("aitna measure: {file}: {why}");
            if args.has("--json") {
                println!("{}", serde_json::json!({"aitna_measure": 1, "path": file, "error": why}));
            }
            ExitCode::FAILURE
        }
    }
}

fn measure_file(
    file: &str,
    values: serde_json::Map<String, serde_json::Value>,
    only: &[&str],
    two: Option<(&str, &str)>,
) -> Result<(String, aitna_core::measure::Measurement), String> {
    let path = Path::new(file);
    let src = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let prog = aitna_core::parse(&src).map_err(|e| format!("parse: {}", e.message()))?;
    let errors = check_errors(&src, file);
    if !errors.is_empty() {
        return Err(refusal_line(&errors));
    }
    let (name, body) = entry_shape(&prog, path).ok_or("no top-level shape to measure (a library module)")?;
    let declared = param_names(body);
    let (params, dofs) = aitna_core::measure::split(values, &declared);
    let params = if params.is_empty() { String::new() } else { serde_json::Value::from(params).to_string() };
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let ir = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        compile_with(name, body, &src, file, &params, &prog, base_dir)
    }))
    .map_err(|panic| format!("panic: {}", panic_message(&panic)))??;
    let dofs = aitna_core::measure::dofs(&ir, &dofs, &declared).map_err(|e| format!("--params: {e}"))?;
    let mut m = aitna_core::measure::measure(&ir, &dofs, only)?;
    if let Some((from, to)) = two {
        m.between = Some(aitna_core::measure::between(&ir, &dofs, from, to)?);
    }
    Ok((name.to_string(), m))
}

/// The builds that `--loadout` asks for: the name of each one, and its values with those of `--params` on
/// top. `default` is the build with no value, and `all` is that one and each loadout.
fn loadout_builds(args: &Args, path: &Path) -> Result<Vec<(String, String)>, String> {
    let Some(want) = args.value("--loadout") else { return Ok(Vec::new()) };
    let own = aitna_core::picks::values_from_json(args.value("--params").unwrap_or("")).map_err(|e| format!("--params: {e}"))?;
    let src = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let found = aitna_core::compile::loadouts(&src, &path.to_string_lossy(), None, Some(base_dir), &Default::default())?;
    let default = ("default".to_string(), Default::default());
    let all: Vec<_> = std::iter::once(default).chain(found.into_iter().map(|l| (l.name, l.values))).collect();
    let names: Vec<&str> = all.iter().map(|l| l.0.as_str()).collect();
    if want != "all" && !names.contains(&want) {
        let has = match names.len() {
            1 => "the shape has no loadout".to_string(),
            _ => format!("its loadouts are {}", names[1..].join(", ")),
        };
        return Err(match aitna_core::nearest_name(want, &names) {
            Some(near) => format!("--loadout: no loadout `{want}`; did you mean `{near}`?"),
            None => format!("--loadout: no loadout `{want}`; {has}"),
        });
    }
    let json = |mut values: serde_json::Map<String, serde_json::Value>| {
        values.extend(own.clone());
        if values.is_empty() { String::new() } else { serde_json::Value::Object(values).to_string() }
    };
    let asked = all.into_iter().filter(|l| want == "all" || l.0 == want);
    Ok(asked.map(|(name, values)| (name, json(values.into_iter().collect()))).collect())
}

fn cmd_review(args: &Args) -> ExitCode {
    let tier_arg = args.value("--tier").unwrap_or("standard");
    let Some(tier) = aitna_core::review::Tier::parse(tier_arg) else {
        eprintln!("aitna: unknown review tier {tier_arg:?}");
        return ExitCode::from(2);
    };
    let params = args.value("--params").unwrap_or("");
    if let Err(e) = aitna_core::picks::values_from_json(params) {
        eprintln!("aitna review: --params: {e}");
        return ExitCode::from(2);
    }
    let mut opts = aitna_core::review::Options::default();
    // `N`, `N,M` or `N,M,W`: the samples of the animation and of the domain box, and the work of
    // the search for one pair.
    if let Some(v) = args.value("--clash-samples") {
        let ns: Option<Vec<usize>> = v.split(',').map(|n| n.trim().parse().ok()).collect();
        opts.clash_samples = match ns.as_deref() {
            Some([path]) if *path >= 2 => {
                aitna_core::review::ClashSamples { path: *path, ..opts.clash_samples }
            }
            Some([path, domain]) if *path >= 2 => {
                aitna_core::review::ClashSamples { path: *path, domain: *domain, ..opts.clash_samples }
            }
            Some([path, domain, search]) if *path >= 2 => {
                aitna_core::review::ClashSamples { path: *path, domain: *domain, search: *search as u64 }
            }
            _ => {
                eprintln!("aitna: --clash-samples={v:?}: write N or N,M or N,M,W with N of at least 2");
                return ExitCode::from(2);
            }
        };
    }
    if let Some(v) = args.value("--clash-ceiling") {
        let Ok(n) = v.parse() else {
            eprintln!("aitna: --clash-ceiling={v:?}: write a whole number of contact triangles");
            return ExitCode::from(2);
        };
        opts.clash_ceiling = Some(n);
    }
    opts.list_reach = args.has("--list-reach");
    let mut sink = args.all("--timings").next_back().map(TimingsSink::new);
    let paths = &args.files;
    // The envelope is the same bytes with and without `--timings`: the record
    // goes to its own sink, never into the envelope.
    let mut review = |file: &Path, rel: &str, params: &str, loadout: Option<&str>| {
        let run = || review_file_envelope(file, rel, tier, opts, params);
        let mut env = match sink.as_mut() {
            // a recorder sees one thread, so a review uses one core below it
            Some(sink) => {
                let (env, t) = aitna_core::timings::collect(aitna_core::timings::native_clock, run);
                sink.push("review", rel, &t.to_json());
                env
            }
            None => run(),
        };
        if let Some(name) = loadout {
            env["loadout"] = name.into();
        }
        println!("{env}");
        env.get("error").is_none() && env.get("errors").is_none()
    };
    let mut one = |file: &Path, rel: &str| match loadout_builds(args, file) {
        Ok(builds) if builds.is_empty() => review(file, rel, params, None),
        Ok(builds) => builds.iter().fold(true, |ok, (name, values)| review(file, rel, values, Some(name)) & ok),
        Err(why) => {
            eprintln!("aitna review: {rel}: {why}");
            println!("{}", serde_json::json!({ "aitna_review": 1, "path": rel, "error": why }));
            false
        }
    };
    let mut whole = true;
    for path in paths {
        let p = Path::new(path);
        if p.is_dir() {
            let mut files = Vec::new();
            if let Err(e) = collect_aitna(p, &mut files) {
                eprintln!("aitna: {path}: {e}");
                return ExitCode::FAILURE;
            }
            files.sort();
            for file in files {
                let rel = file.strip_prefix(p).unwrap_or(&file);
                one(&file, &rel.to_string_lossy());
            }
        } else {
            whole &= one(p, path);
        }
    }
    if let Some(sink) = sink {
        sink.finish();
    }
    // a FILE that the checker refuses, or that has no review; a directory is a batch
    if whole { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Why `--params` cannot hold for a shape: a name that the shape does not declare, a value
/// outside the kind or the domain of its param, or a `where` that is false at the values
/// (E-CONSTR).
fn bad_param(
    src: &str,
    path: &str,
    shape: &str,
    body: &[aitna_core::ast::Stmt],
    params: &str,
    base_dir: &Path,
) -> Option<String> {
    let values = match aitna_core::picks::values_from_json(params) {
        Ok(v) if v.is_empty() => return None, // the checker judges the defaults
        Ok(v) => v,
        Err(e) => return Some(format!("--params: {e}")),
    };
    if let Some(why) = unknown_param(body, &values) {
        return Some(why);
    }
    let b = match aitna_core::picks::open(
        src, path, Some(shape), params, Some(base_dir), &Default::default(),
    ) {
        Ok(b) => b,
        Err(e) => return Some(format!("--{e}")),
    };
    // a `where` can read a pick, so the question goes to the program with its picks in place
    let (_, body) = aitna_core::ide::pick_shape(&b.program, path, Some(shape)).ok()?;
    aitna_core::compile::param_refusal(shape, body, &b.params, &b.program, Some(base_dir), &b.resolver)
        .map(|why| format!("--params: E-CONSTR: {why}"))
}

fn param_names(body: &[aitna_core::ast::Stmt]) -> Vec<&str> {
    body.iter()
        .filter_map(|st| match &st.kind {
            aitna_core::ast::StmtKind::Param { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect()
}

/// A value for a name that the shape does not declare would change nothing, and the answer
/// would be that of the defaults.
fn unknown_param(
    body: &[aitna_core::ast::Stmt],
    params: &serde_json::Map<String, serde_json::Value>,
) -> Option<String> {
    let names = param_names(body);
    let name = params.keys().find(|k| !names.contains(&k.as_str()))?;
    Some(match aitna_core::nearest_name(name, &names) {
        Some(near) => format!("--params: the shape has no param `{name}`; did you mean `{near}`?"),
        None if names.is_empty() => format!("--params: the shape has no param `{name}`; it has none"),
        None => format!("--params: the shape has no param `{name}`; it has {}", names.join(", ")),
    })
}

/// The `aitna review --json` envelope for one source file — the candidate side
/// of `grammar_freeze/geo_review_equiv.py`.
///
/// `Review::envelope` owns the fields. Each `not_run` row also goes to stderr as
/// one line, so a person at a terminal reads "not measured" too. So does each error of
/// `check`: a refused program gets the review that it can have, and its errors with it.
fn review_file_envelope(
    path: &Path,
    rel: &str,
    tier: aitna_core::review::Tier,
    opts: aitna_core::review::Options,
    params_json: &str,
) -> serde_json::Value {
    use aitna_core::ast::StmtKind;

    let fail = |msg: String| serde_json::json!({"aitna_review": 1, "path": rel, "error": msg});

    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => return fail(format!("{e}")),
    };
    let prog = match aitna_core::parse(&src) {
        Ok(p) => p,
        Err(e) => return fail(format!("parse: {}", e.message())),
    };
    let shapes: Vec<(&str, &[aitna_core::ast::Stmt])> = prog
        .iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => Some((name.as_str(), body.as_slice())),
            _ => None,
        })
        .collect();
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string());
    let entry = shapes
        .iter()
        .find(|(n, _)| Some(*n) == stem.as_deref())
        .or_else(|| shapes.last());
    let Some((name, body)) = entry.copied() else {
        return fail("no top-level shape to review (a library module)".into());
    };
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    if let Some(why) = bad_param(&src, rel, name, body, params_json, base_dir) {
        return fail(why);
    }
    // The review of a program that the checker refuses has the rows of `check` with it.
    let errors = check_errors(&src, &path.to_string_lossy());
    for e in &errors {
        eprintln!("aitna review: {rel}: {}", refusal_line(std::slice::from_ref(e)));
    }
    let with_errors = |mut env: serde_json::Value| {
        if !errors.is_empty() {
            env["errors"] = errors.clone().into();
        }
        env
    };
    // a default outside its own domain is no design of the program
    if let Some(e) = errors.iter().find(|e| e["code"] == "E-CONSTR") {
        return with_errors(fail(refusal_line(std::slice::from_ref(e))));
    }
    let fail = |msg: String| with_errors(fail(msg));
    let build = match aitna_core::picks::open(
        &src, rel, Some(name), params_json, Some(base_dir), &Default::default(),
    ) {
        Ok(b) => b,
        Err(e) => return fail(e.to_string()),
    };
    let (prog, params, resolver) = (&build.program, &build.params, build.resolver);
    let (name, body) = match aitna_core::ide::pick_shape(prog, rel, Some(name)) {
        Ok(s) => s,
        Err(e) => return fail(e),
    };
    // The compile runs inside a seat-decline collector: `I-SEAT-APPROX` is not a
    // geometry rule, and its evidence exists only while the seat pass runs
    // (`seat_declines`, and `E.EVAL_SEAT_DECLINES` in the reference).
    let compile = || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            aitna_core::compile::compile_static_with_params(
                name,
                body,
                &src,
                Some(rel),
                params,
                prog,
                Some(base_dir),
                &resolver,
            )
        }))
    };
    let ((compiled, reads), declines) =
        aitna_core::seat_declines::collect(|| aitna_core::frame_reads::collect(compile));
    let ir = match compiled {
        Ok(Ok(ir)) => ir,
        Ok(Err(msg)) => return fail(msg),
        Err(panic) => return fail(format!("panic: {}", panic_message(&panic))),
    };
    let motion = aitna_core::review::Motion {
        shape: name,
        body,
        src: &src,
        source: Some(rel),
        params,
        program: prog,
        base_dir: Some(base_dir),
        resolver: &resolver,
        reads: Some(&reads),
    };
    // the reviews of the options below use the shapes of this one
    let shapes = aitna_core::review::Shapes::default();
    let reviewed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        aitna_core::review::review_with(&ir, body, tier, &declines, Some(&motion), opts, &shapes, None)
    }));
    let out = match reviewed {
        Ok(r) => r,
        Err(panic) => return fail(format!("panic: {}", panic_message(&panic))),
    };
    for n in &out.not_run {
        eprintln!("aitna review: {rel}: {}", n.line());
    }
    if out.mixed_poses > 0 {
        eprintln!(
            "aitna review: {rel}: {} mixed poses of the joints, and a search for each two parts. A thin contact can stay \
             unseen; `--clash-samples=12,256` reads more",
            out.mixed_poses
        );
    }
    if !out.overlap_at_rest.is_empty() {
        let n = out.overlap_at_rest.len();
        eprintln!(
            "aitna review: {rel}: {n} pair{} of parts overlap at rest, and the motion goes no deeper. A pin in its hole does \
             that, and a wrong rest pose too: look at `overlap_at_rest` in the JSON",
            if n == 1 { "" } else { "s" }
        );
    }
    if !out.not_moved.is_empty() {
        eprintln!(
            "aitna review: {rel}: not moved: {} (no joint follows them; test other values with --params)",
            out.not_moved.join(", ")
        );
    }
    let mut env = out.envelope(rel, name, tier);
    let target = aitna_core::review::options::Target {
        src: &src,
        path: rel,
        shape: Some(name),
        values: params_json,
        base_dir: Some(base_dir),
        resolver: &Default::default(),
        tier,
        opts,
        shapes: &shapes,
    };
    let options = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        target.options(&out.advisories).iter().map(|o| o.to_json()).collect::<Vec<_>>()
    }));
    match options {
        // the envelope of a program with no pick has no such key
        Ok(rows) if rows.is_empty() => {}
        Ok(rows) => env["options"] = rows.into(),
        Err(panic) => return fail(format!("the review of an option: panic: {}", panic_message(&panic))),
    }
    with_errors(env)
}

/// The `aitna realize --json` envelope for one source file. Never panics out:
/// an unported code path inside the compiler or the realizer becomes an
/// `error` field, so one asset cannot kill a whole-corpus batch.
///
/// Carries a `"ms"` field — wall time for THIS file's parse + compile +
/// realize, the per-asset evidence `grammar_freeze`'s `--timing-json` reads
/// (`ir_equiv`'s STAGE4_BASELINE work established the pattern of embedding a
/// cheap, always-on measurement in the envelope rather than a separate pass).
fn realize_file_envelope(path: &Path, rel: &str, params: &str, checked: bool) -> serde_json::Value {
    let (mut v, ms) = with_ms(|| realize_file_envelope_impl(path, rel, params, checked));
    stamp_ms(&mut v, ms);
    v
}

fn realize_file_envelope_impl(path: &Path, rel: &str, params: &str, checked: bool) -> serde_json::Value {
    let fail = |msg: String| serde_json::json!({"aitna_realize": 1, "path": rel, "error": msg});

    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => return fail(format!("{e}")),
    };
    let prog = match aitna_core::parse(&src) {
        Ok(p) => p,
        Err(e) => return fail(format!("parse: {}", e.message())),
    };
    let errors = if checked { check_errors(&src, &path.to_string_lossy()) } else { Vec::new() };
    if !errors.is_empty() {
        let mut env = fail(refusal_line(&errors));
        env["errors"] = errors.into();
        return env;
    }
    let Some((name, body)) = entry_shape(&prog, path) else {
        return fail("no top-level shape to realize (a library module)".into());
    };
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        compile_with(name, body, &src, rel, params, &prog, base_dir)
    }));
    let ir = match compiled {
        Ok(Ok(ir)) => ir,
        Ok(Err(msg)) => return fail(msg),
        Err(panic) => return fail(format!("panic: {}", panic_message(&panic))),
    };
    serde_json::json!({
        "aitna_realize": 1,
        "path": rel,
        "shape": name,
        "parts": realize_parts(&ir),
    })
}

/// `aitna materials --json <file|dir>` — the finish manifest resolved onto each
/// part's realized mesh, as the material VECTOR
/// `grammar_freeze/material_equiv.py` grades.
///
/// Framing is `realize --json`'s, key for key: one JSON object per file, NDJSON
/// over a directory, an `error` field at either the asset or the part level, and
/// exit 0 even when every asset errored. A batch must not die on one asset.
///
/// `area` is world-space and RAW. The gate computes `area_fraction` from these
/// numbers itself, so there is ONE arithmetic implementation of the metric.
fn cmd_materials(args: &Args) -> ExitCode {
    let paths = &args.files;
    let mut had_error = false;
    for path in paths {
        let p = Path::new(path);
        if p.is_dir() {
            let mut files = Vec::new();
            if let Err(e) = collect_aitna(p, &mut files) {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
            files.sort();
            for file in files {
                let rel = file.strip_prefix(p).unwrap_or(&file);
                println!("{}", materials_file_envelope(&file, &rel.to_string_lossy()));
            }
        } else {
            println!("{}", materials_file_envelope(p, path));
        }
    }
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// `aitna textures --json <file|dir>` — one NDJSON envelope per asset carrying
/// every `TextureDef` the asset's finishes name, RASTERIZED.
///
/// The instrument this feeds is `grammar_freeze/texture_equiv.py`. It grades
/// the raster and nothing else, so this command does no realize and no finish
/// resolution: a pattern raster is a pure function of the `TextureDef`, and
/// which part wears it is `material_equiv`'s question.
///
/// The order is the wire's — finishes in `ir.finishes` order, channels in a
/// fixed order — and each record ECHOES the `TextureDef` it baked. The IR wire
/// is already gated byte-exact between the two implementations, so a mismatched
/// echo is a structural failure and not a raster failure.
fn cmd_textures(args: &Args) -> ExitCode {
    if let Some(file) = args.value("--tree") {
        return cmd_texture_trees(Path::new(file));
    }
    let paths = &args.files;
    let mut had_error = false;
    for path in paths {
        let p = Path::new(path);
        if p.is_dir() {
            let mut files = Vec::new();
            if let Err(e) = collect_aitna(p, &mut files) {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
            files.sort();
            for file in files {
                let rel = file.strip_prefix(p).unwrap_or(&file);
                println!("{}", textures_file_envelope(&file, &rel.to_string_lossy()));
            }
        } else {
            println!("{}", textures_file_envelope(p, path));
        }
    }
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// `aitna textures --tree <cases.json>` — grade the TEXTURE TREE evaluator.
///
/// The input is `{"base_dir": "…", "cases": [{"name", "tree", "px", "color",
/// "points": [[x, y], …]}]}`. A case with `"solid": {"lo": [3], "span": [3]}`
/// takes the SOLID reading: its points are `[x, y, z]` texture-space positions
/// (`texbake::sample_node_at`). A case with `"chart": true` draws each leaf as a
/// `uv:chart` tile does (`texbake::TexNode::for_chart`). The output is ONE JSON line,
/// `{"aitna_texture_trees": 1, "bump_relief_m", "cases": [{"name", "values",
/// "w", "h", "rgb", "notes", "reads"}]}`. `reads` is `TexNode::reads`. `values` holds `sample_node` at each point, as exact `f64`s.
/// `rgb` is `bake_node` at `px`, base64. A tree the builder refuses carries
/// `"error"` and no values. `grammar_freeze/texture_equiv.py` is the reader.
fn cmd_texture_trees(file: &Path) -> ExitCode {
    use aitna_core::texbake;
    let doc: serde_json::Value = match std::fs::read_to_string(file)
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
    {
        Ok(d) => d,
        Err(e) => {
            eprintln!("aitna: {}: {e}", file.display());
            return ExitCode::FAILURE;
        }
    };
    let base_dir = doc
        .get("base_dir")
        .and_then(serde_json::Value::as_str)
        .map(std::path::PathBuf::from);
    let mut out = Vec::new();
    for case in doc
        .get("cases")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let name = case.get("name").cloned().unwrap_or(serde_json::Value::Null);
        let tree = case.get("tree").unwrap_or(&serde_json::Value::Null);
        let (node, notes) = match texbake::node_from_value_noted(tree, base_dir.as_deref()) {
            Ok(r) => r,
            Err(e) => {
                out.push(serde_json::json!({"name": name, "error": e}));
                continue;
            }
        };
        // A `"chart": true` case draws each leaf as a `uv:chart` TILE does.
        let node = if case.get("chart").and_then(serde_json::Value::as_bool) == Some(true) {
            node.for_chart()
        } else {
            node
        };
        // A SOLID case carries the part's texture-space bounding box; its
        // points are 3-D texture-space positions, and an image leaf reads the
        // first two coordinates.
        let vec3 = |v: Option<&serde_json::Value>| -> Option<[f64; 3]> {
            let a = v?.as_array()?;
            Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
        };
        let solid = case
            .get("solid")
            .and_then(|b| Some((vec3(b.get("lo"))?, vec3(b.get("span"))?, vec3(b.get("n")).unwrap_or([0.0; 3]))));
        let values: Vec<[f64; 3]> = case
            .get("points")
            .and_then(serde_json::Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|p| {
                let c = |k: usize| p.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
                let (x, y) = (c(0), c(1));
                match solid {
                    Some((lo, span, n)) => texbake::sample_node_at(
                        &node,
                        &texbake::Sample {
                            uv: [x, y],
                            puv: [x, y],
                            solid: Some(texbake::SolidAt {
                                p: [x, y, c(2)],
                                lo,
                                span,
                                n,
                                mark: false,
                            }),
                        },
                    ),
                    None => texbake::sample_node(&node, x, y),
                }
            })
            .collect();
        let px = case
            .get("px")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as u32;
        let color = case
            .get("color")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let reads = node.reads(solid.is_some());
        let mut rec = serde_json::json!({
            "name": name, "values": values, "notes": notes,
            "reads": {"chart": reads.chart, "space": reads.space},
        });
        if px > 0 {
            let img = texbake::bake_node(&node, px.min(1024), color);
            rec["w"] = serde_json::json!(img.w);
            rec["h"] = serde_json::json!(img.h);
            rec["rgb"] = serde_json::json!(b64(&img.rgb));
        }
        // A `"strip": true` case reports the 1-D strip of the tree: its repeat
        // count (null when the tree is no strip), the first row of the colour
        // strip and of the normal strip, and the strip coordinate of each
        // `"strip_uv": [[px, py, pz, nx, ny, nz], …]` point.
        if case.get("strip").and_then(serde_json::Value::as_bool) == Some(true) {
            let scale = node.strip_scale();
            rec["strip_scale"] = serde_json::json!(scale);
            if let Some(s) = scale {
                let row = |img: texbake::Image| b64(&img.rgb[..img.w as usize * 3]);
                rec["strip_rgb"] = serde_json::json!(row(texbake::bake_strip(&node, s, true)));
                rec["strip_normal_rgb"] =
                    serde_json::json!(row(texbake::bake_strip_normal(&node, s)));
                let uvs: Vec<[f64; 2]> = case
                    .get("strip_uv")
                    .and_then(serde_json::Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .map(|q| {
                        let c = |k: usize| {
                            q.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0)
                        };
                        let dir = texbake::strip_dir([c(3), c(4), c(5)]);
                        texbake::strip_uv([c(0), c(1), c(2)], dir, s)
                    })
                    .collect();
                rec["strip_uv"] = serde_json::json!(uvs);
            }
        }
        out.push(rec);
    }
    println!(
        "{}",
        serde_json::json!({
            "aitna_texture_trees": 1,
            "bump_relief_m": texbake::BUMP_RELIEF_M,
            "cases": out
        })
    );
    ExitCode::SUCCESS
}

/// RFC 4648 base64, standard alphabet with padding. The PNG is binary and the
/// envelope is JSON, so the bytes need a text form; `serde_json` has no binary
/// type and a byte ARRAY would triple the file.
fn b64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(A[(n >> 18) as usize & 63] as char);
        out.push(A[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            A[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            A[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn textures_file_envelope(path: &Path, rel: &str) -> serde_json::Value {
    let (mut v, ms) = with_ms(|| textures_file_envelope_impl(path, rel));
    stamp_ms(&mut v, ms);
    v
}

fn textures_file_envelope_impl(path: &Path, rel: &str) -> serde_json::Value {
    use aitna_core::ast::StmtKind;
    use aitna_core::texbake;

    let fail = |msg: String| serde_json::json!({"aitna_textures": 1, "path": rel, "error": msg});

    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => return fail(format!("{e}")),
    };
    let prog = match aitna_core::parse(&src) {
        Ok(p) => p,
        Err(e) => return fail(format!("parse: {}", e.message())),
    };
    let shapes: Vec<(&str, &[aitna_core::ast::Stmt])> = prog
        .iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => Some((name.as_str(), body.as_slice())),
            _ => None,
        })
        .collect();
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string());
    let entry = shapes
        .iter()
        .find(|(n, _)| Some(*n) == stem.as_deref())
        .or_else(|| shapes.last());
    let Some((name, body)) = entry.copied() else {
        return fail("no top-level shape to realize (a library module)".into());
    };
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        aitna_core::compile::compile_static_in(
            name,
            body,
            &src,
            Some(rel),
            &std::collections::BTreeMap::new(),
            &prog,
            Some(base_dir),
        )
    }));
    let ir = match compiled {
        Ok(Ok(ir)) => ir,
        Ok(Err(msg)) => return fail(msg),
        Err(panic) => return fail(format!("panic: {}", panic_message(&panic))),
    };

    // The channel order is fixed, and `normal:` is absent on purpose: the
    // reference wires a normal texture through a procedural Bump node, never a
    // tangent-space normal map, so there is no raster to grade.
    const CHANNELS: [&str; 4] = ["base_colour", "metallic", "roughness", "emission"];
    let mut out: Vec<serde_json::Value> = Vec::new();
    // A texture tree bakes into an atlas, which has no raster of its own here. The gate
    // prints the number, so that a loss of coverage shows (AF-191).
    let mut trees = 0;
    for (fi, f) in ir.finishes.iter().enumerate() {
        // An unstated channel holds `null` (`∅`); read through `complete` (plan §6).
        let mut mats: Vec<serde_json::Value> = Vec::new();
        if let Some(m) = f.get("material") {
            mats.push(aitna_core::geo::complete_json(m));
        }
        if let Some(c) = f.get("cycle").and_then(serde_json::Value::as_array) {
            mats.extend(c.iter().map(aitna_core::geo::complete_json));
        }
        for (mi, m) in mats.iter().enumerate() {
            for ch in CHANNELS {
                let Some(d) = m.get(ch) else { continue };
                let node = d.get("$").and_then(serde_json::Value::as_str);
                trees += i32::from(node == Some("TexOp"));
                if node != Some("TextureDef") {
                    continue;
                }
                let color = ch == "base_colour" || ch == "emission";
                let img_spec = d
                    .get("image")
                    .and_then(serde_json::Value::as_str)
                    .filter(|s| !s.is_empty());
                let loads =
                    img_spec.is_some_and(|s| aitna_core::finish::image_loads(s, Some(base_dir)));
                let mut rec = serde_json::json!({
                    "finish": fi, "material": mi, "channel": ch, "def": d, "color": color,
                });
                match texbake::spec_from_def(d, loads) {
                    // An author's own image: the raster is the file's, not this
                    // rasterizer's, so there is nothing here to grade.
                    None => {
                        rec["kind"] = serde_json::json!("image");
                    }
                    Some(spec) => {
                        let img = texbake::bake_node(&spec.clone().into(), texbake::PX, color);
                        rec["kind"] = serde_json::json!(spec.kind.name());
                        rec["w"] = serde_json::json!(img.w);
                        rec["h"] = serde_json::json!(img.h);
                        rec["rgb"] = serde_json::json!(b64(&img.rgb));
                        rec["png"] = serde_json::json!(b64(&img.png()));
                    }
                }
                out.push(rec);
            }
            // A travelling emissive trace has no `TextureDef` — the reference
            // drives Emission Strength from a node graph. The GLB carries the
            // trace's SNAPSHOT as a raster, so the gate grades it here too.
            if let Some(fl) = m.get("flow").and_then(serde_json::Value::as_f64) {
                let w = m
                    .get("flow_width")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.1);
                let img = texbake::bake_flow(fl, w, texbake::PX);
                out.push(serde_json::json!({
                    "finish": fi, "material": mi, "channel": "flow", "color": true,
                    "def": {"flow": fl, "flow_width": w},
                    "kind": "flow", "w": img.w, "h": img.h,
                    "rgb": b64(&img.rgb), "png": b64(&img.png()),
                }));
            }
        }
    }

    serde_json::json!({
        "aitna_textures": 1,
        "path": rel,
        "shape": name,
        "textures": out,
        "trees": trees,
    })
}

fn materials_file_envelope(path: &Path, rel: &str) -> serde_json::Value {
    let (mut v, ms) = with_ms(|| materials_file_envelope_impl(path, rel));
    stamp_ms(&mut v, ms);
    v
}

fn materials_file_envelope_impl(path: &Path, rel: &str) -> serde_json::Value {
    use aitna_core::ast::StmtKind;
    use aitna_core::finish::{apply_finishes, slot_areas, PartIn};
    use aitna_core::realize::{rest_part_worlds, Mesh};
    use aitna_core::rigmath::{Joint, JointKind};
    use std::collections::HashMap;

    let fail = |msg: String| serde_json::json!({"aitna_materials": 1, "path": rel, "error": msg});

    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => return fail(format!("{e}")),
    };
    let prog = match aitna_core::parse(&src) {
        Ok(p) => p,
        Err(e) => return fail(format!("parse: {}", e.message())),
    };
    let shapes: Vec<(&str, &[aitna_core::ast::Stmt])> = prog
        .iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => Some((name.as_str(), body.as_slice())),
            _ => None,
        })
        .collect();
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string());
    let entry = shapes
        .iter()
        .find(|(n, _)| Some(*n) == stem.as_deref())
        .or_else(|| shapes.last());
    let Some((name, body)) = entry.copied() else {
        return fail("no top-level shape to realize (a library module)".into());
    };
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        aitna_core::compile::compile_static_in(
            name,
            body,
            &src,
            Some(rel),
            &std::collections::BTreeMap::new(),
            &prog,
            Some(base_dir),
        )
    }));
    let ir = match compiled {
        Ok(Ok(ir)) => ir,
        Ok(Err(msg)) => return fail(msg),
        Err(panic) => return fail(format!("panic: {}", panic_message(&panic))),
    };

    // Realize every part in its OWN frame first: the reference resolves every
    // finish selector on the LOCAL mesh, because `apply_finishes` runs before
    // the rig poses anything. The rest pose only lands afterwards, for the area.
    let mut names: Vec<String> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    let mut geos: Vec<serde_json::Value> = Vec::new();
    let mut meshes: Vec<Mesh> = Vec::new();
    let mut errors: Vec<serde_json::Value> = Vec::new();
    for p in &ir.parts {
        let pname = p.id.replace("::", "__");
        let realized = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            aitna_core::realize::realize_value(&p.geo)
        }));
        match realized {
            Ok(Ok(Some(m))) => {
                names.push(pname);
                ids.push(p.id.clone());
                geos.push(p.geo.clone());
                meshes.push(m);
            }
            // no mesh of its own (a bare Path/Edges value) — the reference drops
            // the part too, so no golden carries the name.
            Ok(Ok(None)) => {}
            Ok(Err(msg)) => errors.push(serde_json::json!({"name": pname, "error": msg})),
            Err(panic) => errors.push(serde_json::json!({
                "name": pname, "error": format!("panic: {}", panic_message(&panic)),
            })),
        }
    }

    let parts_in: Vec<PartIn<'_>> = (0..names.len())
        .map(|i| PartIn {
            name: &names[i],
            geo: &geos[i],
            mesh: &meshes[i],
        })
        .collect();
    let resolved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        apply_finishes(&parts_in, &ir.finishes, Some(base_dir))
    }));
    let resolved = match resolved {
        Ok(r) => r,
        Err(panic) => return fail(format!("panic: {}", panic_message(&panic))),
    };
    drop(parts_in);

    // The rest pose is the second matrix: `render.build` parents each owned part
    // under its joint's empty, and the golden reads `matrix_world` after it
    // lands. Area is a world-space number, so it applies here.
    let joints: Vec<Joint> = ir
        .joints
        .iter()
        .map(|j| Joint {
            id: j.id.clone(),
            kind: JointKind::from(j.kind.as_str()),
            pivot: vec3_or_zero(&j.pivot),
            axis: vec3_or_zero(&j.axis),
            path_pieces: j.path_pieces.clone(),
            rail_turn: j.rail_turn,
            parent: j.parent.clone(),
            rest: j.rest,
        })
        .collect();
    let owner: HashMap<String, String> = ir
        .parts
        .iter()
        .filter_map(|p| p.owner.clone().map(|o| (p.id.clone(), o)))
        .collect();
    let worlds = rest_part_worlds(&joints, &owner);

    let mut out: Vec<serde_json::Value> = Vec::with_capacity(names.len());
    for (i, pm) in resolved.iter().enumerate() {
        if let Some(why) = &pm.error {
            out.push(serde_json::json!({"name": names[i], "error": why}));
            continue;
        }
        let mut mesh = meshes[i].clone();
        if let Some(w) = worlds.get(&ids[i]) {
            mesh.transform(w);
        }
        let areas = slot_areas(&mesh, pm);
        let slots: Vec<serde_json::Value> = pm
            .slots
            .iter()
            .enumerate()
            .map(|(k, s)| {
                serde_json::json!({
                    "name": s.name,
                    "area": areas.get(k).copied().unwrap_or(0.0),
                    "pbr": s.pbr,
                })
            })
            .collect();
        out.push(serde_json::json!({"name": names[i], "slots": slots}));
    }
    out.extend(errors);

    serde_json::json!({
        "aitna_materials": 1,
        "path": rel,
        "shape": name,
        "parts": out,
    })
}

/// `aitna dump --json <file|dir>` — ONE realize pass per part, feeding both the
/// mesh contract (`realize --json`'s `parts`) and the material contract
/// (`materials --json`'s `parts`) from the SAME `realize_value` call.
///
/// `mesh_equiv.py` and `material_equiv.py` each drive their own
/// `aitna realize` / `aitna materials` subprocess over the whole corpus today,
/// so the SDF-heavy, boolean-heavy tessellation in `realize_value` runs TWICE
/// per part across a four-gate sweep. This command is the shared-dump input
/// `grammar_freeze/shared_dump.py` builds once and splits for both gates to
/// consume (`AITNA_MESH_EQUIV_RUST_JSON` / `AITNA_MATERIAL_EQUIV_RUST_JSON`),
/// so the sweep pays for that tessellation once. `textures` and `anim` do NOT
/// call `realize_value` (see their own doc comments), so they gain nothing
/// from this command and stay on their own subcommands.
///
/// Field names deliberately do NOT collide with either downstream contract:
/// `mesh_parts` mirrors `realize`'s `parts` (name/positions/triangles),
/// `material_parts` mirrors `materials`'s `parts` (name/slots). A translator
/// renames each back to `parts` when it splits the dump.
fn cmd_dump(args: &Args) -> ExitCode {
    let paths = &args.files;
    let mut had_error = false;
    for path in paths {
        let p = Path::new(path);
        if p.is_dir() {
            let mut files = Vec::new();
            if let Err(e) = collect_aitna(p, &mut files) {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
            files.sort();
            for file in files {
                let rel = file.strip_prefix(p).unwrap_or(&file);
                println!("{}", dump_file_envelope(&file, &rel.to_string_lossy()));
            }
        } else {
            println!("{}", dump_file_envelope(p, path));
        }
    }
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// The `aitna dump --json` envelope for one source file. Structurally
/// `realize_file_envelope` fused with `materials_file_envelope`: the same
/// parse → compile → per-part `realize_value` → rest-pose transform sequence,
/// walked ONCE, feeding both output arrays instead of running that sequence
/// twice (once per subcommand) as an independent `realize` + `materials` pair
/// does. Any divergence between this and the two commands it replaces is a
/// bug in ONE of them — `grammar_freeze/shared_dump.py --prove` diffs a
/// dump-driven sweep against two independent ones on the whole corpus to
/// catch that.
fn dump_file_envelope(path: &Path, rel: &str) -> serde_json::Value {
    let (mut v, ms) = with_ms(|| dump_file_envelope_impl(path, rel));
    stamp_ms(&mut v, ms);
    v
}

fn dump_file_envelope_impl(path: &Path, rel: &str) -> serde_json::Value {
    use aitna_core::ast::StmtKind;
    use aitna_core::finish::{apply_finishes, slot_areas, PartIn};
    use aitna_core::realize::{rest_part_worlds, Mesh};
    use aitna_core::rigmath::{Joint, JointKind};
    use std::collections::HashMap;

    let fail = |msg: String| serde_json::json!({"aitna_dump": 1, "path": rel, "error": msg});

    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => return fail(format!("{e}")),
    };
    let prog = match aitna_core::parse(&src) {
        Ok(p) => p,
        Err(e) => return fail(format!("parse: {}", e.message())),
    };
    let shapes: Vec<(&str, &[aitna_core::ast::Stmt])> = prog
        .iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => Some((name.as_str(), body.as_slice())),
            _ => None,
        })
        .collect();
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string());
    let entry = shapes
        .iter()
        .find(|(n, _)| Some(*n) == stem.as_deref())
        .or_else(|| shapes.last());
    let Some((name, body)) = entry.copied() else {
        return fail("no top-level shape to realize (a library module)".into());
    };
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        aitna_core::compile::compile_static_in(
            name,
            body,
            &src,
            Some(rel),
            &std::collections::BTreeMap::new(),
            &prog,
            Some(base_dir),
        )
    }));
    let ir = match compiled {
        Ok(Ok(ir)) => ir,
        Ok(Err(msg)) => return fail(msg),
        Err(panic) => return fail(format!("panic: {}", panic_message(&panic))),
    };

    // ONE realize_value per part, in its own local frame — same order and the
    // same drop rule (`Ok(None)` = a bare Path/Edges value, no mesh of its
    // own) as `realize_parts` and `materials_file_envelope`.
    let mut names: Vec<String> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    let mut geos: Vec<serde_json::Value> = Vec::new();
    let mut meshes: Vec<Mesh> = Vec::new();
    let mut errors: Vec<serde_json::Value> = Vec::new();
    for p in &ir.parts {
        let pname = p.id.replace("::", "__");
        let realized = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            aitna_core::realize::realize_value(&p.geo)
        }));
        match realized {
            Ok(Ok(Some(m))) => {
                names.push(pname);
                ids.push(p.id.clone());
                geos.push(p.geo.clone());
                meshes.push(m);
            }
            Ok(Ok(None)) => {}
            Ok(Err(msg)) => errors.push(serde_json::json!({"name": pname, "error": msg})),
            Err(panic) => errors.push(serde_json::json!({
                "name": pname, "error": format!("panic: {}", panic_message(&panic)),
            })),
        }
    }

    // Finishes resolve on the LOCAL mesh (`apply_finishes` runs before the rig
    // poses anything) — same rule `materials_file_envelope` states.
    let parts_in: Vec<PartIn<'_>> = (0..names.len())
        .map(|i| PartIn {
            name: &names[i],
            geo: &geos[i],
            mesh: &meshes[i],
        })
        .collect();
    let resolved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        apply_finishes(&parts_in, &ir.finishes, Some(base_dir))
    }));
    let resolved = match resolved {
        Ok(r) => r,
        Err(panic) => return fail(format!("panic: {}", panic_message(&panic))),
    };
    drop(parts_in);

    // The rest-pose transform is the second matrix, applied once, shared by
    // both the mesh contract's world-space positions and the material
    // contract's world-space slot areas.
    let joints: Vec<Joint> = ir
        .joints
        .iter()
        .map(|j| Joint {
            id: j.id.clone(),
            kind: JointKind::from(j.kind.as_str()),
            pivot: vec3_or_zero(&j.pivot),
            axis: vec3_or_zero(&j.axis),
            path_pieces: j.path_pieces.clone(),
            rail_turn: j.rail_turn,
            parent: j.parent.clone(),
            rest: j.rest,
        })
        .collect();
    let owner: HashMap<String, String> = ir
        .parts
        .iter()
        .filter_map(|p| p.owner.clone().map(|o| (p.id.clone(), o)))
        .collect();
    let worlds = rest_part_worlds(&joints, &owner);

    let mut mesh_parts: Vec<serde_json::Value> = Vec::with_capacity(names.len());
    let mut material_parts: Vec<serde_json::Value> = Vec::with_capacity(names.len());
    for (i, pm) in resolved.iter().enumerate() {
        if let Some(why) = &pm.error {
            material_parts.push(serde_json::json!({"name": names[i], "error": why}));
            // The mesh side still has a real mesh even when finish resolution
            // errored — `realize --json` alone would still emit it — so the
            // mesh contract is not starved by a materials-only failure.
        }
        let mut world_mesh = meshes[i].clone();
        if let Some(w) = worlds.get(&ids[i]) {
            world_mesh.transform(w);
        }
        let positions: Vec<f64> = world_mesh
            .pos
            .iter()
            .flat_map(|v| v.iter().copied())
            .collect();
        let triangles: Vec<u32> = world_mesh
            .tris
            .iter()
            .flat_map(|t| t.iter().copied())
            .collect();
        mesh_parts.push(serde_json::json!({
            "name": names[i], "positions": positions, "triangles": triangles,
        }));
        if pm.error.is_some() {
            continue;
        }
        let areas = slot_areas(&world_mesh, pm);
        let slots: Vec<serde_json::Value> = pm
            .slots
            .iter()
            .enumerate()
            .map(|(k, s)| {
                serde_json::json!({
                    "name": s.name,
                    "area": areas.get(k).copied().unwrap_or(0.0),
                    "pbr": s.pbr,
                })
            })
            .collect();
        material_parts.push(serde_json::json!({"name": names[i], "slots": slots}));
    }
    material_parts.extend(errors.iter().cloned());
    // `errors` (realize_value failures — no mesh at all) never made it into
    // `mesh_parts` either, matching `realize_parts`'s own error entries.
    mesh_parts.extend(errors);

    serde_json::json!({
        "aitna_dump": 1,
        "path": rel,
        "shape": name,
        "mesh_parts": mesh_parts,
        "material_parts": material_parts,
    })
}

/// Run one envelope builder under the stage recorder and return its wall time
/// in milliseconds: the `"ms"` field of the `realize`, `materials`,
/// `textures`, `dump` and `anim` envelopes, which `grammar_freeze/gate_timing.py`
/// reads. The clock is `aitna_core::timings`'s, so the CLI reads time in one
/// place.
fn with_ms<R>(f: impl FnOnce() -> R) -> (R, f64) {
    let (v, t) = aitna_core::timings::collect(aitna_core::timings::native_clock, f);
    (v, t.total_ms)
}

/// Add the `"ms"` field to an envelope object.
fn stamp_ms(v: &mut serde_json::Value, ms: f64) {
    if let Some(obj) = v.as_object_mut() {
        obj.insert("ms".into(), serde_json::json!(ms));
    }
}

/// The `PATH.reached` file of `export glb --timings=PATH` (see `cmd_export`).
static REACHED: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Append one stage name to the `PATH.reached` file. A write failure is
/// ignored: the file is a hint for a run that a time limit kills.
fn note_reached(stage: aitna_core::timings::Stage) {
    use std::io::Write;
    if let Some(path) = REACHED.get() {
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(path) {
            let _ = writeln!(f, "{}", stage.name());
        }
    }
}

/// Where `--timings` writes the stage records: `--timings` alone is stderr,
/// `--timings=PATH` is a file. One JSON object per line (NDJSON), one line per
/// source file, so a directory run gives one line per program.
enum TimingsSink {
    Stderr,
    File(String, Vec<String>),
}

impl TimingsSink {
    /// The sink of `--timings` (`None`) or `--timings=PATH`.
    fn new(path: Option<&str>) -> TimingsSink {
        path.map_or(TimingsSink::Stderr, |p| TimingsSink::File(p.to_string(), Vec::new()))
    }

    /// One record: the `aitna_core::timings` record of one source file, with
    /// the command and the path added.
    fn push(&mut self, command: &str, path: &str, t: &serde_json::Value) {
        let mut rec = t.clone();
        if let Some(obj) = rec.as_object_mut() {
            obj.insert("command".into(), serde_json::json!(command));
            obj.insert("path".into(), serde_json::json!(path));
        }
        match self {
            TimingsSink::Stderr => eprintln!("{rec}"),
            TimingsSink::File(_, lines) => lines.push(rec.to_string()),
        }
    }

    /// Write the file, if this sink is one. A write failure is reported, and it
    /// does not change the exit code of the command: the record is a
    /// measurement, not an output.
    fn finish(self) {
        if let TimingsSink::File(path, lines) = self {
            let mut text = lines.join("\n");
            if !text.is_empty() {
                text.push('\n');
            }
            if let Err(e) = std::fs::write(&path, text) {
                eprintln!("aitna: --timings: writing {path}: {e}");
            }
        }
    }
}

fn panic_message(panic: &Box<dyn std::any::Any + Send>) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic".to_string())
}

/// Realize every part of one compiled asset, in the REST POSE.
///
/// Two things put a part in world space. The part's own transform is already
/// baked into its Geo tree (`Xf` wrappers), which `realize` applies. The rig's
/// REST POSE is not: `render.build` parents each owned part under its joint's
/// empty, and the golden bake reads `matrix_world` after that pose lands. So
/// `rigmath::part_worlds` — the pure port of that same parenting law — supplies
/// the second matrix, and an UNOWNED part poses at the identity.
///
/// The emitted part name is the EXPORT name (`::` → `__`), which is what the
/// reference's `_project_assembly_graph` hands the object namer, and therefore
/// the key the goldens carry.
fn realize_parts(ir: &aitna_core::ir::AssetIR) -> Vec<serde_json::Value> {
    use aitna_core::realize::rest_part_worlds;
    use aitna_core::rigmath::{Joint, JointKind};
    use std::collections::HashMap;

    let joints: Vec<Joint> = ir
        .joints
        .iter()
        .map(|j| Joint {
            id: j.id.clone(),
            kind: JointKind::from(j.kind.as_str()),
            pivot: vec3_or_zero(&j.pivot),
            axis: vec3_or_zero(&j.axis),
            path_pieces: j.path_pieces.clone(),
            rail_turn: j.rail_turn,
            parent: j.parent.clone(),
            rest: j.rest,
        })
        .collect();
    let owner: HashMap<String, String> = ir
        .parts
        .iter()
        .filter_map(|p| p.owner.clone().map(|o| (p.id.clone(), o)))
        .collect();
    let worlds = rest_part_worlds(&joints, &owner);

    let mut out = Vec::with_capacity(ir.parts.len());
    for p in &ir.parts {
        let name = p.id.replace("::", "__");
        let realized = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            aitna_core::realize::realize_value(&p.geo)
        }));
        let mesh = match realized {
            Ok(Ok(Some(m))) => m,
            // no mesh of its own (a bare Path/Edges value) — the reference drops
            // the part too, so the golden has no such name.
            Ok(Ok(None)) => continue,
            Ok(Err(msg)) => {
                out.push(serde_json::json!({"name": name, "error": msg}));
                continue;
            }
            Err(panic) => {
                out.push(serde_json::json!({
                    "name": name,
                    "error": format!("panic: {}", panic_message(&panic)),
                }));
                continue;
            }
        };
        let mut mesh = mesh;
        if let Some(w) = worlds.get(&p.id) {
            mesh.transform(w);
        }
        let positions: Vec<f64> = mesh.pos.iter().flat_map(|v| v.iter().copied()).collect();
        let triangles: Vec<u32> = mesh.tris.iter().flat_map(|t| t.iter().copied()).collect();
        out.push(serde_json::json!({
            "name": name,
            "positions": positions,
            "triangles": triangles,
        }));
    }
    out
}

fn vec3_or_zero(v: &[f64]) -> [f64; 3] {
    [
        v.first().copied().unwrap_or(0.0),
        v.get(1).copied().unwrap_or(0.0),
        v.get(2).copied().unwrap_or(0.0),
    ]
}

fn emit_parse_error(rel: &str, msg: &str, as_json: bool) {
    if as_json {
        let env = serde_json::json!({ "path": rel, "parse_error": msg });
        println!("{env}");
    } else {
        println!("{rel}: PARSE REJECT — {msg}");
    }
}

fn emit_shape_error(rel: &str, name: &str, msg: &str, as_json: bool) {
    if as_json {
        let env = serde_json::json!({ "path": rel, "shape": name, "error": msg });
        println!("{env}");
    } else {
        println!("{rel}::{name} → SKIP: {msg}");
    }
}

/// `aitna check [--json] <file>...` — parse each file and run the full semantic
/// checker, reporting diagnostics.
///
/// Faithful to the Python `check_file` / `check_text`: it runs BOTH checker
/// layers the reference runs in one pass — the AST-shape rules
/// (`checker::check`: E-BIND / E-RANGE-CHAIN / E-UNIT-DIV / E-FINISH-NOWITH / E-RELIEF-NODEPTH)
/// and the semantic layer (`sem::check_in`), concatenated into one diagnostic
/// list. `sem::check_in` is given `base_dir` = the file's parent directory, so
/// `import`s resolve exactly as the reference resolves them relative to the
/// source file's directory.
///
/// `--json` prints one envelope per file so a caller can tell a *parse reject*
/// (`{"parsed": false, "parse_error": …, "diags": [{code, msg, span}]}`) apart
/// from a *parsed-with-diagnostics* result (`{"parsed": true, "diags": […]}`).
/// The `parsed` flag is the Python↔Rust differential fuzzer's key; a reject's
/// `diags` carry the located `E-PARSE` (code + msg + line/col span) so editors /
/// IDE highlights get the same shape a parsed-with-diagnostics result gives.
/// `aitna module-info --json <file|dir>...` — resolve each file as an import
/// ENTRY (base_dir = its parent, so `import "lib/x"` resolves exactly as the
/// reference's `modules.load`) and emit its importer-facing SURFACE: the typed
/// export map + the drivable authoring signatures. This is the emission the
/// cross-language `grammar_freeze/import_equiv.py` gate consumes, so — like the
/// `check --json` envelope — the shape below is LOAD-BEARING (pinned by
/// `tests/module_info_cmd.rs`).
///
/// One envelope per file:
///   `{"parsed": true, "exports": {member: "<Type>"}, "sigs": {shape: [key,…]},
///     "diags": [{code, msg, span}]}`
/// or a parse reject `{"parsed": false, "parse_error": …, "diags": [E-PARSE]}`.
/// `exports`/`sigs` keys are SORTED and each `sigs` list is SORTED (the surface is
/// a `BTreeMap`/`BTreeSet`), so the output is deterministic across runs.
///
/// A DIRECTORY argument is walked recursively for `*.aitna` and emitted as
/// **NDJSON** — one envelope per line, each carrying a `"path"` key with the
/// file's path RELATIVE to the walked directory — so the whole-corpus gate is a
/// single subprocess. `base_dir` is still each file's own parent, so imports
/// resolve identically to the single-file form.
fn cmd_module_info(args: &Args) -> ExitCode {
    // `--json` is required (there is no human-readable form) but accepted as a
    // flag for symmetry with the other subcommands.
    let paths = &args.files;
    let mut had_error = false;
    for path in paths {
        let p = Path::new(path);
        if p.is_dir() {
            // Batch: walk the tree, emit NDJSON keyed by relative path (sorted
            // for a stable, diffable stream).
            let mut files = Vec::new();
            if let Err(e) = collect_aitna(p, &mut files) {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
            files.sort();
            for file in files {
                let rel = file.strip_prefix(p).unwrap_or(&file);
                let env = module_info_envelope(&file, Some(&rel.to_string_lossy()));
                println!("{env}");
            }
        } else {
            let env = module_info_envelope(p, None);
            println!("{env}");
        }
    }
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Recursively collect `*.aitna` files under `dir` into `out`.
/// `aitna anim --json <file|dir>` — the resolved `animate` channels of each
/// file's entry-point shape, with their sampled curves: the record
/// `grammar_freeze/anim_equiv.py` grades against the Python reference.
///
/// Framing is `realize --json`'s, key for key: one JSON object per file, NDJSON
/// over a directory, an `error` field for an asset this port cannot answer for,
/// and exit 0 even when every asset errored. An asset that declares no
/// `animate` channel at all prints nothing — it is not part of the differential.
fn cmd_anim(args: &Args) -> ExitCode {
    let paths = &args.files;
    let mut had_error = false;
    for path in paths {
        let p = Path::new(path);
        if p.is_dir() {
            let mut files = Vec::new();
            if let Err(e) = collect_aitna(p, &mut files) {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
            files.sort();
            for file in files {
                let rel = file.strip_prefix(p).unwrap_or(&file);
                if let Some(v) = anim_file_envelope(&file, &rel.to_string_lossy()) {
                    println!("{v}");
                }
            }
        } else if let Some(v) = anim_file_envelope(p, path) {
            println!("{v}");
        }
    }
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// The `aitna anim --json` envelope for one source file, or `None` when the
/// file declares no `animate` channel (a static asset is not graded).
fn anim_file_envelope(path: &Path, rel: &str) -> Option<serde_json::Value> {
    let (v, ms) = with_ms(|| anim_file_envelope_impl(path, rel));
    let mut v = v?;
    stamp_ms(&mut v, ms);
    Some(v)
}

fn anim_file_envelope_impl(path: &Path, rel: &str) -> Option<serde_json::Value> {
    use aitna_core::ast::StmtKind;

    let fail = |msg: String| Some(serde_json::json!({"path": rel, "error": msg}));

    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => return fail(format!("{e}")),
    };
    let prog = match aitna_core::parse(&src) {
        Ok(p) => p,
        Err(e) => return fail(format!("parse: {}", e.message())),
    };
    let shapes: Vec<(&str, &[aitna_core::ast::Stmt])> = prog
        .iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => Some((name.as_str(), body.as_slice())),
            _ => None,
        })
        .collect();
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string());
    let entry = shapes
        .iter()
        .find(|(n, _)| Some(*n) == stem.as_deref())
        .or_else(|| shapes.last());
    // No top-level shape at all is a library module: silent, like an asset with
    // no `animate` — neither is part of this differential.
    let (name, _) = entry.copied()?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let build =
        aitna_core::picks::open(&src, rel, Some(name), "", Some(base_dir), &Default::default());
    let build = match build {
        Ok(b) => b,
        Err(e) => return fail(e.to_string()),
    };
    let (prog, resolver) = (build.program, build.resolver);
    let (name, body) = aitna_core::ide::pick_shape(&prog, rel, Some(name)).ok()?;
    let baked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        aitna_core::anim::bake(
            name,
            body,
            &src,
            Some(rel),
            &prog,
            Some(base_dir),
            &resolver,
        )
    }));
    let bake = match baked {
        Ok(Ok(b)) => b,
        Ok(Err(msg)) => return fail(msg),
        Err(panic) => return fail(format!("panic: {}", panic_message(&panic))),
    };
    // An asset that resolves NO channel at all — neither declared nor
    // instance-stamped — is static. The gate's corpus filter drops it, so a row
    // for it would only be noise.
    let ch = &bake.channels;
    if ch.joint_keyed.is_empty()
        && ch.coupled.is_empty()
        && ch.material.is_empty()
        && ch.geom.is_empty()
    {
        return None;
    }
    let mut v = serde_json::to_value(&bake).ok()?;
    let obj = v.as_object_mut()?;
    obj.insert("aitna_anim".into(), serde_json::json!(1));
    obj.insert("path".into(), serde_json::json!(rel));
    Some(v)
}

fn collect_aitna(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_aitna(&path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("aitna") {
            out.push(path);
        }
    }
    Ok(())
}

/// Build the one-file module-info JSON envelope. `rel` (when set) adds the
/// `"path"` key for the batch NDJSON stream.
fn module_info_envelope(path: &Path, rel: Option<&str>) -> serde_json::Value {
    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            let mut env = serde_json::json!({
                "parsed": false,
                "parse_error": format!("{e}"),
                "diags": [],
            });
            if let Some(r) = rel {
                env["path"] = serde_json::json!(r);
            }
            return env;
        }
    };
    let li = LineIndex::new(&src);
    let mut env = match aitna_core::parse(&src) {
        Ok(prog) => {
            let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
            let surface = aitna_core::sem::module_surface(&prog, base_dir);
            let exports: serde_json::Map<String, serde_json::Value> = surface
                .exports
                .iter()
                .map(|(k, ty)| (k.clone(), serde_json::json!(ty.to_string())))
                .collect();
            let sigs: serde_json::Map<String, serde_json::Value> = surface
                .sigs
                .iter()
                .map(|(k, keys)| {
                    let arr: Vec<&str> = keys.iter().map(String::as_str).collect();
                    (k.clone(), serde_json::json!(arr))
                })
                .collect();
            let diags: Vec<serde_json::Value> = surface
                .diags
                .iter()
                .map(|d| {
                    serde_json::json!({
                        "code": d.code,
                        "msg": d.msg,
                        "span": li.span_json(d.span),
                    })
                })
                .collect();
            serde_json::json!({
                "parsed": true,
                "exports": exports,
                "sigs": sigs,
                "diags": diags,
            })
        }
        Err(e) => serde_json::json!({
            "parsed": false,
            "parse_error": format!("{e}"),
            "diags": [{
                "code": e.code(),
                "msg": e.message(),
                "span": li.span_json(e.span()),
            }],
        }),
    };
    if let Some(r) = rel {
        env["path"] = serde_json::json!(r);
    }
    env
}

fn cmd_check(args: &Args) -> ExitCode {
    let as_json = args.has("--json");
    // Opt-in STYLE tier (default OFF — the check contract is unchanged). `--styles`
    // alone enables ALL rules; `--styles=house,bevel` enables a comma-list of rule
    // slugs / profiles (`checker.py` `styles`). `None` = the styles-off default.
    let styles: Option<Vec<String>> = args.all("--styles").next_back().map(|spec| {
        spec.unwrap_or("all").split(',').map(|s| s.trim().to_string()).collect()
    });
    let files = &args.files;
    let mut had_error = false;
    for path in files {
        let src = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
        };
        match aitna_core::parse(&src) {
            Ok(prog) => {
                // base_dir = the file's parent directory (faithful to Python
                // `check_file`). Bare file with no imports → identical to
                // `sem::check`.
                let base_dir = Path::new(path).parent().unwrap_or_else(|| Path::new("."));
                // The reference emits both layers in a single list. checker::check
                // owns the four AST-shape codes; sem::check_in never emits those,
                // so a plain concatenation matches without double-counting.
                let shape = aitna_core::checker::check(&prog);
                let slugs: Vec<&str> = styles
                    .iter()
                    .flat_map(|rules| rules.iter().map(String::as_str))
                    .collect();
                let sem = aitna_core::sem::check_in_with_styles_src(
                    &prog,
                    base_dir,
                    aitna_core::modules::Resolver::default(),
                    &slugs,
                    Some(&src),
                );
                if as_json {
                    // Byte offset → (line, col) index over this file's source,
                    // built once and shared by every diagnostic's span.
                    let li = LineIndex::new(&src);
                    let mut objs: Vec<serde_json::Value> = Vec::new();
                    for d in &shape {
                        // The four AST-shape codes carry the offending node's
                        // span (stage 4b), anchored on the same node the Python
                        // reference passes to `Checker.err` — rendered through
                        // the same shared `LineIndex` as the sem diagnostics.
                        objs.push(serde_json::json!({
                            "code": d.code.label(),
                            "msg": d.msg,
                            "span": li.span_json(d.span),
                        }));
                    }
                    for d in &sem {
                        objs.push(serde_json::json!({
                            "code": d.code,
                            "msg": d.msg,
                            "span": li.span_json(d.span),
                        }));
                    }
                    let env = serde_json::json!({"parsed": true, "diags": objs});
                    println!("{env}");
                } else {
                    // One line for each finding, in source order, in the form
                    // `path:line:col`, which editors and agents can open.
                    let li = LineIndex::new(&src);
                    let mut found: Vec<(u32, u32, &str, &str)> = shape
                        .iter()
                        .map(|d| (d.span, d.code.label(), d.msg.as_str()))
                        .chain(sem.iter().map(|d| (d.span, d.code, d.msg.as_str())))
                        .map(|(span, code, msg)| {
                            let (line, col) = li.line_col(span.start);
                            (line, col, code, msg)
                        })
                        .collect();
                    found.sort_by_key(|f| (f.0, f.1));
                    let errors = found.iter().filter(|f| f.2.starts_with("E-")).count();
                    // The verdict of the reference (`aitna.cli`): an error blocks,
                    // a warning or an improvement does not.
                    had_error |= errors > 0;
                    match (errors, found.len()) {
                        (0, 0) => println!("{path}: OK — no diagnostics"),
                        (0, n) => println!("{path}: OK — {n} note(s)"),
                        (e, _) => println!("{path}: INVALID — {e} error(s)"),
                    }
                    for (line, col, code, msg) in found {
                        println!("  {path}:{line}:{col} {code} {msg}");
                    }
                }
            }
            Err(e) => {
                if as_json {
                    // A reject now carries a full diagnostic (code + msg + located
                    // span) in `diags`, mirroring the Python reference's
                    // `CheckResult(parsed=False, diagnostics=[Diagnostic(E-PARSE,…)])`.
                    // `parse_error` is retained (differential fuzzers key on it).
                    let li = LineIndex::new(&src);
                    let env = serde_json::json!({
                        "parsed": false,
                        "parse_error": format!("{e}"),
                        "diags": [{
                            "code": e.code(),
                            "msg": e.message(),
                            "span": li.span_json(e.span()),
                        }],
                    });
                    println!("{env}");
                } else {
                    let li = LineIndex::new(&src);
                    let (line, col) = li.line_col(e.span().start);
                    println!("{path}: REJECT ({line}:{col}) — {e}");
                }
                // With `--json` the envelope holds the verdict, and the exit code
                // is 0 for a parse reject and for a checker error alike: the
                // harnesses read the envelope. The text form returns 1.
                if !as_json {
                    had_error = true;
                }
            }
        }
    }
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn cmd_parse(args: &Args) -> ExitCode {
    let as_json = args.has("--json");
    let files = &args.files;
    let mut had_error = false;
    for path in files {
        let src = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
        };
        match aitna_core::parse(&src) {
            Ok(prog) => {
                if as_json {
                    match serde_json::to_string_pretty(&prog) {
                        Ok(j) => println!("{j}"),
                        Err(e) => {
                            eprintln!("aitna: {path}: serialize: {e}");
                            had_error = true;
                        }
                    }
                } else {
                    println!("{path}: OK — {} toplevel(s)", prog.len());
                }
            }
            Err(e) => {
                if as_json {
                    let li = LineIndex::new(&src);
                    let env = serde_json::json!({
                        "parsed": false,
                        "error": {
                            "code": e.code(),
                            "msg": e.message(),
                            "span": li.span_json(e.span()),
                        },
                    });
                    println!("{env}");
                } else {
                    let li = LineIndex::new(&src);
                    let (line, col) = li.line_col(e.span().start);
                    eprintln!("{path}: REJECT ({line}:{col}) — {e}");
                }
                had_error = true;
            }
        }
    }
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Export a native GLB through the SAME Rust realizer used by the browser.
///
/// The host-target aitna-wasm rlib contains the exporter. The CLI does not
/// launch Blender, Node, a web browser, or a wasm runtime.
/// The diagnostics that make a program invalid (`sem::severity` is "error"), each once, in
/// the order of the source. Empty for a text that does not parse.
fn check_errors(src: &str, path: &str) -> Vec<serde_json::Value> {
    let Ok(prog) = aitna_core::parse(src) else { return Vec::new() };
    let base_dir = Path::new(path).parent().unwrap_or_else(|| Path::new("."));
    let li = LineIndex::new(src);
    let shape = aitna_core::checker::check(&prog);
    let sem = aitna_core::sem::check_in_with_styles_src(
        &prog,
        base_dir,
        aitna_core::modules::Resolver::default(),
        &[],
        Some(src),
    );
    let mut rows: Vec<(u32, &str, String)> =
        shape.iter().map(|d| (d.span.start, d.code.label(), d.msg.clone())).collect();
    rows.extend(sem.iter().map(|d| (d.span.start, d.code, d.msg.clone())));
    rows.retain(|(_, code, _)| aitna_core::sem::severity(code) == "error");
    rows.sort();
    rows.dedup();
    rows.into_iter()
        .map(|(at, code, msg)| {
            let (line, col) = li.line_col(at);
            serde_json::json!({ "code": code, "msg": msg, "line": line, "col": col })
        })
        .collect()
}

fn cmd_export(args: &[String]) -> ExitCode {
    if matches!(args.first().map(String::as_str), Some("-h" | "--help")) {
        return print_help("export glb");
    }
    if args.first().map(String::as_str) != Some("glb") {
        eprintln!("aitna export: write the format too: `aitna export glb model.aitna`. See `aitna export glb --help`");
        return ExitCode::from(2);
    }
    let args = match Args::read("export glb", &args[1..]) {
        Ok(args) => args,
        Err(code) => return code,
    };
    if args.help {
        return print_help("export glb");
    }
    let Some(source) = args.files.first().filter(|_| args.has("--loadout")) else {
        return export_glb(&args);
    };
    let builds = match loadout_builds(&args, Path::new(source)) {
        Ok(builds) => builds,
        Err(why) => {
            eprintln!("aitna export glb: {why}");
            return ExitCode::from(2);
        }
    };
    let given = args.value("--output").or(args.files.get(1).map(String::as_str));
    let stem = Path::new(given.unwrap_or(source)).with_extension("");
    let mut last = ExitCode::SUCCESS;
    for (name, values) in &builds {
        let output = match given {
            Some(output) if args.value("--loadout") != Some("all") => output.to_string(),
            _ => format!("{}.{name}.glb", stem.display()),
        };
        let code = export_glb(&args.with(vec![("--params", values.clone()), ("--output", output)]));
        if code != ExitCode::SUCCESS {
            last = code;
        }
    }
    last
}

/// Write one GLB: the command with its options read, and no `--loadout`.
fn export_glb(args: &Args) -> ExitCode {
    let refuse = |why: String| {
        eprintln!("aitna export glb: {why}");
        ExitCode::from(2)
    };
    if let Some(extra) = args.files.get(2) {
        return refuse(format!("unexpected argument {extra}"));
    }
    let source = args.files.first();
    let output = args.value("--output").or(args.files.get(1).map(String::as_str));
    let target = args.value("--target").map(str::to_string);
    let profile = target.clone();
    let params = args.value("--params").unwrap_or("");
    let json = args.has("--json");
    let force = args.has("--force");
    let allow_partial = args.has("--allow-partial");
    if args.has("--quality") {
        return refuse("no option --quality. Give --geometry-detail for the mesh, or --texture-detail for the textures".into());
    }
    let mut details = aitna_wasm::Details::default();
    for (option, level) in [("--geometry-detail", &mut details.geometry), ("--texture-detail", &mut details.texture)] {
        let word = args.value(option).unwrap_or("standard");
        let Some(l) = aitna_core::detail::Level::of(word) else {
            return refuse(format!("{option} must be low, standard, or high, not {word:?}"));
        };
        *level = l;
    }
    if args.has("--texel-size") && args.has("--texture-detail") {
        return refuse("--texel-size gives the size of each texture, so --texture-detail has nothing to choose. Give one of the two".into());
    }
    let merge = args.value("--merge").unwrap_or("parts");
    let Some(merge) = aitna_wasm::MergeLevel::of(merge) else {
        return refuse(format!("--merge must be parts, all, or none, not {merge:?}"));
    };
    let decals = match args.value("--decals") {
        None | Some("baked") => aitna_wasm::Decals::Baked,
        Some("layers") => aitna_wasm::Decals::Layers,
        Some(value) => return refuse(format!("--decals must be baked or layers, not {value:?}")),
    };
    let timings = args.all("--timings").next_back().map(TimingsSink::new);
    if args.has("--keys-per-second") && args.has("--keys") {
        return refuse("give one of --keys-per-second and --keys".into());
    }
    let mut keys: Option<serde_json::Value> = None;
    for (option, name) in [("--keys-per-second", "per_second"), ("--keys", "count")] {
        let Some(value) = args.value(option) else { continue };
        let Ok(n) = value.parse::<serde_json::Number>() else {
            return refuse(format!("{option} needs a number, not {value:?}"));
        };
        keys = Some(serde_json::json!({ name: n }));
    }
    let mut texel: Option<f64> = None;
    if let Some(value) = args.value("--texel-size") {
        texel = value
            .strip_suffix("mm")
            .map(|v| (v, 1e-3))
            .or_else(|| value.strip_suffix('m').map(|v| (v, 1.0)))
            .and_then(|(v, unit)| v.trim().parse::<f64>().ok().map(|v| v * unit))
            .filter(|v| (1e-6..=1.0).contains(v));
        if texel.is_none() {
            return refuse(format!("--texel-size needs a length with its unit, for example 0.2mm, not {value:?}"));
        }
    }
    let mut sizes = aitna_core::texture_sizes::TextureSizes::default();
    let side = |option: &str, text: &str| {
        let known = |n: &u32| aitna_core::texture_sizes::SIDES.contains(n);
        let of = |n: Option<u32>| n.ok_or_else(|| format!("{option} must be {}, not {text:?}", aitna_core::texture_sizes::listed()));
        of(text.parse::<u32>().ok().filter(known))
    };
    for value in args.all("--texture-size").flatten() {
        let (name, text) = match value.split_once('=') {
            Some((name, text)) => (Some(name), text),
            None => (None, value),
        };
        // `auto` is the default, for a script that always gives the option
        let n = match (name, text) {
            (None, "auto") => None,
            _ => match side("--texture-size", text) {
                Ok(n) => Some(n),
                Err(e) => return refuse(e),
            },
        };
        match (name, n) {
            (Some(""), _) => return refuse("--texture-size MATERIAL=SIZE needs the name of a material".into()),
            (Some(name), Some(n)) => {
                sizes.own.insert(name.to_string(), n);
            }
            (_, n) => sizes.all = n.map_or(Default::default(), aitna_core::texbake::TexRes::Exact),
        }
    }
    if let Some(text) = args.value("--max-texture-size") {
        match side("--max-texture-size", text) {
            Ok(n) => sizes.max = Some(n),
            Err(e) => return refuse(e),
        }
    }
    let mut clips = Vec::<serde_json::Value>::new();
    for value in args.all("--clip").flatten() {
        let Some((name, channels)) = value.split_once('=') else {
            return refuse("--clip must be NAME=channel1,channel2".into());
        };
        if name.is_empty() || channels.is_empty() {
            return refuse("--clip needs a name and at least one channel".into());
        }
        clips.push(serde_json::json!({
            "name": name,
            "channels": channels.split(',').filter(|c| !c.is_empty()).collect::<Vec<_>>()
        }));
    }
    if let Some(text) = args.value("--texture-memory") {
        match aitna_core::texture_sizes::memory(text) {
            Ok(n) => sizes.memory = Some(n),
            Err(e) => return refuse(format!("--texture-memory: {e}")),
        }
    }
    if let Some(d) = texel {
        if sizes.all != Default::default() {
            return refuse("--texture-size N and --texel-size both give the size of each picture. Give one of them, or --texture-size MATERIAL=N for one material".into());
        }
        sizes.all = aitna_core::texbake::TexRes::Texel(d);
    }
    if let Some(e) = sizes.refused(args.has("--texture-detail")) {
        return refuse(e);
    }
    let Some(source) = source else {
        eprintln!("aitna export glb: name a file, for example `aitna export glb model.aitna`. See `aitna export glb --help`");
        return ExitCode::from(2);
    };
    let output = output.map(str::to_string).unwrap_or_else(|| {
        Path::new(source)
            .with_extension("glb")
            .to_string_lossy()
            .into_owned()
    });
    let text = match std::fs::read_to_string(source) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("aitna export glb: {source}: {e}");
            return ExitCode::FAILURE;
        }
    };
    // A program that the checker refuses has no meaning to export: a name that it does not
    // know is an ignored argument, and the model is then wrong. A text that does not parse
    // goes on, and the build reports it.
    let errors = check_errors(&text, source);
    if let Err(e) = aitna_core::picks::values_from_json(params) {
        return refuse(format!("--params: {e}"));
    }
    if let Ok(prog) = aitna_core::parse(&text) {
        let entry = aitna_core::ide::pick_shape(&prog, source, None);
        let base_dir = Path::new(source).parent().unwrap_or_else(|| Path::new("."));
        let why = entry.ok().and_then(|(name, body)| bad_param(&text, source, name, body, params, base_dir));
        if let Some(why) = why {
            return refuse(why);
        }
    }
    if !errors.is_empty() {
        for e in &errors {
            eprintln!(
                "{source}:{}:{}: {} {}",
                e["line"], e["col"], e["code"].as_str().unwrap_or("?"), e["msg"].as_str().unwrap_or("")
            );
        }
        eprintln!(
            "aitna export glb: the checker reports {} error{}; no file is written",
            errors.len(),
            if errors.len() == 1 { "" } else { "s" }
        );
        if json {
            println!("{}", serde_json::json!({ "errors": errors }));
        }
        return ExitCode::FAILURE;
    }
    // measured on `bombe_chest`: one raster of 8192 x 8192 after the other
    if let Some(n) = sizes.largest().filter(|n| *n > 4096) {
        eprintln!(
            "aitna export glb: a texture of {n} px needs about 4 GB of memory while the export runs, and \
             about 340 MB of graphics memory for each picture. This can take some minutes"
        );
    }
    let clips_json = (!clips.is_empty()).then(|| serde_json::Value::Array(clips).to_string());
    let keys_json = keys.map(|k| k.to_string());
    // With `--timings=PATH`, `PATH.reached` lists each stage when it first
    // starts, so a build that is killed at a time limit still says how far it
    // got. The file goes when the record is written.
    let reached = match &timings {
        Some(TimingsSink::File(p, _)) => Some(format!("{p}.reached")),
        _ => None,
    };
    let built = match &reached {
        Some(r) => {
            let _ = std::fs::write(r, "");
            let _ = REACHED.set(r.clone());
            aitna_core::timings::collect_observed(
                aitna_core::timings::native_clock,
                note_reached,
                || {
                    aitna_wasm::realize_glb_decals(
                        &text,
                        source,
                        params,
                        clips_json,
                        target,
                        &sizes,
                        keys_json,
                        details,
                        decals,
                    )
                },
            )
            .0
        }
        None => aitna_wasm::realize_glb_decals(
            &text,
            source,
            params,
            clips_json,
            target,
            &sizes,
            keys_json,
            details,
            decals,
        ),
    };
    // The stage record goes out first, so a refused build is measured too. It
    // never reaches the GLB or the `--json` review.
    if let Some(mut sink) = timings {
        let t: serde_json::Value =
            serde_json::from_str(&built.timings()).unwrap_or(serde_json::Value::Null);
        sink.push("export glb", source, &t);
        sink.finish();
        if let Some(r) = &reached {
            let _ = std::fs::remove_file(r);
        }
    }
    let mut report_text = built.review();
    let report: serde_json::Value = match serde_json::from_str(&report_text) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("aitna export glb: malformed exporter review: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(error) = report.get("error") {
        eprintln!("aitna export glb: {}", error.as_str().unwrap_or("the build failed"));
        return ExitCode::FAILURE;
    }
    let Some(parts) = report.get("parts").and_then(serde_json::Value::as_array) else {
        eprintln!("aitna export glb: exporter returned no parts review");
        return ExitCode::FAILURE;
    };
    // Every part that the source declares is in the file, or the export fails and names
    // it. `--allow-partial` is the author's word that the rest is wanted anyway.
    let program = text;
    let text = |row: &serde_json::Value, k: &str| {
        row.get(k).and_then(serde_json::Value::as_str).unwrap_or("?").to_string()
    };
    let lost: Vec<String> = parts
        .iter()
        .filter(|part| part.get("error").is_some())
        .map(|part| {
            let at = match part.get("line").and_then(serde_json::Value::as_u64) {
                Some(line) => format!(" ({source}:{line})"),
                None => String::new(),
            };
            format!("part `{}`{at} is lost: {}", text(part, "name"), text(part, "error"))
        })
        .collect();
    let partial = allow_partial && lost.len() < parts.len();
    for row in &lost {
        let grade = if partial { "warning E-DROP: " } else { "" };
        eprintln!("aitna export glb: {grade}{row}");
    }
    if parts.is_empty() {
        eprintln!("aitna export glb: no parts to export");
    }
    // The images that do not load. An author must not ship the marker by accident.
    let failed: Vec<String> = report
        .get("failed_images")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .map(|f| {
            let uses: Vec<String> = f["used_by"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|u| format!("    {} of part {}", text(u, "channel"), text(u, "part")))
                .collect();
            format!("  {}\n{}", text(f, "message"), uses.join("\n"))
        })
        .collect();
    let no_image = !failed.is_empty() && !force;
    // The motion that no GLB clip shows. An author must not ship a still part by accident.
    let still: Vec<String> = report
        .get("advisories")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|a| a["code"] == "E-ANIM-TARGET")
        .map(|a| format!("  {}", text(a, "message")))
        .collect();
    let no_motion = !still.is_empty() && !force;
    let no_part = parts.is_empty() || !(lost.is_empty() || partial);
    if !failed.is_empty() && (no_part || no_image) {
        let grade = if force { "warning" } else { "error" };
        eprintln!("aitna export glb: {grade}: {} image(s) did not load:", failed.len());
        eprintln!("{}", failed.join("\n"));
    }
    // No clip is baked, and the file would stand still.
    if let Some(why) = report.get("animation_error").and_then(serde_json::Value::as_str) {
        eprintln!("aitna export glb: error: {why}\naitna export glb: no file is written");
        if json {
            println!("{report_text}");
        }
        return ExitCode::FAILURE;
    }
    if !still.is_empty() {
        let grade = if force { "WARNING" } else { "error" };
        eprintln!("aitna export glb: {grade} E-ANIM-TARGET: a GLB cannot show a motion of this program:");
        eprintln!("{}", still.join("\n"));
    }
    // Fail CLOSED: do not write a successful-looking but incomplete GLB. Each fault names
    // its own option, and one option does not permit the other fault.
    if no_part || no_image || no_motion {
        if no_part && !lost.is_empty() && lost.len() < parts.len() {
            eprintln!(
                "aitna export glb: no file is written. Repair the part, or write the rest \
                 ({} of {} parts) with --allow-partial",
                parts.len() - lost.len(),
                parts.len()
            );
        }
        if no_image {
            eprintln!("aitna export glb: no file is written. Use --force to export without these images");
        }
        if no_motion {
            eprintln!("aitna export glb: no file is written. Use --force to export without the exact motion");
        }
        if json {
            println!("{report_text}");
        }
        return ExitCode::FAILURE;
    }
    let mut glb = built.glb();
    let valid = glb.len() >= 28
        && &glb[0..4] == b"glTF"
        && u32::from_le_bytes(glb[4..8].try_into().unwrap()) == 2
        && u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize == glb.len();
    if !valid {
        eprintln!("aitna export glb: exporter returned an empty or malformed GLB");
        return ExitCode::FAILURE;
    }
    let mut saved = String::new();
    if let Some(level) = merge {
        let m = match built.merged(level) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("aitna export glb: the merge failed: {e}");
                return ExitCode::FAILURE;
            }
        };
        let ([was, draws], [had, materials]) = (m.draws, m.materials);
        let mut with_merge = report.clone();
        with_merge["merge"] = m.review(level);
        report_text = with_merge.to_string();
        if was != draws || had != materials {
            saved = format!("merged {was} draws to {draws}, and {had} materials to {materials}");
            if m.shared > 0 {
                saved += &format!("; {} large copies share their vertices and stay apart", m.shared);
            }
        }
        glb = m.glb;
    }
    // The pieces of each `break`, in a file of their own. Both files are there, or none.
    let pieces = built
        .breaks()
        .then(|| aitna_wasm::pieces_glb_native(&program, source, params, profile.as_deref(), &sizes, decals));
    let pieces = match pieces.transpose() {
        Ok(p) => p.flatten(),
        Err(e) => {
            eprintln!("aitna export glb: {e}");
            return ExitCode::FAILURE;
        }
    };
    let beside = format!("{}.pieces.glb", output.strip_suffix(".glb").unwrap_or(&output));
    for (at, bytes) in std::iter::once((&output, &glb)).chain(pieces.iter().map(|p| (&beside, p))) {
        if let Err(e) = std::fs::write(at, bytes) {
            eprintln!("aitna export glb: writing {at}: {e}");
            return ExitCode::FAILURE;
        }
    }
    // Every advisory the exporter raised goes to stderr, so a lossy export is
    // never silent. A warning does not change the exit code: the GLB is valid.
    for a in report
        .get("advisories")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
    {
        let text = |k: &str| a.get(k).and_then(serde_json::Value::as_str).unwrap_or("");
        if text("code") == "E-ANIM-TARGET" {
            continue; // the list above names it
        }
        let at: Vec<String> = a
            .get("spans")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|sp| {
                Some(format!(
                    "{source}:{}:{}",
                    sp.get("line")?.as_u64()?,
                    sp.get("col")?.as_u64()?
                ))
            })
            .collect();
        let at = if at.is_empty() {
            String::new()
        } else {
            format!(" [{}]", at.join(", "))
        };
        eprintln!("aitna export glb: warning {}: {}{at}", text("code"), text("message"));
    }
    // The author asked for a texel length. Say so when the largest raster holds a longer one.
    if let aitna_core::texbake::TexRes::Texel(asked) = sizes.all {
        for row in report["texture_bake"]["atlases"].as_array().into_iter().flatten() {
            let held = row["density_held"].as_f64().unwrap_or(1.0);
            // a material with a size of its own did not ask for the texel
            let own = sizes.own.contains_key(aitna_core::texture_sizes::written_name(&text(row, "material")));
            if held < 0.99 && !own {
                eprintln!(
                    "aitna export glb: warning: material `{}` holds texels of {:.2} mm, not {:.2} mm: \
                     the raster is at its limit of {} px. Give the large part its own material, or \
                     ask for a longer texel",
                    text(row, "material"),
                    1e3 * asked / held,
                    1e3 * asked,
                    aitna_core::texbake::TEXEL_MAX_PX,
                );
            }
        }
    }
    if !failed.is_empty() {
        let bar = "!".repeat(72);
        eprintln!("{bar}\nWARNING: this file is NOT complete. {} image(s) did not load:", failed.len());
        eprintln!("{}", failed.join("\n"));
        eprintln!("The missing-texture marker is in their place, and a normal map is left out.\n{bar}");
    }
    if json {
        println!("{report_text}");
    } else {
        let tris: u64 = parts
            .iter()
            .filter_map(|p| p.get("tris").and_then(serde_json::Value::as_u64))
            .sum();
        let animation = |k: &str| report.get("animation").and_then(|a| a.get(k)?.as_f64());
        let clip = match (animation("keys"), animation("duration")) {
            // the file holds one key more, which closes the loop
            (Some(n), Some(t)) => format!("{} keys in {t} s, ", n - 1.0),
            _ => String::new(),
        };
        println!(
            "exported {} ({} parts, {} triangles, {}{} bytes)",
            output,
            parts.len() - lost.len(),
            tris,
            clip,
            glb.len()
        );
        if let Some(q) = report.get("geometry_detail") {
            let error = q["error"].as_f64().unwrap_or(0.0) * 1e3;
            println!("the mesh is within {error:.2} mm of the curves (--geometry-detail {})", details.geometry.name());
            for row in q["standard_parts"].as_array().into_iter().flatten() {
                let text = |k: &str| row[k].as_str().unwrap_or("").to_string();
                println!("  {} has the mesh of `standard`: {}", text("part"), text("reason"));
            }
        }
        if !saved.is_empty() {
            println!("{saved} (--merge none keeps a node for each part)");
        }
        if let Some(p) = &pieces {
            println!("exported {beside} (the pieces of each `break`, {} bytes)", p.len());
        }
        if let Some(line) = budget_line(&report["texture_bake"], &built.timings()) {
            println!("{line}");
        } else if args.has("--texture-detail") {
            println!("--texture-detail changes nothing here: the model has no pattern through a solid. An image, and a pattern that repeats on a surface, keep their size");
        }
    }
    ExitCode::SUCCESS
}

/// What the automatic textures spent, and the materials that the budget holds back
/// (`aitna_core::raster_budget`). `None` when no texture had an automatic budget.
fn budget_line(bake: &serde_json::Value, timings: &str) -> Option<String> {
    let b = bake.get("budget")?;
    let mb = |k: &str| b[k].as_f64().unwrap_or(0.0) / f64::from(1 << 20);
    let ms = serde_json::from_str::<serde_json::Value>(timings)
        .ok()
        .and_then(|t| {
            let mut stages = t["stages"].as_array()?.iter();
            stages.find(|s| s["stage"] == "bake")?["ms"].as_f64()
        })
        .unwrap_or(0.0);
    // Two reasons hold a material back: its size is above the largest side, or the
    // budget has no room for it.
    let side = b["side_limit"].as_u64().unwrap_or(0);
    let by = |over: bool| -> Vec<String> {
        b["refused"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| (r["size"].as_u64() > Some(side)) == over)
            .map(|r| {
                format!(
                    "`{}` (loses {} of 255; asks for {} x {} px)",
                    r["material"].as_str().unwrap_or(""),
                    r["loss"],
                    r["size"],
                    r["rows"]
                )
            })
            .collect()
    };
    let (tall, cut) = (by(true), by(false));
    let mut held = String::new();
    if !tall.is_empty() {
        let who = match b["requested"].as_u64() {
            Some(n) if n <= side => format!("--max-texture-size {n}"),
            _ => format!("the limit of this target, {side} px,"),
        };
        held += &format!("; {who} holds back {}", tall.join(", "));
    }
    if !cut.is_empty() {
        held += &format!("; the budget holds back {}", cut.join(", "));
    }
    if !held.is_empty() {
        let first = &b["refused"][0];
        let name = aitna_core::texture_sizes::written_name(first["material"].as_str().unwrap_or(""));
        held += &format!(
            ". For more detail, give the material its size, as in --texture-size {name}={}, or give more \
             memory: --texture-memory 512MB",
            first["size"]
        );
    }
    if b["memory"].as_u64() > b["memory_limit"].as_u64() {
        let other = b["other_memory"].as_u64();
        held += if b["requested_memory"].is_u64() && other > b["memory_limit"].as_u64() {
            "; that is over the budget: the images and the repeating patterns alone need more, and the export keeps their size"
        } else if bake.get("requested_sizes").is_some() || bake["mode"] == "exact" {
            "; that is over the budget, because the export keeps the sizes that you gave"
        } else {
            "; that is over the budget: the pictures cannot be smaller"
        };
    }
    // a memory that a person gives is for the whole model
    let (what, share) = match b["requested_memory"].as_u64() {
        Some(_) if mb("other_memory") > 0.0 => (
            "textures",
            format!(" ({:.1} MB of them are images and repeating patterns)", mb("other_memory")),
        ),
        Some(_) => ("textures", String::new()),
        None => ("textures of solid patterns", String::new()),
    };
    Some(format!(
        "{what}: {:.0} of {:.0} MB of graphics memory{share}, about {:.1} of {:.0} MB in the \
         file, {:.1} s to bake{held}",
        mb("memory"),
        mb("memory_limit"),
        mb("file_estimate"),
        mb("file_limit"),
        ms / 1000.0,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Byte offset helpers for the fixtures below (all-ASCII lines are 1 byte/char).
    #[test]
    fn zero_span_is_line1_col1() {
        let li = LineIndex::new("part a = cube 1\n");
        assert_eq!(li.line_col(0), (1, 1));
        // A default Span maps its whole range to (1,1)..(1,1).
        let s = li.span_json(Span::default());
        assert_eq!(s["line"], 1);
        assert_eq!(s["col"], 1);
        assert_eq!(s["end_line"], 1);
        assert_eq!(s["end_col"], 1);
    }

    #[test]
    fn mid_line_token() {
        // "part a = cube 1" — the `cube` head starts at byte 9 (0-based) → col 10.
        let src = "part a = cube 1\n";
        let li = LineIndex::new(src);
        assert_eq!(&src[9..13], "cube");
        assert_eq!(li.line_col(9), (1, 10)); // start
        assert_eq!(li.line_col(13), (1, 14)); // exclusive end
    }

    #[test]
    fn token_after_multibyte_char_uses_char_col_not_byte_col() {
        // `√2` — U+221A is 3 UTF-8 bytes. `let r = √2` then a token on the SAME
        // line after it must count as chars, not bytes.
        // Bytes: l e t _ r _ = _ √(3 bytes) 2
        //        0 1 2 3 4 5 6 7 8..10      11
        let src = "let r = √2 + x\n";
        let li = LineIndex::new(src);
        // The `√` starts at byte 8; char col should be 9 (l,e,t,sp,r,sp,=,sp,√).
        assert_eq!(src.as_bytes()[8], 0xE2); // first byte of √ (U+221A)
        assert_eq!(li.line_col(8), (1, 9));
        // The `2` is at byte 11 but char col 10 (√ is ONE char).
        assert_eq!(&src[11..12], "2");
        assert_eq!(li.line_col(11), (1, 10));
        // The `x` is at byte 15 but char col 14 (byte-based would wrongly say 16).
        assert_eq!(&src[15..16], "x");
        assert_eq!(li.line_col(15), (1, 14));
    }

    #[test]
    fn token_on_line_greater_than_one() {
        // Line 3 starts after two newlines.
        let src = "part a = cube 1\npart b = cube 2\npart c = cube 3\n";
        let li = LineIndex::new(src);
        // Byte offset of `c` on line 3: find it.
        let off = src.find("part c").unwrap() as u32;
        assert_eq!(li.line_col(off), (3, 1));
        // The `cube` on line 3 is 9 chars in → col 10, line 3.
        let cube3 = src[off as usize..].find("cube").unwrap() as u32 + off;
        assert_eq!(li.line_col(cube3), (3, 10));
    }

    #[test]
    fn offset_at_exact_line_start_is_col1() {
        let src = "a\nbb\nccc\n";
        let li = LineIndex::new(src);
        // Byte 2 is the start of line 2 ("bb").
        assert_eq!(&src[2..4], "bb");
        assert_eq!(li.line_col(2), (2, 1));
        // Byte 5 is the start of line 3 ("ccc").
        assert_eq!(&src[5..8], "ccc");
        assert_eq!(li.line_col(5), (3, 1));
    }

    #[test]
    fn offset_past_eof_clamps() {
        let src = "abc";
        let li = LineIndex::new(src);
        assert_eq!(li.line_col(999), (1, 4)); // clamped to len, col = 3 chars + 1
    }
}
