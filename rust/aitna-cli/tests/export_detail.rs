//! `aitna export glb --geometry-detail` and `--texture-detail` (`agent-plans/2026-12-31-export-quality.md`).

use std::path::PathBuf;
use std::process::Command;

struct Export {
    file: Vec<u8>,
    /// What the command prints.
    said: String,
    triangles: usize,
}

/// Export the program `src`, or a file of the repository, at a geometry detail.
fn export(name: &str, src: Option<&str>, detail: Option<&str>) -> Export {
    export_with(name, src, detail, &["--max-texture-size", "256"])
}

fn export_with(name: &str, src: Option<&str>, detail: Option<&str>, more: &[&str]) -> Export {
    let dir = std::env::temp_dir().join(format!("aitna-detail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = match src {
        Some(text) => {
            let path = dir.join(format!("{name}.aitna"));
            std::fs::write(&path, text).unwrap();
            path
        }
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../aitna").join(name),
    };
    let stem = source.file_stem().unwrap().to_string_lossy().to_string();
    let out = dir.join(format!("{stem}-{}.glb", detail.unwrap_or("none")));
    let mut run = Command::new(env!("CARGO_BIN_EXE_aitna"));
    run.args(["export", "glb"]).arg(&source).arg("-o").arg(&out).arg("--force").args(more);
    run.args(detail.iter().flat_map(|d| ["--geometry-detail", d]));
    let made = run.output().unwrap();
    let said = String::from_utf8_lossy(&made.stdout).to_string();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let count = said.split(" triangles").next().unwrap().rsplit(' ').next().unwrap();
    Export { file: std::fs::read(&out).unwrap(), triangles: count.parse().unwrap(), said }
}

#[test]
fn standard_is_the_file_with_no_option() {
    for name in ["eval/programs/mechanism_probe.aitna", "eval/programs/paint_probe.aitna"] {
        let (none, standard) = (export(name, None, None), export(name, None, Some("standard")));
        assert!(none.file == standard.file, "{name}");
        assert!(!standard.said.contains("the mesh is within"), "{}", standard.said);
    }
}

#[test]
fn each_geometry_detail_has_its_error_and_its_triangles() {
    let src = "wheels = shape {\n  part big = cyl(0.5, 0.1)\n  part small = cyl(0.01, 0.1) |> move((0, 0, 0.3))\n  \
               part facets = prism(6, 0.05, 0.1) |> move((0, 0, 0.5))\n  \
               part cut = cube(0.1) |> bevel(0.01, segments: 3) |> move((0, 0, 0.8))\n}\n";
    let [low, standard, high] = ["low", "standard", "high"].map(|q| export("wheels", Some(src), Some(q)));
    assert!(low.triangles < standard.triangles && standard.triangles < high.triangles);
    // the big circle is not finer at `low`, and the small one not coarser at `high`: a circle of
    // `n` steps has `4n - 4` triangles
    let flat = export("flat", Some(&src.replace("  part big = cyl(0.5, 0.1)\n", "")), Some("standard")).triangles;
    assert_eq!(standard.triangles - flat, 4 * 48 - 4);
    assert!(low.said.contains("mm of the curves (--geometry-detail low)"), "{}", low.said);
    let own = "form = shape {\n  part facets = prism(6, 0.05, 0.1)\n  part cut = cube(0.1) |> bevel(0.01, segments: 3) |> move((0, 0, 0.8))\n}\n";
    let [a, b, c] = ["low", "standard", "high"].map(|q| export("form", Some(own), Some(q)).triangles);
    assert!(a == b && b == c, "a count that the author wrote is form: {a} {b} {c}");
}

#[test]
fn a_part_that_a_detail_would_change_keeps_standard_and_the_report_says_why() {
    // the straight edge between the bore and the corner is the limit, and the turn is half a facet of `standard`
    let bore = "bore = shape {\n  part block = (cube((0.1, 0.1, 0.02)) ∖ (cyl(0.04, 1) |> rotz(deg(3.75)) \
                |> move((0.008, 0.05, 0)))) |> round(0.00104)\n}\n";
    let round = export("bore", Some(bore), Some("high"));
    assert!(round.said.contains("block has the mesh of `standard`: an edge cut of it is"), "{}", round.said);
    // at `low` the circle of the bar gets the 12 sides of the nut, in the same planes
    let nuts = "nuts = shape {\n  part base = box((-0.4, -0.4, -0.1), (0.4, 0.4, 0))\n  \
                part nut = prism(12, 0.005, 0.02) |> rotz(pi / 12) |> move((0, 0, 0.1))\n  \
                part bar = cyl(0.005, 0.02) |> move((0, 0, 0.11))\n}\n";
    let [low, high] = ["low", "high"].map(|q| export("nuts", Some(nuts), Some(q)).said);
    assert!(low.contains("bar has the mesh of `standard`: it and `nut` flicker against each other there"), "{low}");
    assert!(!high.contains("has the mesh of `standard`"), "{high}");
    // the shaft goes into the wall of its bore at `low`, by less than the error that the detail promises
    let shaft = "shaft = shape {\n  part base = cube((1, 1, 0.1))\n  \
                 part block = cube((0.2, 0.2, 0.1)) ∖ cyl(0.05008, 1) |> move((0, 0, 0.3))\n  \
                 part shaft = cyl(0.05, 0.3) |> rotz(deg(6)) |> move((0, 0, 0.3))\n}\n";
    let near = export("shaft", Some(shaft), Some("low"));
    assert!(!near.said.contains("has the mesh of `standard`"), "{}", near.said);
    let size = "size = shape {\n  param r: distance in 0.02..0.4 = 0.02\n  part base = box((-1, -1, -0.1), (1, 1, 0))\n  \
                part ball = sphere(r) |> move((0, 0, 0.5))\n  animate r pingpong period: 2\n}\n";
    let moves = export("size", Some(size), Some("low"));
    assert!(moves.said.contains("ball has the mesh of `standard`: its size moves in a clip"), "{}", moves.said);
}

/// The columns and rows of each picture of a GLB, from the headers of the PNG files.
fn pictures(file: &[u8]) -> Vec<(u32, u32)> {
    let word = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap());
    (0..file.len() - 24).filter(|&i| file[i..].starts_with(b"\x89PNG")).map(|i| (word(i + 16), word(i + 20))).collect()
}

const BALL: &str = "ball = shape {\n  let squares: Material = material(roughness: 0.6, base_colour: texture(pattern: checker, pitch: 0.123, \
                    colours: [(0.02, 0.02, 0.02), (0.9, 0.9, 0.9)]))\n  part ball = sphere(0.3)\n  finish ball with: squares\n}\n";

#[test]
fn the_geometry_detail_does_not_change_the_size_of_a_texture() {
    // the automatic size of this raster is near a limit, and it reads the mesh: that of `high` alone asks for two times as much
    let [standard, high] = ["standard", "high"].map(|q| export_with("ball", Some(BALL), Some(q), &[]));
    let (a, b) = (pictures(&standard.file), pictures(&high.file));
    assert!(!a.is_empty() && a == b, "{a:?} {b:?}");
    assert!(standard.triangles < high.triangles);
}

#[test]
fn the_texture_detail_changes_the_textures_alone() {
    let ball = &BALL.replace("0.123", "0.145");
    let at = |detail: &str| export_with("ball", Some(ball), None, &["--texture-detail", detail]);
    let [low, standard, high] = ["low", "standard", "high"].map(at);
    let none = export_with("ball", Some(ball), None, &[]);
    assert!(none.file == standard.file);
    assert!(low.triangles == standard.triangles && standard.triangles == high.triangles);
    let texels = |e: &Export| pictures(&e.file).iter().map(|(w, h)| w * h).sum::<u32>();
    assert!(texels(&low) < texels(&standard) && texels(&standard) < texels(&high));
    // a limit of the author holds, also at `high`
    let capped = ["--texture-detail", "high", "--max-texture-size", "1024"];
    let capped = export_with("ball", Some(ball), None, &capped);
    assert!(pictures(&capped.file).iter().all(|(w, h)| *w <= 1024 && *h <= 1024));
    assert!(capped.said.contains("--max-texture-size 1024 holds back `squares`"), "{}", capped.said);
}

/// The refusal of a command line, with nothing written.
fn refused(options: &[&str]) -> String {
    let made = Command::new(env!("CARGO_BIN_EXE_aitna")).args(["export", "glb", "x.aitna"]).args(options).output().unwrap();
    assert_eq!(made.status.code(), Some(2));
    String::from_utf8_lossy(&made.stderr).to_string()
}

#[test]
fn a_detail_that_does_not_exist_is_refused() {
    for option in ["--geometry-detail", "--texture-detail"] {
        let said = refused(&[option, "fine"]);
        assert!(said.contains(&format!("{option} must be low, standard, or high, not \"fine\"")), "{said}");
    }
    let old = refused(&["--quality", "low"]);
    assert!(old.contains("--geometry-detail") && old.contains("--texture-detail"), "{old}");
    // a texel length gives each size, so a detail has nothing to choose
    let both = refused(&["--texel-size", "1mm", "--texture-detail", "low"]);
    assert!(both.contains("Give one of the two"), "{both}");
}

/// The detail samples the exact surface, and a seat is on the exact surface. So the place of a copy on a
/// curved ribbon or tube does not change with the detail (AF-500, AF-505).
#[test]
fn a_seat_has_the_same_place_at_each_geometry_detail() {
    let rails = [
        ("bend", "arc((0, 0, 0), 2, 0°, 150°)"),
        ("ring", "circle(2)"),
        ("wave", "catmull([(0, 0, 0), (2, 1, 0.5), (4, 0, 0)])"),
        ("corner", "polyline([(0, 0, 0), (3, 0, 0), (3, 3, 0)])"),
    ];
    for (name, rail) in rails {
        let src = format!(
            "seats = shape {{\n  let rail: Path = {rail}\n  let tube: Solid = sweep(disc(0.3)) along rail\n  \
             let ribbon: Surface = sweep(segment((0.4, 0, 0), (0.8, 0.2, 0))) along rail\n  \
             part on_tube = grid(rows: 5, cols: 1, spread: (0, 0.1..0.9), at: (0.6, 0.5)) on (tubular on tube) of {{ cube(0.05) }}\n  \
             part on_ribbon = grid(rows: 5, cols: 1, gap: (0, 0.3), at: (0.8, 0.4)) on ribbon of {{ cube(0.05) }}\n  \
             part host = HOST\n}}\n"
        );
        let seats = src.replace("  part host = HOST\n", "");
        let [low, standard, high] = ["low", "standard", "high"].map(|q| export(name, Some(&seats), Some(q)).file);
        assert!(low == standard && standard == high, "{name}: a seat moved");
        if name != "corner" {
            let host = src.replace("HOST", "tube");
            let [low, high] = ["low", "high"].map(|q| export(name, Some(&host), Some(q)).triangles);
            assert!(low < high, "{name}: the detail reaches the host");
        }
    }
}
