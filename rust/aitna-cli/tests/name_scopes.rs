//! An easing curve reads the names of the file that holds it, and not those of the shape
//! that uses it (AF-320). No equivalence gate reads such a program.

use std::process::Command;

/// The GLB of a part whose clip has the curve `ease`. The shape, the file and the module
/// each bind `k`, with three values.
fn export(dir: &std::path::Path, ease: &str) -> Vec<u8> {
    let module = "let k = 0.9\nlet slow: Ease = bezier(k, 0, 1, k)\n";
    std::fs::write(dir.join("curves.aitna"), module).unwrap();
    let src = format!(
        "import \"curves\" as curves\nlet k = 0.7\nlet mine: Ease = bezier(k, 0, 1, k)\n\
         s = shape {{\n  let k = 0.1\n  param q: ratio in 0..1 = 0\n  part p = cube(k) |> move((q, 0, 0))\n  \
         animate q over 0..1 pingpong period: 2 ease: {ease}\n}}\n"
    );
    let (file, out) = (dir.join("s.aitna"), dir.join("s.glb"));
    std::fs::write(&file, src).unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb", "--merge", "none"])
        .arg(&file)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    std::fs::read(&out).unwrap()
}

#[test]
fn a_named_curve_reads_the_names_of_its_own_file() {
    let dir = std::env::temp_dir().join(format!("aitna_name_scopes_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let curve = |k: f64| export(&dir, &format!("bezier({k}, 0, 1, {k})"));
    let (shape, file, module) = (curve(0.1), curve(0.7), curve(0.9));
    assert!(shape != file && file != module, "the three curves differ");
    assert!(export(&dir, "mine") == file, "a curve of the file");
    assert!(export(&dir, "curves.slow") == module, "a curve of a module");
    std::fs::remove_dir_all(&dir).unwrap();
}
