//! End-to-end tests of the installable native executable, not an internal
//! library function. These catch CLI argument, exit-code, and GLB write bugs.
use std::path::{Path, PathBuf};
use std::process::Command;

fn asset(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../aitna/eval/programs")
        .join(name)
}

fn output(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("aitna-cli-{}-{name}.glb", std::process::id()))
}

#[test]
fn glb_export_produces_real_binary_meshes() {
    let out = output("beacon_plinth");
    let _ = std::fs::remove_file(&out);
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb", "--merge", "none"])
        .arg(asset("beacon_plinth.aitna"))
        .args(["--output"])
        .arg(&out)
        .arg("--json")
        .output()
        .expect("launch aitna");
    assert!(
        result.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert!(report.get("error").is_none(), "{report:?}");
    assert!(report["parts"].as_array().is_some_and(|a| !a.is_empty()));
    let bytes = std::fs::read(&out).unwrap();
    assert!(bytes.len() > 28);
    assert_eq!(&bytes[..4], b"glTF");
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 2);
    assert_eq!(
        u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize,
        bytes.len()
    );
    std::fs::remove_file(out).unwrap();
}

#[test]
fn failed_export_does_not_write_a_glb() {
    let out = output("bad-input");
    let _ = std::fs::remove_file(&out);
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args([
            "export",
            "glb",
            "/nonexistent/aitna/source.aitna",
            "--output",
        ])
        .arg(&out)
        .output()
        .expect("launch aitna");
    assert!(!result.status.success());
    assert!(!out.exists());
}

fn glb_json(bytes: &[u8]) -> (serde_json::Value, usize) {
    assert_eq!(&bytes[0..4], b"glTF");
    let size = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let doc = serde_json::from_slice(&bytes[20..20 + size]).unwrap();
    // 12-byte GLB header, then 8-byte JSON chunk header plus JSON payload,
    // followed by 8-byte BIN chunk header.
    (doc, 20 + size + 8)
}

#[test]
fn native_export_handles_source_relative_pbr_images_from_another_directory() {
    let dir = std::env::temp_dir().join(format!(
        "aitna-native-textures-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let assets = dir.join("asset");
    std::fs::create_dir_all(assets.join("maps")).unwrap();
    let png = |filename: &str, rgb: [u8; 3]| {
        std::fs::write(
            assets.join("maps").join(filename),
            aitna_core::png::encode_rgb8(4, 4, &rgb.repeat(16)),
        )
        .unwrap()
    };
    png("rough.png", [48, 48, 48]);
    png("metal.png", [218, 218, 218]);
    // A sloped HEIGHT image; direct attachment would be wrong because Aitna's
    // normal input denotes bump height rather than encoded tangent normals.
    let height: Vec<u8> = (0..16)
        .flat_map(|i| {
            let v = ((i % 4) * 64) as u8;
            [v, v, v]
        })
        .collect();
    std::fs::write(
        assets.join("maps/normal.png"),
        aitna_core::png::encode_rgb8(4, 4, &height),
    )
    .unwrap();
    let source = assets.join("textured.aitna");
    std::fs::write(
        &source,
        r#"textured = shape {
  let finish_pbr: Material = material(
    base_colour: texture(pattern: checker, scale: 24,
      colours: [(0.2,0.25,0.3),(0.8,0.8,0.8)]),
    roughness: texture(image: "maps/rough.png"),
    metallic: texture(image: "maps/metal.png"),
    normal: texture(image: "maps/normal.png"))
  part hull = cube((1, 1, 0.20))
  finish hull with:finish_pbr uv:box
}
"#,
    )
    .unwrap();
    let output = dir.join("test.glb");
    // The process CWD is the parent of the source directory, NOT the source's
    // parent. Paths relative to that CWD must NOT determine material bytes.
    let proc = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .current_dir(&dir)
        .args(["export", "glb"])
        .arg(&source)
        .args(["--output"])
        .arg(&output)
        .args(["--texture-size", "512", "--json"])
        .output()
        .unwrap();
    assert!(
        proc.status.success(),
        "{}",
        String::from_utf8_lossy(&proc.stderr)
    );
    let buf = std::fs::read(&output).unwrap();
    let (doc, bin_start) = glb_json(&buf);
    let mats = doc["materials"].as_array().unwrap();
    let pbr = mats
        .iter()
        .find(|m| m.get("normalTexture").is_some())
        .unwrap();
    assert!(pbr["pbrMetallicRoughness"]["baseColorTexture"].is_object());
    assert!(pbr["pbrMetallicRoughness"]["metallicRoughnessTexture"].is_object());
    assert!(pbr["normalTexture"].is_object());
    assert_eq!(pbr["extras"]["aitna_texture"]["roughness"]["kind"], "image");
    assert_eq!(pbr["extras"]["aitna_texture"]["metallic"]["kind"], "image");
    let get_png = |texture_ref: &serde_json::Value| -> Vec<u8> {
        let texture = texture_ref["index"].as_u64().unwrap() as usize;
        let image = doc["textures"][texture]["source"].as_u64().unwrap() as usize;
        let view = doc["images"][image]["bufferView"].as_u64().unwrap() as usize;
        let start = doc["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
        let size = doc["bufferViews"][view]["byteLength"].as_u64().unwrap() as usize;
        buf[bin_start + start..bin_start + start + size].to_vec()
    };
    let mr = get_png(&pbr["pbrMetallicRoughness"]["metallicRoughnessTexture"]);
    assert_eq!(&mr[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    // The procedural base colour makes the slot SOLID (composed-surface-
    // appearance plan §10.1): every channel, the image-backed MR included,
    // bakes per texel on the one atlas of the fixed size, through TEXCOORD_0.
    assert_eq!(u32::from_be_bytes(mr[16..20].try_into().unwrap()), 512);
    let color = get_png(&pbr["pbrMetallicRoughness"]["baseColorTexture"]);
    assert_eq!(u32::from_be_bytes(color[16..20].try_into().unwrap()), 512);
    let normal = get_png(&pbr["normalTexture"]);
    // Aitna normal: image is a bump/height field, not a pre-encoded RGB
    // tangent normal. The GLB contains a baked tangent-space normal map.
    assert_eq!(&normal[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    assert_ne!(
        normal,
        std::fs::read(assets.join("maps/normal.png")).unwrap()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_texture_size_is_rejected_before_any_output() {
    let out = output("invalid-texture");
    let _ = std::fs::remove_file(&out);
    let proc = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .arg(asset("beacon_plinth.aitna"))
        .args(["-o"])
        .arg(&out)
        .args(["--texture-size", "8000"])
        .output()
        .unwrap();
    assert!(!proc.status.success());
    assert!(String::from_utf8_lossy(&proc.stderr).contains("--texture-size"));
    assert!(!out.exists());
}

/// A `finish` of `tubular on` a ring paints its wall, and no finish is lost.
#[test]
fn a_finish_on_the_wall_of_a_ring_is_in_the_file() {
    let out = output("halo_ring");
    let _ = std::fs::remove_file(&out);
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .arg(asset("halo_ring.aitna"))
        .args(["--output"])
        .arg(&out)
        .arg("--json")
        .output()
        .expect("launch aitna");
    assert!(result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(!stderr.contains("W-FINISH-DROPPED"), "stderr: {stderr}");
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let lost = |a: &serde_json::Value| a["code"] == "W-FINISH-DROPPED";
    assert!(!report["advisories"]
        .as_array()
        .expect("advisories")
        .iter()
        .any(lost));
    std::fs::remove_file(out).unwrap();
}

/// Export `src` as `name.aitna`: `(success, stderr, the bytes of the file if there is one)`.
fn export_source(name: &str, src: &str, flags: &[&str]) -> (bool, String, Option<Vec<u8>>) {
    let dir = std::env::temp_dir().join(format!("aitna-lost-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.aitna"));
    std::fs::write(&file, src).unwrap();
    let out = dir.join("out.glb");
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb", "--merge", "none"])
        .arg(&file)
        .arg("-o")
        .arg(&out)
        .args(flags)
        .output()
        .expect("launch aitna");
    let bytes = std::fs::read(&out).ok();
    std::fs::remove_dir_all(&dir).unwrap();
    (
        result.status.success(),
        String::from_utf8_lossy(&result.stderr).into_owned(),
        bytes,
    )
}

/// A part that does not reach the file is an ERROR that names the part, the line and the
/// reason: a boolean that leaves nothing, and a part that is a curve.
#[test]
fn a_lost_part_fails_the_export() {
    let cases = [
        (
            "gone",
            "cube(0.1) ∩ (cube(0.1) |> move((1, 0, 0)))",
            "the geometry is empty",
        ),
        ("wire", "circle(1)", "the part is a curve"),
    ];
    for (name, expr, why) in cases {
        let src = format!("{name} = shape {{\n  part good = cube(0.3)\n  part bad = {expr}\n}}\n");
        let (ok, stderr, file) = export_source(name, &src, &[]);
        assert!(!ok && file.is_none(), "{name}: {stderr}");
        assert!(
            stderr.contains("part `bad`") && stderr.contains(why),
            "{stderr}"
        );
        assert!(
            stderr.contains(&format!("{name}.aitna:3)")),
            "names the line: {stderr}"
        );

        let (ok, stderr, file) = export_source(name, &src, &["--allow-partial"]);
        assert!(ok && file.is_some(), "{name}: {stderr}");
        assert!(stderr.contains("warning E-DROP: part `bad`"), "{stderr}");
    }
}

/// The sides of a sweep with `scale:` or `twist:` have no places yet. Each use of one stops the build, and
/// the message says that it is not implemented. A `finish` of all the sides works.
#[test]
fn a_place_on_a_tapered_or_twisted_sweep_is_refused() {
    let uses = [
        "surface m = quad(0.03) on skin @ (10%, 50%)\n  finish m with: red",
        "surface m = quad(0.03) on skin @ (10%, 50%)\n  emboss m depth: 0.004",
        "surface m = quad(0.03) on skin @ (10%, 50%)\n  engrave m depth: 0.004",
        "surface one = tubular(direction: (0, 1, 0)) on bar\n  finish one with: red",
        "part knob = sphere(0.01)\n  attach knob to: (skin @ (10%, 50%))",
        "part knob = sphere(0.01) |> align(skin @ (10%, 50%))",
        "part knob = grid(rows: 3, cols: 1) on skin of { sphere(0.01) }",
        "finish skin with: red",
    ];
    for law in ["scale: { s -> 1 - 0.5 * s }", "twist: { s -> 1.5 * s }"] {
        for (i, what) in uses.iter().enumerate() {
            let src = format!(
                "let red: Material = material(base_colour: (0.8, 0.1, 0.1))\nt = shape {{\n  part bar = \
                 sweep(quad(0.1), {law}) along segment((0, 0, 0), (0, 0, 0.5))\n  surface skin = tubular on bar\n  \
                 {what}\n}}\n"
            );
            let (ok, stderr, file) = export_source(&format!("law{i}"), &src, &[]);
            let works = i == uses.len() - 1;
            assert_eq!(
                (ok, file.is_some()),
                (works, works),
                "{law} {what}: {stderr}"
            );
            assert!(
                works || stderr.contains("is not implemented yet"),
                "{law} {what}: {stderr}"
            );
        }
    }
}

/// A sheet is no face of a solid. The build refuses the decal: a finish that paints nothing is an error.
#[test]
fn a_decal_that_has_no_flat_host_fails_the_export() {
    let hosts = [("sheet", "quad(1)", "h")];
    for (name, host, face) in hosts {
        let src = format!(
            "{name} = shape {{\n  part h = {host}\n  surface f = {face}\n  surface m = disc(0.1) on f \
             @ center\n  finish m with: material(base_colour: (0.8, 0.1, 0.1))\n}}\n"
        );
        let (ok, stderr, file) = export_source(name, &src, &[]);
        assert!(!ok && file.is_none(), "{name}: {stderr}");
        assert!(stderr.contains("E-CAP"), "{name}: {stderr}");
    }
}

/// A mark on a curved face that cannot lie there as it is: it would meet itself, a relief
/// goes past the edge of the face, or a row overlaps in a chain round the body.
/// A mark stands upright, so on this pipe the height of a mark goes along the rail.
#[test]
fn a_sticker_that_does_not_fit_fails_the_export() {
    let cone = ("cone(0.2, 0.4)", "conical(axis: (0, 0, 1)) on h");
    let ball = ("sphere(0.2)", "spherical on h");
    let pipe = (
        "sweep(disc(0.05)) along polyline([(0, 0, 0), (0, 0, 1), (0.6, 0, 1.4)])",
        "tubular on h",
    );
    let cases = [
        (
            pipe,
            "quad(0.4, 0.05) on f @ (30%, 50%)",
            "finish m with: red",
            "meet itself",
        ),
        (
            pipe,
            "quad(0.05, 0.4) on f @ (58%, 50%)",
            "finish m with: red",
            "corner below it",
        ),
        (
            cone,
            "disc(0.23) on f @ (0%, 50%)",
            "finish m with: red",
            "meet itself",
        ),
        (
            cone,
            "disc(0.05) on f @ (0%, 5%)",
            "emboss m depth: 0.01",
            "past the edge",
        ),
        (
            ball,
            "linear(count: 12, spread: 0%..92%) on f of { disc(0.08) }",
            "emboss m depth: 0.01",
            "goes too far round the body",
        ),
    ];
    for ((host, face), mark, use_, why) in cases {
        let src = format!(
            "p = shape {{\n  let red: Material = material(base_colour: (0.8, 0.1, 0.1))\n  part h = \
             {host}\n  surface f = {face}\n  surface m = {mark}\n  {use_}\n}}\n"
        );
        let (ok, stderr, file) = export_source("p", &src, &[]);
        assert!(!ok && file.is_none(), "{mark}: {stderr}");
        assert!(
            stderr.contains("E-CAP") && stderr.contains(why),
            "{mark}: {stderr}"
        );
    }
    // the far point of a sphere is not the anchor: two marks there do not meet
    let two = "p = shape {\n  part h = sphere(0.2)\n  surface f = spherical on h\n  surface m = \
               linear(count: 2, spread: 0%..50%) on f of { disc(0.05) }\n  emboss m depth: 0.01\n}\n";
    let (ok, stderr, _) = export_source("p", two, &[]);
    assert!(ok, "{stderr}");
}

/// The checker refuses the program, so the export does too, with each error at its place. An
/// ignored argument gives a model that is wrong and looks finished. `--allow-partial` is for
/// a lost part, not for an error. The file that is there already stays.
#[test]
fn a_program_with_an_error_is_not_exported() {
    let src = "x = shape {\n  part seats = grid(rows: 4, cols: 4, spacing: (0.5, 0.8)) of \
               { cube(0.3) }\n  part b = cube(1, bogus: 2)\n}\n";
    let dir = std::env::temp_dir().join(format!("aitna-errors-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, out) = (dir.join("x.aitna"), dir.join("x.glb"));
    std::fs::write(&file, src).unwrap();
    std::fs::write(&out, "an older export").unwrap();
    for flags in [&[][..], &["--allow-partial"], &["--json"]] {
        let run = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["export", "glb", "--merge", "none"])
            .arg(&file)
            .arg("-o")
            .arg(&out)
            .args(flags)
            .output()
            .expect("launch aitna");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(1), "{stderr}");
        assert!(
            stderr.contains("x.aitna:2:16: E-ARG `grid` has no argument `spacing:`"),
            "{stderr}"
        );
        assert!(stderr.contains("x.aitna:3:12: E-ARG"), "{stderr}");
        assert_eq!(std::fs::read(&out).unwrap(), b"an older export");
        if flags == ["--json"] {
            let doc: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
            let at: Vec<_> = doc["errors"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| (e["code"].as_str().unwrap(), e["line"].as_u64().unwrap()))
                .collect();
            assert_eq!(at, [("E-ARG", 2), ("E-ARG", 3)]);
        } else {
            assert!(run.stdout.is_empty());
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Two committed programs that lose a part stay refused, each for its own reason.
#[test]
fn the_programs_that_lose_a_part_are_refused() {
    for (name, reason) in [
        ("parts_drawer.aitna", "E-CALL 'height' is a param"),
        ("edges_probe.aitna", "is lost: the part is a curve"),
    ] {
        let src = std::fs::read_to_string(asset(name)).unwrap();
        let (ok, stderr, file) = export_source(name.trim_end_matches(".aitna"), &src, &[]);
        assert!(!ok && file.is_none(), "{name}: {stderr}");
        assert!(stderr.contains(reason), "{name}: {stderr}");
    }
}

/// A mark beside its face is a warning of the export, and not only of the review (AF-463).
#[test]
fn a_mark_on_no_face_is_never_silent() {
    let src = |at: &str| {
        format!(
            "a = shape {{\n  part p = cube(1)\n  surface m = disc(0.1) on (planar(normal: (0, 0, 1)) on p) \
             @ {at}\n  finish m with: material(base_colour: (1, 0, 0))\n}}"
        )
    };
    let (ok, said, glb) = export_source("mark_beside", &src("(1.4, 0.5)"), &[]);
    assert!(
        ok && glb.is_some(),
        "a warning does not stop the export: {said}"
    );
    assert!(
        said.contains("warning W-FINISH-EMPTY: the mark on 'p' lies on no face"),
        "{said}"
    );
    let (_, said, _) = export_source("mark_on", &src("center"), &[]);
    assert!(!said.contains("warning"), "{said}");
}

/// The checker does not know the sort of a closure binder. The export still refuses a moved
/// point there, and does not leave it in its place (AF-221).
#[test]
fn a_moved_point_is_never_silent() {
    let src = "x = shape {\n  part p = map([(0, 0, 0), (1, 0, 0)]) of \
               { q -> sphere(0.1) |> move(q |> move((0, 0, 1))) }\n}\n";
    let (ok, stderr, file) = export_source("moved_point", src, &[]);
    assert!(!ok && file.is_none(), "{stderr}");
    assert!(
        stderr.contains("move a point with arithmetic: `v + d` (line 2)"),
        "{stderr}"
    );
}

/// A warning does not stop an export.
#[test]
fn a_program_with_a_warning_is_exported() {
    // `desk_fan` has W-ANIM-PERIOD
    let src = std::fs::read_to_string(asset("desk_fan.aitna")).unwrap();
    let (ok, stderr, file) = export_source("desk_fan", &src, &[]);
    assert!(ok && file.is_some(), "{stderr}");
}

/// `--allow-partial` permits some parts, not none.
#[test]
fn an_export_with_no_part_left_fails() {
    let src = "none = shape {\n  part bad = circle(1)\n}\n";
    let (ok, stderr, file) = export_source("none", src, &["--allow-partial"]);
    assert!(!ok && file.is_none(), "{stderr}");
}

/// A part that a parameter turns off denotes ∅. The author chose that, so it is not lost.
#[test]
fn a_part_that_denotes_nothing_is_not_lost() {
    let src = "off = shape {\n  part good = cube(0.3)\n  \
               part extra = map(count: 0) of { k: index -> cube(0.1) } |> move((1, 0, 0))\n}\n";
    let (ok, stderr, file) = export_source("off", src, &[]);
    assert!(ok && file.is_some(), "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
}

#[test]
fn export_is_silent_when_every_finish_applies() {
    let out = output("beacon_plinth_silent");
    let _ = std::fs::remove_file(&out);
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .arg(asset("beacon_plinth.aitna"))
        .args(["--output"])
        .arg(&out)
        .output()
        .expect("launch aitna");
    assert!(result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(!stderr.contains("W-FINISH-DROPPED"), "stderr: {stderr}");
    std::fs::remove_file(out).unwrap();
}

/// `--timings=PATH` writes the stage record to PATH and changes neither the
/// GLB bytes nor the `--json` review on stdout.
#[test]
fn timings_flag_writes_a_record_and_keeps_the_output() {
    let run = |tag: &str, timings: Option<&Path>| {
        let out = output(tag);
        let _ = std::fs::remove_file(&out);
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_aitna"));
        cmd.args(["export", "glb"])
            .arg(asset("beacon_plinth.aitna"))
            .arg("-o")
            .arg(&out)
            .arg("--json");
        if let Some(p) = timings {
            cmd.arg(format!("--timings={}", p.display()));
        }
        let result = cmd.output().expect("launch aitna");
        assert!(result.status.success());
        let glb = std::fs::read(&out).unwrap();
        std::fs::remove_file(out).unwrap();
        (glb, result.stdout)
    };
    let rec = std::env::temp_dir().join(format!("aitna-cli-{}-timings.json", std::process::id()));
    let (plain_glb, plain_json) = run("plain", None);
    let (timed_glb, timed_json) = run("timed", Some(&rec));
    assert_eq!(plain_glb, timed_glb);
    assert_eq!(plain_json, timed_json);
    let text = std::fs::read_to_string(&rec).unwrap();
    std::fs::remove_file(&rec).unwrap();
    let t: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(t["aitna_timings"], 1);
    assert_eq!(t["command"], "export glb");
    assert!(t["total_ms"].as_f64().unwrap() > 0.0);
    assert!(
        !Path::new(&format!("{}.reached", rec.display())).exists(),
        "the CLI removes PATH.reached once the record is written"
    );
}

/// glTF has no field for a clip that plays one time (AF-174). So the `once` channels get
/// their own clip with a mark in `extras`, and the channels that repeat keep `loop`.
#[test]
fn a_once_channel_gets_a_clip_that_says_so() {
    let dir = std::env::temp_dir().join(format!("aitna-once-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rail = "slide {p} to:segment((0, 0, 0), (0, 0, 1)) -> {d}: distance in 0..1 rest: 0";
    let joint = |j: &str, p: &str, d: &str| {
        format!(
            "  joint {j} = {}\n",
            rail.replace("{p}", p).replace("{d}", d)
        )
    };
    let base = format!(
        "s = shape {{\n  part a = cube(0.2)\n  part b = cube(0.2) |> move((1, 0, 0))\n  \
         part c = cube(0.2) |> move((2, 0, 0))\n{}{}{}",
        joint("j", "a", "t"),
        joint("k", "b", "u"),
        joint("m", "c", "v")
    );
    let export = |modes: [&str; 3]| {
        let (src, out) = (dir.join("s.aitna"), dir.join("s.glb"));
        let anim = format!(
            "  animate j {} period: 2\n  animate k {} period: 3\n  animate m {} period: 5\n}}\n",
            modes[0], modes[1], modes[2]
        );
        std::fs::write(&src, format!("{base}{anim}")).unwrap();
        let r = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["export", "glb", "--merge", "none"])
            .arg(&src)
            .arg("-o")
            .arg(&out)
            .output()
            .expect("launch aitna");
        assert!(r.status.success());
        let doc = glb_json(&std::fs::read(&out).unwrap()).0;
        let clips: Vec<(String, bool, usize, f64)> = doc["animations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| {
                let input = a["samplers"][0]["input"].as_u64().unwrap() as usize;
                (
                    a["name"].as_str().unwrap().to_string(),
                    a["extras"]["aitna_playback"] == "once",
                    a["channels"].as_array().unwrap().len(),
                    doc["accessors"][input]["max"][0].as_f64().unwrap(),
                )
            })
            .collect();
        (
            clips,
            String::from_utf8_lossy(&r.stderr).contains("I-ANIM-ONCE"),
        )
    };
    let (clips, note) = export(["once", "once", "pingpong"]);
    // the `once` clip ends with its longest channel, and not at the lcm of the periods
    assert_eq!(
        clips,
        vec![
            ("loop".into(), false, 1, 5.0),
            ("once".into(), true, 2, 3.0)
        ]
    );
    assert!(note);
    let (clips, note) = export(["pingpong", "loop", "pingpong"]);
    assert_eq!(clips, vec![("loop".into(), false, 3, 30.0)]);
    assert!(!note);
    std::fs::remove_dir_all(dir).unwrap();
}

/// An error speaks the author's language: the expression as it is written, and the line. It
/// never holds a dump of the kernel's own data.
#[test]
fn an_error_names_the_line_and_holds_no_dump() {
    let cases = [
        (
            "list",
            "group([cube(0.1)] |> move((0, 0, 1)))",
            "a list `[…]`",
        ),
        (
            "sort",
            "cube(pivot((0, 0, 1)))",
            "expected a number, got a Frame",
        ),
        (
            "chart",
            "cube(0.1) |> move(cube(1) @ (0.5, 0.5))",
            "this is a Solid",
        ),
    ];
    for (name, expr, why) in cases {
        let src = format!("{name} = shape {{\n  part good = cube(0.3)\n  part bad = {expr}\n}}\n");
        let (ok, stderr, _) = export_source(name, &src, &[]);
        assert!(
            !ok && stderr.contains(why) && stderr.contains("(line 3)"),
            "{stderr}"
        );
        for dump in ["Expr", "Span", "kind:", "Some(", "Geo::", "\\\""] {
            assert!(!stderr.contains(dump), "{stderr}");
        }
    }
}

/// A file name with no directory is in the working directory, and so are its imports. An
/// error inside an imported file names that file.
#[test]
fn a_bare_file_name_resolves_its_imports() {
    let dir = std::env::temp_dir().join(format!("aitna-bare-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let peg =
        |bad: &str| format!("peg = shape {{\n  part ok = cube(1)\n  part other = {bad}\n}}\n");
    let main = "import \"parts\" as h\nmain = shape {\n  part a = cube(1)\n  part b = h.peg()\n}\n";
    std::fs::write(dir.join("main.aitna"), main).unwrap();
    let run = |bad: &str| {
        std::fs::write(dir.join("parts.aitna"), peg(bad)).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["export", "glb", "main.aitna"])
            .current_dir(&dir)
            .output()
            .expect("launch aitna");
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let good = run("cube(2)");
    let bad = run("cube(pivot((0, 0, 1)))");
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(good.0, "{}", good.1);
    assert!(
        !bad.0 && bad.1.contains("(line 3 of ") && bad.1.contains("parts.aitna)"),
        "{}",
        bad.1
    );
}

/// A hinge that turns `cycles` times in a loop of `period` seconds.
const SWING: &str = "swing = shape {
  param t: ratio in 0..1 = 0
  param slow: ratio in 0..1 = 0
  part post = cube(0.1)
  part arm = cube(0.1) |> move((1, 0, 0))
  part leg = cube(0.1) |> move((2, 0, 0))
  joint a = hinge arm to:(axis(segment((1, 0, 0), (1, 0, 1)))) -> x = t * 1.5
  joint b = hinge leg to:(axis(segment((2, 0, 0), (2, 0, 1)))) -> y = slow
  animate t pingpong period: 0.7
  animate slow loop period: PERIOD
}
";

/// The key times of each animation, and the output of the command.
fn exported_keys(period: &str, args: &[&str]) -> (Vec<Vec<f32>>, std::process::Output) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let out = output(&format!("keys-{n}"));
    let src = out.with_extension("aitna");
    std::fs::write(&src, SWING.replace("PERIOD", period)).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb", "--merge", "none"])
        .arg(&src)
        .arg("-o")
        .arg(&out)
        .args(args)
        .output()
        .expect("launch aitna");
    std::fs::remove_file(&src).unwrap();
    let Ok(bytes) = std::fs::read(&out) else {
        return (Vec::new(), result);
    };
    std::fs::remove_file(&out).unwrap();
    let (doc, bin) = glb_json(&bytes);
    let times = |a: &serde_json::Value| {
        let acc = &doc["accessors"][a["samplers"][0]["input"].as_u64().unwrap() as usize];
        let view = &doc["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
        let at = bin + view["byteOffset"].as_u64().unwrap_or(0) as usize;
        let n = acc["count"].as_u64().unwrap() as usize;
        let four = |i: usize| bytes[at + 4 * i..at + 4 * i + 4].try_into().unwrap();
        (0..n).map(|i| f32::from_le_bytes(four(i))).collect()
    };
    let animations = doc["animations"].as_array().into_iter().flatten();
    (animations.map(times).collect(), result)
}

#[test]
fn the_keys_of_an_export_follow_the_clip() {
    // AF-67: 24 for each second, at least 24, and one more at the seam. The grid
    // of a `pingpong` with 10 cycles in 7 s is 20, and 168 goes to 180.
    for (period, args, keys, seconds) in [
        ("7", &[][..], 180, 7.0),
        ("0.7", &[], 24, 0.7),
        ("7", &["--keys-per-second", "60"], 420, 7.0),
        ("7", &["--keys", "31"], 31, 7.0),
    ] {
        let (clips, result) = exported_keys(period, args);
        assert!(result.status.success(), "{args:?}");
        let [times] = &clips[..] else {
            panic!("one clip: {clips:?}")
        };
        assert_eq!(times.len(), keys + 1, "{period} {args:?}");
        assert_eq!((times[0], times[keys]), (0.0, seconds as f32));
        if args.is_empty() {
            // the turning point of the first cycle has a key
            assert!(times.iter().any(|t| (t - 0.35).abs() < 1e-6), "{period}");
        }
    }
    // each named clip has the count of its own length
    let (clips, _) = exported_keys("7", &["--clip", "fast=t", "--clip", "long=slow"]);
    let counts: Vec<usize> = clips.iter().map(|t| t.len().max(2)).collect();
    assert_eq!(counts, [25, 169], "{clips:?}");
}

#[test]
fn a_clip_over_the_key_limit_says_so() {
    let (clips, result) = exported_keys("700", &[]);
    assert_eq!(clips[0].len(), 2401);
    let err = String::from_utf8_lossy(&result.stderr);
    assert!(
        err.contains("W-ANIM-KEYS") && err.contains("16800"),
        "{err}"
    );
}

#[test]
fn a_wrong_key_option_writes_nothing() {
    for args in [
        &["--keys", "1"][..],
        &["--keys", "2401"],
        &["--keys", "2.5"],
        &["--keys", "many"],
        &["--keys-per-second", "0"],
        &["--keys-per-second", "-3"],
        &["--keys", "30", "--keys-per-second", "30"],
    ] {
        let (clips, result) = exported_keys("7", args);
        assert!(!result.status.success() && clips.is_empty(), "{args:?}");
        assert!(!result.stderr.is_empty(), "{args:?}");
    }
}

/// Export `source` from a new directory that `files` fill. `old` is in the output file
/// before the export. Returns the process and what the output file holds after it.
fn export_with(
    name: &str,
    files: &[(&str, &[u8])],
    source: &str,
    args: &[&str],
    old: Option<&[u8]>,
) -> (std::process::Output, Option<Vec<u8>>) {
    let dir = std::env::temp_dir().join(format!("aitna-image-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, bytes) in files {
        std::fs::write(dir.join(file), bytes).unwrap();
    }
    std::fs::write(dir.join("im.aitna"), source).unwrap();
    let out = dir.join("im.glb");
    if let Some(old) = old {
        std::fs::write(&out, old).unwrap();
    }
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb", "--merge", "none"])
        .arg(dir.join("im.aitna"))
        .arg("-o")
        .arg(&out)
        .args(args)
        .output()
        .unwrap();
    let file = std::fs::read(&out).ok();
    std::fs::remove_dir_all(&dir).unwrap();
    (result, file)
}

/// A part `a` with a finish, and a flat mark `tag` with a decal.
fn finished(finish: &str) -> String {
    format!(
        "im = shape {{\n  part a = box((-1, -1, 0), (1, 1, 1))\n  \
         surface top = planar(normal: (0, 0, 1)) on a\n  \
         surface tag = (quad(0.6, 0.6) on top) @ center\n  {finish}\n}}\n"
    )
}

const CUT_PNG: &[u8] = b"\x89PNG\r\n\x1a\ncut";
const CUT_JPEG: &[u8] = b"\xff\xd8\xff\xe0cut";

#[test]
fn an_image_that_does_not_load_stops_the_export() {
    let files: &[(&str, &[u8])] = &[
        ("cut.png", CUT_PNG),
        ("cut.jpg", CUT_JPEG),
        ("pic.webp", b"RIFF\0\0\0\0WEBPVP8 "),
    ];
    for (k, (finish, file, channel)) in [
        ("finish a with:texture(image: \"gone.png\")", "gone.png", "base_colour"),
        ("finish a with:texture(image: \"cut.png\")", "cut.png", "base_colour"),
        ("finish a with:texture(image: \"cut.jpg\")", "cut.jpg", "base_colour"),
        ("finish a with:texture(image: \"pic.webp\")", "pic.webp", "base_colour"),
        ("finish a with:material(normal: texture(image: \"gone.png\"))", "gone.png", "normal"),
        ("finish tag with:texture(image: \"cut.png\")", "cut.png", "decal"),
        (
            "finish a with:material(roughness: mix(0.2, 0.8, mask: texture(image: \"cut.jpg\", decode: linear)))",
            "cut.jpg",
            "roughness",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let old: &[u8] = b"the last good file";
        let (r, left) = export_with(&format!("stop{k}"), files, &finished(finish), &[], Some(old));
        let err = String::from_utf8_lossy(&r.stderr);
        assert!(!r.status.success(), "{finish}: {err}");
        assert_eq!(left.as_deref(), Some(old), "{finish}: the old file stays");
        assert!(err.contains(file) && err.contains(&format!("{channel} of part a")), "{finish}: {err}");
        assert!(err.trim_end().lines().last().unwrap().contains("--force"), "{err}");

        let (r, left) = export_with(&format!("force{k}"), files, &finished(finish), &["--force"], None);
        let err = String::from_utf8_lossy(&r.stderr);
        assert!(r.status.success(), "{finish}: {err}");
        assert!(left.unwrap().starts_with(b"glTF"));
        assert!(err.contains("WARNING: this file is NOT complete") && err.contains(file), "{err}");
    }
}

#[test]
fn each_broken_image_is_in_the_list_and_in_the_json() {
    let source = finished(
        "finish a with:material(base_colour: texture(image: \"one.png\"), roughness: texture(image: \"two.png\"))\n  \
         part b = cube(0.2) |> move((3, 0, 0))\n  finish b with:texture(image: \"one.png\")",
    );
    for args in [&["--json"][..], &["--json", "--force"]] {
        let (r, file) = export_with("list", &[("two.png", CUT_PNG)], &source, args, None);
        assert_eq!(
            (r.status.success(), file.is_some()),
            (args.len() == 2, args.len() == 2)
        );
        let review: serde_json::Value = serde_json::from_slice(&r.stdout).unwrap();
        let rows = review["failed_images"].as_array().unwrap();
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert!(rows[0]["message"].as_str().unwrap().contains("one.png"));
        assert_eq!(
            rows[0]["used_by"],
            serde_json::json!([{"part": "a", "channel": "base_colour"}, {"part": "b", "channel": "base_colour"}])
        );
        assert_eq!(
            rows[1]["used_by"],
            serde_json::json!([{"part": "a", "channel": "roughness"}])
        );
    }
}

/// `--force` is for images and motions, `--allow-partial` is for lost parts, and neither permits the
/// other fault or an error in the source. A program with both faults lists both.
#[test]
fn each_option_covers_its_own_fault() {
    for (name, lost) in [
        ("curve", "part b = circle(1)"),
        (
            "empty",
            "part b = cube(0.1) ∩ (cube(0.1) |> move((1, 0, 0)))",
        ),
    ] {
        let source = finished(&format!(
            "finish a with:texture(image: \"gone.png\")\n  {lost}"
        ));
        for (args, image, part) in [
            (&[][..], true, true),
            (&["--force"], false, true),
            (&["--allow-partial"], true, false),
            (&["--force", "--allow-partial"], false, false),
        ] {
            let (r, file) = export_with(name, &[], &source, args, None);
            let err = String::from_utf8_lossy(&r.stderr);
            let ok = !image && !part;
            assert_eq!(
                (r.status.success(), file.is_some()),
                (ok, ok),
                "{name} {args:?}: {err}"
            );
            assert!(
                err.contains("gone.png") && err.contains("part `b`"),
                "{name} {args:?}: {err}"
            );
            assert_eq!(err.contains("Use --force"), image, "{name} {args:?}: {err}");
            assert_eq!(
                err.contains("with --allow-partial"),
                part,
                "{name} {args:?}: {err}"
            );
        }
    }
    let source = finished("part b = cube(no_such_name)");
    let (r, file) = export_with(
        "source",
        &[],
        &source,
        &["--force", "--allow-partial"],
        None,
    );
    assert!(
        !r.status.success() && file.is_none(),
        "{}",
        String::from_utf8_lossy(&r.stderr)
    );
}

/// The picture of a flush decal is in the GLB (AF-222). The export showed the
/// missing-texture marker for an image that loads.
#[test]
fn a_decal_shows_its_picture() {
    let png = aitna_core::png::encode_rgb8(2, 1, &[200, 0, 0, 0, 0, 200]);
    let (r, file) = export_with(
        "decal",
        &[("two.png", &png)],
        &finished("finish tag with:texture(image: \"two.png\", filter: nearest)"),
        &[],
        None,
    );
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let file = file.unwrap();
    let (doc, bin) = glb_json(&file);
    let view = doc["images"][0]["bufferView"].as_u64().unwrap() as usize;
    let at = bin + doc["bufferViews"][view]["byteOffset"].as_u64().unwrap_or(0) as usize;
    let len = doc["bufferViews"][view]["byteLength"].as_u64().unwrap() as usize;
    let img = aitna_core::png::decode_rgb8(&file[at..at + len]).unwrap();
    let texel = |x: u32| {
        let i = ((img.h / 2 * img.w + x) * 3) as usize;
        [img.rgb[i], img.rgb[i + 1], img.rgb[i + 2]]
    };
    // `u` runs to the right seen from outside, so the picture is not mirrored
    assert_eq!(
        (texel(img.w / 4), texel(img.w * 3 / 4)),
        ([200, 0, 0], [0, 0, 200])
    );
}

/// A decal covers each channel of its host: the metal, the roughness, the light and the bump.
/// A channel that is one value on both writes no texture.
#[test]
fn a_decal_has_its_own_metal_light_and_bump() {
    let material = |finish: &str| {
        let src = finished(finish);
        let (ok, stderr, file) = export_source("im", &src, &[]);
        assert!(ok, "{stderr}");
        let file = file.unwrap();
        let (doc, bin) = glb_json(&file);
        let mats = doc["materials"].as_array().unwrap();
        let m = mats
            .iter()
            .find(|m| m["pbrMetallicRoughness"]["baseColorTexture"].is_object());
        let m = m.expect("the decal slot").clone();
        let middle = |t: &serde_json::Value| {
            let img = doc["textures"][t["index"].as_u64().unwrap() as usize]["source"].as_u64();
            let view = doc["images"][img.unwrap() as usize]["bufferView"]
                .as_u64()
                .unwrap() as usize;
            let at = bin + doc["bufferViews"][view]["byteOffset"].as_u64().unwrap_or(0) as usize;
            let len = doc["bufferViews"][view]["byteLength"].as_u64().unwrap() as usize;
            let img = aitna_core::png::decode_rgb8(&file[at..at + len]).unwrap();
            let px = |x: u32, y: u32| {
                let i = ((y * img.w + x) * 3) as usize;
                [img.rgb[i], img.rgb[i + 1], img.rgb[i + 2]]
            };
            (px(0, 0), px(img.w / 2, img.h / 2))
        };
        let pbr = &m["pbrMetallicRoughness"]["metallicRoughnessTexture"];
        let read = |t: &serde_json::Value| t.is_object().then(|| middle(t));
        (
            read(pbr),
            read(&m["emissiveTexture"]),
            read(&m["normalTexture"]),
            m,
        )
    };
    let host = "finish a with: material(metallic: 1, roughness: 0.2)\n  finish tag with: material";
    let (mr, light, bump, m) = material(&format!(
        "{host}(metallic: 0, roughness: 0.6, emission: (1, 0, 0), emission_strength: 4, \
         normal: texture(pattern: checker, scale: 9, colours: [(0, 0, 0), (1, 1, 1)]))"
    ));
    // roughness in G and metal in B: the host at the border, the decal in the middle
    assert_eq!(mr, Some(([0, 51, 255], [0, 153, 0])));
    assert_eq!(light, Some(([0, 0, 0], [255, 0, 0])));
    let strength = &m["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"];
    assert_eq!(strength, 4.0);
    assert_eq!(bump.expect("a bump").0, [128, 128, 255]);
    let (mr, light, bump, _) = material(&format!("{host}(metallic: 1, roughness: 0.2)"));
    assert_eq!((mr, light, bump), (None, None, None));
}

/// A face whose colour is a texture keeps it round a decal (AF-391). The raster of the footprint
/// alone made the rest of the face white.
#[test]
fn a_decal_keeps_the_pattern_of_its_face() {
    let tones = "colours: [(0.02, 0.1, 0.4), (0.24, 0.07, 0.02)]";
    for (name, host) in [
        (
            "solid",
            format!("texture(pattern: noise, pitch: 0.05, {tones})"),
        ),
        (
            "chart",
            format!("texture(pattern: checker, scale: 9, {tones}) uv: chart"),
        ),
        (
            "mixed",
            "material(base_colour: mix((0.02, 0.1, 0.4), (0.24, 0.07, 0.02), \
             mask: texture(pattern: noise, pitch: 0.05, range: (0, 1))))"
                .into(),
        ),
    ] {
        let src = format!(
            "im = shape {{\n  part drum = cyl(0.1, 0.26)\n  surface wall = cylindrical on drum\n  \
             surface label = quad(0.08, 0.08) on wall @ (75%, 50%)\n  finish wall with: {host}\n  \
             finish label with: material(base_colour: (0.8, 0.5, 0.01))\n}}\n"
        );
        let (r, file) = export_with(&format!("decal_on_{name}"), &[], &src, &[], None);
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        let file = file.unwrap();
        let (doc, bin) = glb_json(&file);
        let mut label = 0;
        for img in doc["images"].as_array().unwrap() {
            let view = &doc["bufferViews"][img["bufferView"].as_u64().unwrap() as usize];
            let at = bin + view["byteOffset"].as_u64().unwrap_or(0) as usize;
            let len = view["byteLength"].as_u64().unwrap() as usize;
            let img = aitna_core::png::decode_rgb8(&file[at..at + len]).unwrap();
            for p in img.rgb.chunks(3) {
                assert!(p[2] < 200, "{name}: a texel of no tone, {p:?}");
                label += usize::from(p[0] > 220 && p[1] > 170 && p[2] < 40);
            }
        }
        assert!(label > 1000, "{name}: {label} texels of the decal");
    }
}

/// The colours of the raster of a decal that `finish` makes, the border first.
fn decal_tones(name: &str, finish: &str) -> Vec<[u8; 3]> {
    let (ok, stderr, file) = export_source(name, &finished(finish), &[]);
    assert!(ok, "{stderr}");
    let file = file.unwrap();
    let (doc, bin) = glb_json(&file);
    let view = doc["images"][0]["bufferView"].as_u64().unwrap() as usize;
    let at = bin + doc["bufferViews"][view]["byteOffset"].as_u64().unwrap_or(0) as usize;
    let len = doc["bufferViews"][view]["byteLength"].as_u64().unwrap() as usize;
    let img = aitna_core::png::decode_rgb8(&file[at..at + len]).unwrap();
    let mut tones: Vec<[u8; 3]> = Vec::new();
    for p in img.rgb.chunks(3) {
        if !tones.iter().any(|t| t[..] == *p) {
            tones.push([p[0], p[1], p[2]]);
        }
    }
    tones
}

/// `alpha:` says how much of the host a decal covers (AF-460), and a composed colour is the colour
/// of a decal (AF-461).
#[test]
fn a_decal_has_its_own_alpha_and_its_composed_colour() {
    let with = |args: &str| {
        let host = "finish a with: material(base_colour: (0, 1, 0), roughness: 0.5)";
        let name = format!("tones{}", args.len());
        decal_tones(
            &name,
            &format!("{host}\n  finish tag with: material({args}, roughness: 0.5)"),
        )
    };
    let (ok, stderr, file) = export_source(
        "clear",
        &finished("finish a with: material(roughness: 0.5)\n  finish tag with: material(alpha: 0)"),
        &[],
    );
    assert!(ok, "{stderr}");
    assert!(
        glb_json(&file.unwrap()).0["images"].is_null(),
        "a clear decal has a raster"
    );
    let half = with("base_colour: (1, 0, 0), alpha: 0.5");
    assert!(
        half.contains(&[188, 188, 0]) && !half.contains(&[255, 0, 0]),
        "{half:?}"
    );
    let mask = "texture(pattern: checker, scale: 9, range: (0, 1))";
    let mixed = with(&format!(
        "base_colour: mix((1, 0, 0), (0, 0, 1), mask: {mask})"
    ));
    assert!(
        mixed.contains(&[255, 0, 0]) && mixed.contains(&[0, 0, 255]),
        "{mixed:?}"
    );
    assert!(!mixed.contains(&[255, 255, 255]), "{mixed:?}");
}

/// One texture with a `frame:` is the mask of the paint and the `alpha:` of the mark, on a part that is
/// moved and turned (AF-462). The mark covers the whole top. Where the paint wears to red the mark is
/// gone, so no blue paint shows on the top.
#[test]
fn a_mark_wears_where_the_paint_wears() {
    let tones = |name: &str, frame: &str| {
        let src = format!(
            "wear = shape {{\n  let grain = frame(origin: (0.2, 0.1, 0), normal: (0.3, 0.2, 1))\n  \
             let worn: Texture = smoothstep(pattern(noise, pitch: 0.2{frame}), 0.5, 0.501)\n  \
             part a = box((-1, -0.7, 0), (1, 0.7, 0.001)) |> rotz(0.05◌) |> move((0.5, 0.2, 0.1))\n  \
             surface tag = quad(2, 1.4) on (planar(normal: (0, 0, 1)) on a) @ center\n  \
             finish a with: material(base_colour: mix((0, 0, 1), (1, 0, 0), \
             mask: smoothstep(pattern(noise, pitch: 0.2, frame: grain), 0.5, 0.501)), roughness: 0.5)\n  \
             finish tag with: material(base_colour: (0, 1, 0), alpha: 1 - worn, roughness: 0.5)\n}}\n"
        );
        let (ok, stderr, file) = export_source(name, &src, &[]);
        assert!(ok, "{stderr}");
        let file = file.unwrap();
        let (doc, bin) = glb_json(&file);
        let mut n = [0usize; 3];
        // the raster of the slot with the mark is the one with green in it
        for image in doc["images"].as_array().unwrap() {
            let view = image["bufferView"].as_u64().unwrap() as usize;
            let at = bin + doc["bufferViews"][view]["byteOffset"].as_u64().unwrap_or(0) as usize;
            let len = doc["bufferViews"][view]["byteLength"].as_u64().unwrap() as usize;
            let img = aitna_core::png::decode_rgb8(&file[at..at + len]).unwrap();
            let count = |c: [u8; 3]| img.rgb.chunks(3).filter(|p| **p == c).count();
            let own = [count([255, 0, 0]), count([0, 255, 0]), count([0, 0, 255])];
            if own[1] > n[1] {
                n = own;
            }
        }
        n
    };
    let [red, green, blue] = tones("wears", ", frame: grain");
    assert!(red > 1000 && green > 1000, "{red} {green} {blue}");
    assert!(
        blue * 50 < red.min(green),
        "the paint shows below the mark: {red} {green} {blue}"
    );
    // a pattern with no frame reads the mark, and then the two do not agree
    let [red, green, blue] = tones("apart", "");
    assert!(blue * 10 > red.min(green), "{red} {green} {blue}");
}

/// A Texture for `alpha:` is for a mark, and a part refuses it.
#[test]
fn a_part_takes_no_texture_for_alpha() {
    let src = "a = shape {\n  part p = cube(1)\n  \
               finish p with: material(alpha: pattern(noise, scale: 4))\n}\n";
    let (ok, stderr, _) = export_source("alpha", src, &[]);
    assert!(!ok && stderr.contains("wears a MARK away"), "{stderr}");
}

/// Are two documents equal, but for the last digits of their numbers?
fn near(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value::{Array, Object};
    match (a, b) {
        (Array(a), Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(a, b)),
        (Object(a), Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| near(v, w)))
        }
        _ => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-5,
            _ => a == b,
        },
    }
}

/// A selector of a round wall with no `axis:` has the axis of its host, also when the host is turned
/// in its part (AF-483). So the file is the one of the selector that states the axis.
#[test]
fn the_wall_of_a_turned_part_has_its_own_axis() {
    let export = |name: &str, part: &str, wall: &str, mark: bool| {
        let paint = "material(base_colour: (0.8, 0.1, 0.1), roughness: 0.4)";
        let paints = if mark {
            format!("surface m = quad(0.2, 0.1) on ({wall} on p) @ (75%, 50%)\n  finish m with: {paint}")
        } else {
            format!("finish ({wall} on p) with: {paint}")
        };
        let src = format!(
            "a = shape {{\n  part p = {part}\n  finish p with: material(roughness: 0.7)\n  {paints}\n}}\n"
        );
        let (ok, stderr, file) = export_source(name, &src, &[]);
        assert!(ok, "{part}: {stderr}");
        file.unwrap()
    };
    let y = "axis: (0, -1, 0)"; // where the turn puts +Z
    for (k, (part, head, args, marks)) in [
        (
            "cyl(0.16, 0.4) |> rotx(0.25◌) |> move((0.1, 0.2, 0.3))",
            "cylindrical",
            "",
            true,
        ),
        (
            "cyl(0.16, 0.4) |> bevel(0.01) |> rotx(0.25◌)",
            "cylindrical",
            "",
            false,
        ),
        ("cone(0.2, 0.4) |> rotx(0.25◌)", "conical", "", false),
        (
            "cube(0.5) ∖ (cyl(0.1, 1) |> rotx(0.25◌))",
            "cylindrical",
            "facing: inward",
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        for mark in [false, true].into_iter().filter(|m| !m || marks) {
            let own = export(
                &format!("own{k}{mark}"),
                part,
                &format!("{head}({args})"),
                mark,
            );
            let sep = if args.is_empty() { "" } else { ", " };
            let said = format!("{head}({args}{sep}{y})");
            let want = export(&format!("said{k}{mark}"), part, &said, mark);
            // the turn leaves 6e-17 on the axis, and the UV of a mark reads the axis
            let (a, b) = (glb_json(&own).0, glb_json(&want).0);
            assert!(
                if mark { near(&a, &b) } else { own == want },
                "{part}, a mark: {mark}"
            );
            // the wall has another material than the caps
            assert_eq!(
                a["meshes"][0]["primitives"].as_array().unwrap().len(),
                2,
                "{part}"
            );
        }
    }
}

/// A layout with `count: 0` makes no copy on a face: no mark, no relief and no part (AF-459).
#[test]
fn a_layout_of_no_copies_makes_nothing_on_a_face() {
    for (k, layout) in [
        "linear(count: 0, offset: 0.1)",
        "ring(count: 0, radius: 0.1)",
        "radial(count: 0)",
        "grid(0, 2)",
        "grid(2, 0)",
    ]
    .into_iter()
    .enumerate()
    {
        for (j, uses) in [
            "surface z = LAYOUT on top of { quad(0.6, 0.6) }\n  finish z with: material(roughness: 0.5)",
            "surface z = LAYOUT on top of { quad(0.6, 0.6) }\n  emboss z depth: 0.02",
            "part z = LAYOUT on top of { cube(0.1) }",
        ]
        .into_iter()
        .enumerate()
        {
            let src = finished(&uses.replace("LAYOUT", layout));
            let (ok, stderr, file) = export_source(&format!("none{k}_{j}"), &src, &[]);
            assert!(ok, "{layout}: {stderr}");
            let (doc, _) = glb_json(&file.unwrap());
            assert!(doc["images"].is_null(), "{layout}: a raster");
            assert_eq!(doc["meshes"].as_array().unwrap().len(), 1, "{layout}");
            let max = &doc["accessors"][0]["max"];
            assert_eq!(max, &serde_json::json!([1.0, 1.0, 1.0]), "{layout}: {max}");
        }
    }
}

/// A decal rides a part whose size moves, and no material moves with it.
#[test]
fn a_decal_on_a_part_that_grows_is_no_moving_material() {
    let grows = |mark: &str| {
        let src = format!(
            "im = shape {{\n  param t: ratio in 0..1 = 0\n  \
             part a = box((-0.2, -0.2, 0), (0.2 + 0.4 * t, 0.2, 0.1))\n  \
             surface m = {mark} on (planar(normal: (0, 0, 1)) on a) @ (50%, 50%)\n  \
             finish m with: material(base_colour: (0.8, 0.02, 0.02))\n  animate t loop period: 2\n}}\n"
        );
        let (ok, stderr, file) = export_source("grows", &src, &[]);
        assert!(ok, "{stderr}");
        (stderr, glb_json(&file.unwrap()).0)
    };
    let (stderr, doc) = grows("(disc(0.08) ∖ disc(0.04))");
    assert!(!stderr.contains("W-ANIM-MATERIAL"), "{stderr}");
    let part = &doc["meshes"][0]["primitives"];
    let all = part.as_array().unwrap();
    assert!(
        all.iter()
            .all(|p| p["targets"].as_array().is_some_and(|t| t.len() == 1)),
        "{part}"
    );
    // a mark with its own moving size is another picture
    assert!(grows("disc(0.08 + 0.05 * t)").0.contains("W-ANIM-MATERIAL"));
}

/// A host whose composed colour has one value is a plain colour, so a mark on it needs no atlas.
#[test]
fn a_constant_host_of_a_decal_stays_small() {
    let glb = |colour: &str| {
        let src = finished(&format!(
            "finish a with: material(base_colour: {colour}, roughness: 0.4)\n  \
             finish tag with: material(base_colour: (0.8, 0.5, 0.01))"
        ));
        let (ok, stderr, file) = export_source("constant_host", &src, &[]);
        assert!(ok, "{stderr}");
        file.unwrap()
    };
    let plain = glb("(0.2, 0.4, 0.2)");
    let tree = glb("mix((0.2, 0.4, 0.2), (1, 0, 0), mask: 0 * pattern(noise, pitch: 0.01))");
    let images = |file: &[u8]| {
        let (doc, bin) = glb_json(file);
        let views = doc["images"].as_array().unwrap().iter();
        let at = |i: &serde_json::Value| {
            let v = &doc["bufferViews"][i["bufferView"].as_u64().unwrap() as usize];
            let from = bin + v["byteOffset"].as_u64().unwrap_or(0) as usize;
            file[from..from + v["byteLength"].as_u64().unwrap() as usize].to_vec()
        };
        views.map(at).collect::<Vec<_>>()
    };
    assert!(images(&plain) == images(&tree), "the same rasters");
}

/// The label of a drum is on the front of its wall alone. A UV that jumped at a quarter turn gave
/// a stripe of the label down each side.
#[test]
fn a_label_on_a_drum_leaves_no_stripe() {
    let glb = output("drum-label");
    let source = asset("reactor_drum_label.aitna");
    let r = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .args([&source, Path::new("-o"), &glb])
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let file = std::fs::read(&glb).unwrap();
    let (doc, bin) = glb_json(&file);
    let num = |v: &serde_json::Value| v.as_u64().unwrap_or(0) as usize;
    let read = |accessor: &serde_json::Value, wide: usize, i: usize| -> Vec<f64> {
        let a = &doc["accessors"][num(accessor)];
        let view = &doc["bufferViews"][num(&a["bufferView"])];
        let step = view.get("byteStride").map_or(4 * wide, num);
        let at = bin + num(&view["byteOffset"]) + num(&a["byteOffset"]) + i * step;
        let word = |k: usize| file[at + 4 * k..at + 4 * k + 4].try_into().unwrap();
        (0..wide)
            .map(|k| f64::from(f32::from_le_bytes(word(k))))
            .collect()
    };
    let index = |accessor: &serde_json::Value, i: usize| {
        let a = &doc["accessors"][num(accessor)];
        let at = bin + num(&doc["bufferViews"][num(&a["bufferView"])]["byteOffset"]);
        let at = at + num(&a["byteOffset"]);
        match num(&a["componentType"]) {
            5123 => {
                u16::from_le_bytes(file[at + 2 * i..at + 2 * i + 2].try_into().unwrap()) as usize
            }
            _ => u32::from_le_bytes(file[at + 4 * i..at + 4 * i + 4].try_into().unwrap()) as usize,
        }
    };
    let (mut on, mut off) = (0, 0);
    for p in doc["meshes"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|m| m["primitives"].as_array().unwrap())
    {
        let base =
            &doc["materials"][num(&p["material"])]["pbrMetallicRoughness"]["baseColorTexture"];
        if base.is_null() {
            continue;
        }
        let image = &doc["images"][num(&doc["textures"][num(&base["index"])]["source"])];
        let view = &doc["bufferViews"][num(&image["bufferView"])];
        let at = bin + num(&view["byteOffset"]);
        let img = aitna_core::png::decode_rgb8(&file[at..at + num(&view["byteLength"])]).unwrap();
        for t in 0..num(&doc["accessors"][num(&p["indices"])]["count"]) / 3 {
            let c = [0, 1, 2].map(|k| {
                let i = index(&p["indices"], 3 * t + k);
                let uv = read(&p["attributes"]["TEXCOORD_0"], 2, i);
                (read(&p["attributes"]["POSITION"], 3, i), uv)
            });
            for (a, b) in [
                (0.33, 0.33),
                (0.1, 0.1),
                (0.8, 0.1),
                (0.1, 0.8),
                (0.45, 0.45),
            ] {
                let w = [a, b, 1.0 - a - b];
                let mix = |f: &dyn Fn(usize) -> f64| (0..3).map(|k| w[k] * f(k)).sum::<f64>();
                let pos = [0, 1, 2].map(|n| mix(&|k| c[k].0[n]));
                if pos[0].hypot(pos[2]) < 0.4 {
                    continue; // a cap
                }
                // a facet with a jump in it shows a small mip, which is the mean of the label
                let spread = |n: usize| {
                    let of = |k: usize| c[k].1[n];
                    of(0).max(of(1)).max(of(2)) - of(0).min(of(1)).min(of(2))
                };
                assert!(spread(0) < 0.3, "a facet has {} of the raster", spread(0));
                let uv = [0, 1].map(|n| mix(&|k| c[k].1[n]).clamp(0.0, 0.999_999));
                let (x, y) = (
                    (uv[0] * f64::from(img.w)) as u32,
                    (uv[1] * f64::from(img.h)) as u32,
                );
                let red = img.rgb[((y * img.w + x) * 3) as usize];
                // the label is at angle 0, 0.8 rad to each side
                let far = pos[2].atan2(pos[0]).abs();
                if red > 230 {
                    on += 1;
                    assert!(far < 0.82, "the label at {far} rad from its centre");
                } else {
                    off += 1;
                }
            }
        }
    }
    assert!(
        on > 5 && off > 5,
        "{on} samples of the label, {off} of the drum"
    );
}

/// The default raster grows for a fine pattern, up to a limit, and a raster that is too
/// coarse is a warning. `--texel-size` states the detail as a length.
#[test]
fn a_texel_length_sets_the_raster_from_the_size_of_the_part() {
    let dir = std::env::temp_dir().join(format!("aitna-cli-{}-texel", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("plate.aitna");
    std::fs::write(
        &source,
        "let grain: Texture = 0.5 * (pattern(wave, pitch: 0.002) + pattern(wave, pitch: 0.0027183))
         let steel: Material = material(metallic: 1, roughness: 0.2 + 0.2 * grain)
         plate = shape {
           part body = cube((0.4, 0.3, 0.01))
           finish body with: steel
         }",
    )
    .unwrap();
    let export = |args: &[&str]| {
        let proc = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["export", "glb"])
            .arg(&source)
            .arg("-o")
            .arg(dir.join("plate.glb"))
            .arg("--json")
            .args(args)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&proc.stderr).into_owned();
        (
            proc.status.success(),
            serde_json::from_slice(&proc.stdout).unwrap_or_default(),
            err,
        )
    };
    let atlas = |r: &serde_json::Value| r["texture_bake"]["atlases"][0].clone();

    let held = |r: &serde_json::Value| atlas(r)["density_held"].as_f64().unwrap();
    let text = std::fs::read_to_string(&source).unwrap();
    let (ok, plain, err) = export(&[]);
    assert!(ok, "{err}");
    // The grain is fine and has little contrast, so nobody sees what 1024 px lose.
    let budget = |r: &serde_json::Value| r["texture_bake"]["budget"].clone();
    assert!(
        atlas(&plain)["size"] == 1024 && held(&plain) < 0.25,
        "{plain}"
    );
    assert!(atlas(&plain)["loss"].as_f64() <= budget(&plain)["loss_limit"].as_f64());
    assert!(!err.contains("W-TEX-DENSITY"), "{err}");
    // Two equal materials share one raster. Each one has the loss of it, and no warning.
    let two = text.replace("let steel:", "let iron: Material = STEEL\n let steel:");
    let steel = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("let steel: Material = "));
    let two = two.replace("STEEL", steel.unwrap()).replacen(
        "finish body with: steel",
        "part copy = cube((0.4, 0.3, 0.01)) |> move((1, 0, 0))
           finish body with: steel
           finish copy with: iron",
        1,
    );
    std::fs::write(&source, two).unwrap();
    let (ok, copies, err) = export(&[]);
    assert!(ok && !err.contains("W-TEX-DENSITY"), "{err}");
    let rows = copies["texture_bake"]["atlases"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{copies}");
    assert!(rows.iter().all(|r| r["loss"].is_number()), "{copies}");
    // A noise with contrast on 12 plates: no raster holds it, and the export says it.
    let plates: String = (0..12)
        .map(|i| {
            let z = 0.02 * f64::from(i);
            format!(
                "  part p{i} = cube((0.4, 0.4, 0.002)) |> move((0, 0, {z}))\n  finish p{i} with: m\n"
            )
        })
        .collect();
    let noise = "texture(pattern: noise, pitch: 0.0006, colours: [(0, 0, 0), (1, 1, 1)])";
    std::fs::write(
        &source,
        format!("let m: Material = material(base_colour: {noise})\nplate = shape {{\n{plates}}}\n"),
    )
    .unwrap();
    let (ok, lost, err) = export(&[]);
    assert!(ok && err.contains("W-TEX-DENSITY"), "{err}");
    let spent = budget(&lost);
    assert!(spent["memory"].as_u64() <= spent["memory_limit"].as_u64());
    assert!(spent["file_estimate"].as_u64() <= spent["file_limit"].as_u64());
    // `--max-texture-size` is a limit: the rule still chooses, and a material that
    // needs less keeps less
    let (ok, small, err) = export(&["--max-texture-size", "512"]);
    assert!(ok, "{err}");
    assert_eq!(
        (
            atlas(&small)["size"].as_u64(),
            budget(&small)["side_limit"].as_u64()
        ),
        (Some(512), Some(512))
    );
    let coarse = "texture(pattern: noise, pitch: 0.4, colours: [(0.4, 0.4, 0.4), (0.5, 0.5, 0.5)])";
    std::fs::write(
        &source,
        format!(
            "let m: Material = material(base_colour: {coarse})\nplate = shape {{\n{plates}}}\n"
        ),
    )
    .unwrap();
    let (ok, plain, err) = export(&["--max-texture-size", "4096"]);
    assert!(
        ok && atlas(&plain)["size"].as_u64() <= Some(1024),
        "{plain} {err}"
    );
    std::fs::write(&source, &text).unwrap();
    // AF-294: a coarse raster of a small limit is not silent, and the advice removes the
    // warning (below)
    let (ok, _, err) = export(&["--max-texture-size", "512"]);
    assert!(ok, "{err}");
    assert!(
        err.contains("W-TEX-DENSITY") && err.contains("--texel-size"),
        "{err}"
    );

    let (ok, fine, err) = export(&["--texel-size", "0.5mm"]);
    assert!(ok, "{err}");
    assert_eq!(atlas(&fine)["density_held"], 1.0);
    assert!(atlas(&fine)["rows"].as_u64() < atlas(&fine)["size"].as_u64());
    assert!(
        !err.contains("limit") && !err.contains("W-TEX-DENSITY"),
        "{err}"
    );

    // A long bar with a finer grain asks for more than the largest raster has.
    std::fs::write(
        &source,
        text.replace("0.3, 0.01", "0.02, 0.01")
            .replace("0.002)", "0.0003)"),
    )
    .unwrap();
    let (ok, capped, err) = export(&["--texel-size", "0.02mm"]);
    assert!(ok, "{err}");
    assert!(atlas(&capped)["density_held"].as_f64().unwrap() < 0.9);
    assert!(
        err.contains("the raster is at its limit of 4096 px"),
        "{err}"
    );

    for bad in [
        &["--texel-size", "0.5"][..],
        &["--texel-size", "1mm", "--texture-size", "512"],
    ] {
        let (ok, _, err) = export(bad);
        assert!(!ok && err.contains("--texel-size"), "{err}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// `--texture-memory` is for all pictures of the file. A pattern that repeats along a surface keeps its
/// size, and the solid patterns share the rest.
#[test]
fn the_texture_memory_counts_each_picture_of_the_file() {
    let dir = std::env::temp_dir().join(format!("aitna-cli-{}-memory", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("three.aitna");
    std::fs::write(
        &source,
        "let fine: Material = material(base_colour: texture(pattern: checker, pitch: 0.011, colours: [(0, 0, 0), (1, 1, 1)]))
         let mild: Material = material(roughness: 0.3 + 0.4 * pattern(noise, pitch: 0.05))
         let cloth: Material = material(base_colour: 0.5 * pattern(noise, scale: 30))
         three = shape {
           part a = cube((1, 1, 0.02))
           part b = cube((1, 1, 0.02)) |> move((0, 0, 0.2))
           part c = cyl(0.3, 0.8) |> move((1, 0, 0))
           finish a with: fine
           finish b with: mild
           finish (cylindrical on c) with: cloth uv: chart
         }",
    )
    .unwrap();
    let glb = dir.join("three.glb");
    let export = |memory: &str| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_aitna"));
        let out = command
            .args(["export", "glb"])
            .arg(&source)
            .arg("-o")
            .arg(&glb)
            .args(["--texture-memory", memory])
            .output()
            .unwrap();
        assert!(out.status.success());
        let buf = std::fs::read(&glb).unwrap();
        let (doc, bin) = glb_json(&buf);
        let side = |at: usize| u64::from(u32::from_be_bytes(buf[at..at + 4].try_into().unwrap()));
        let bytes = |image: &serde_json::Value| {
            let view = &doc["bufferViews"][image["bufferView"].as_u64().unwrap() as usize];
            let at = bin + view["byteOffset"].as_u64().unwrap_or(0) as usize;
            side(at + 16) * side(at + 20) * 16 / 3
        };
        let images = doc["images"].as_array().unwrap();
        (
            images.iter().map(bytes).sum::<u64>(),
            String::from_utf8(out.stdout).unwrap(),
        )
    };
    for mb in [32, 16, 8] {
        let (all, said) = export(&format!("{mb}MB"));
        assert!(all <= mb << 20, "{mb} MB: {all} bytes\n{said}");
        assert!(said.contains("are images and repeating patterns"), "{said}");
    }
    // the cloth alone needs more than this
    let (all, said) = export("1MB");
    assert!(all > 1 << 20 && said.contains("alone need more"), "{said}");
    // also with no solid pattern in the model
    let text = std::fs::read_to_string(&source).unwrap();
    std::fs::write(
        &source,
        text.replace("finish a with: fine", "")
            .replace("finish b with: mild", ""),
    )
    .unwrap();
    let (all, said) = export("1MB");
    assert!(all > 1 << 20 && said.contains("alone need more"), "{said}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// `--texture-size` is exact, for all materials or for one, and the choices that fight it are errors.
#[test]
fn a_stated_texture_size_is_the_size_of_the_picture() {
    let dir = std::env::temp_dir().join(format!("aitna-cli-{}-exact", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("two.aitna");
    let noise =
        |pitch: &str| format!("material(base_colour: 0.5 * pattern(noise, pitch: {pitch}))");
    std::fs::write(
        &source,
        format!(
            "let fine: Material = {}
             let coarse: Material = {}
             let gold: Material = material(base_colour: (0.9, 0.7, 0.2))
             two = shape {{
               part a = cube((0.2, 0.2, 0.02))
               part b = cube((0.2, 0.2, 0.02)) |> move((0, 0, 0.1))
               part c = cube((0.2, 0.2, 0.02)) |> move((0, 0, 0.2))
               finish a with: fine
               finish b with: coarse
               finish c with: gold
             }}",
            noise("0.01"),
            noise("0.1")
        ),
    )
    .unwrap();
    let glb = dir.join("two.glb");
    let export = |args: &[&str]| {
        let _ = std::fs::remove_file(&glb);
        let mut command = Command::new(env!("CARGO_BIN_EXE_aitna"));
        let out = command
            .args(["export", "glb"])
            .arg(&source)
            .arg("-o")
            .arg(&glb)
            .args(args)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    // the width of the picture of each material that has one
    let widths = |args: &[&str]| -> Vec<(String, u32)> {
        let (ok, err) = export(args);
        assert!(ok, "{args:?}: {err}");
        let buf = std::fs::read(&glb).unwrap();
        let (doc, bin) = glb_json(&buf);
        let picture = |m: &serde_json::Value| {
            let texture = m["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64()?;
            let image = doc["textures"][texture as usize]["source"].as_u64()? as usize;
            let view = doc["images"][image]["bufferView"].as_u64()? as usize;
            let at = bin + doc["bufferViews"][view]["byteOffset"].as_u64().unwrap_or(0) as usize;
            let width = u32::from_be_bytes(buf[at + 16..at + 20].try_into().unwrap());
            Some((m["name"].as_str()?.to_string(), width))
        };
        doc["materials"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(picture)
            .collect()
    };
    let is =
        |fine: u32, coarse: u32| vec![("fine".to_string(), fine), ("coarse".to_string(), coarse)];
    assert_eq!(
        widths(&["--texture-size", "512", "--merge", "none"]),
        is(512, 512)
    );
    let both = [
        "--texture-size",
        "512",
        "--texture-size",
        "coarse=2048",
        "--merge",
        "none",
    ];
    assert_eq!(widths(&both), is(512, 2048));
    // one size with a detail, a texel length or a limit for the rest
    for rest in [
        ["--texture-detail", "high"],
        ["--texel-size", "2mm"],
        ["--max-texture-size", "1024"],
    ] {
        let made = widths(&[
            "--texture-size",
            "coarse=512",
            rest[0],
            rest[1],
            "--merge",
            "none",
        ]);
        assert_eq!(made[1].1, 512, "{rest:?}");
        assert_ne!(made[0].1, 512, "{rest:?}");
    }
    // a budget for all: the fine noise is worth more, so the coarse one goes down first
    let memory = |mb: &str| widths(&["--texture-memory", mb, "--merge", "none"]);
    assert_eq!(memory("128MB"), widths(&["--merge", "none"]));
    let small = memory("2MB");
    assert!(
        small[0].1 >= small[1].1 && small[1].1 < memory("128MB")[1].1,
        "{small:?}"
    );
    let (ok, _) = export(&["--texture-memory", "1MB", "--texture-size", "fine=1024"]);
    assert!(ok, "an exact size counts, and stays");
    for (args, says) in [
        (
            &["--texture-size", "corse=512"][..],
            "no material `corse`. The materials with a pattern are `coarse`, `fine`",
        ),
        (&["--texture-size", "gold=512"], "`gold` has no pattern"),
        (&["--texture-size", "=512"], "needs the name of a material"),
        (&["--texture-size", "fine=300"], "8192"),
        (
            &["--texture-size", "512", "--texture-detail", "high"],
            "nothing to choose",
        ),
        (
            &["--texture-size", "512", "--texel-size", "1mm"],
            "Give one of them",
        ),
        (
            &["--texture-size", "fine=2048", "--max-texture-size", "1024"],
            "above --max-texture-size 1024",
        ),
        (&["--texture-memory", "64"], "a number with its unit"),
        (
            &["--texture-memory", "64MB", "--texture-size", "512"],
            "nothing to choose",
        ),
        (
            &["--texel-size", "1mm", "--max-texture-size", "1024"],
            "limits nothing",
        ),
    ] {
        let (ok, err) = export(args);
        assert!(
            !ok && err.contains(says) && !glb.exists(),
            "{args:?}: {err}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// A composed `normal:` is a bump height. Waves whose pitches divide one length share a
/// 1-D strip that holds each line, so the file stays small.
#[test]
fn a_brushed_metal_holds_each_line_in_a_strip() {
    let dir = std::env::temp_dir().join(format!("aitna-cli-{}-brushed", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("plate.aitna");
    let program = |extra: &str| {
        format!(
            "let grain: Texture = 0.5 * (pattern(wave, pitch: 0.2 / 953) + pattern(wave, pitch: 0.2 / 77)){extra}
             plate = shape {{
               part body = cube((0.4, 0.3, 0.01))
               finish body with: material(metallic: 1, roughness: 0.2 + 0.2 * grain, normal: 0.1 * grain)
             }}"
        )
    };
    let export = |text: String| {
        std::fs::write(&source, text).unwrap();
        let out = dir.join("plate.glb");
        let proc = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["export", "glb", "--json", "--merge", "none"])
            .arg(&source)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&proc.stderr).into_owned();
        assert!(proc.status.success(), "{err}");
        let report: serde_json::Value = serde_json::from_slice(&proc.stdout).unwrap();
        let glb = std::fs::read(&out).unwrap();
        let normal = glb_json(&glb).0["materials"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["normalTexture"].is_object());
        assert!(normal, "the bump is in the file");
        (report["texture_bake"].clone(), glb.len(), err)
    };
    let (bake, bytes, err) = export(program(""));
    let sizes: Vec<_> = bake["strips"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["size"].as_u64())
        .collect();
    assert_eq!(
        sizes,
        [Some(4096), Some(4096)],
        "the roughness and the bump: {bake}"
    );
    assert!(bake["atlases"].is_null() && bytes < 300_000, "{bytes}");
    assert!(err.is_empty(), "{err}");
    // a noise in the bump is a field of the 3-D position, so the raster holds it
    let (bake, _, _) = export(program(" + 0.1 * pattern(noise, pitch: 0.05)"));
    assert!(
        bake["strips"].is_null() && bake["atlases"].is_array(),
        "{bake}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// A `break` gives a second file: each piece is a node with a body, and the masses add up.
#[test]
fn a_break_writes_the_pieces_beside_the_model() {
    let dir = std::env::temp_dir().join(format!("aitna-cli-pieces-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let export = |name: &str, brk: &str| {
        let src = dir.join(format!("{name}.aitna"));
        let body =
            "  let oak = material(density: 500)\n  let red = material(base_colour: (1, 0, 0))\n  \
                    param skin: Material in <red, oak> = red\n  part a = cube(1) |> move((3, 0, 0))\n  finish a with: skin inside: oak\n";
        std::fs::write(&src, format!("s = shape {{\n{body}{brk}}}\n")).unwrap();
        let out = dir.join(format!("{name}.glb"));
        let r = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["export", "glb", "--merge", "none"])
            .arg(&src)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        (
            std::fs::read(&out).unwrap(),
            std::fs::read(dir.join(format!("{name}.pieces.glb"))).ok(),
        )
    };
    let (plain, none) = export("plain", "");
    assert!(none.is_none(), "no `break`, no second file");
    let (whole, pieces) = export("broken", "  break a with: fracture(count: 6, seed: 1)\n");
    assert_eq!(
        glb_json(&whole).0["nodes"],
        glb_json(&plain).0["nodes"],
        "the whole model stays as it is"
    );
    let pieces = pieces.expect("the second file");
    let (doc, bin) = glb_json(&pieces);
    let nodes: Vec<&serde_json::Value> = doc["scenes"][0]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| &doc["nodes"][n.as_u64().unwrap() as usize])
        .collect();
    assert_eq!(nodes.len(), 6);
    let (mut total, mut centre) = (0.0, 0.0);
    for n in &nodes {
        let motion = &n["extensions"]["OMI_physics_body"]["motion"];
        let mass = motion["mass"].as_f64().unwrap();
        assert_eq!(n["extras"]["mass"].as_f64(), Some(mass));
        assert!(motion["inertiaDiagonal"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i.as_f64().unwrap() > 0.0));
        total += mass;
        centre += mass * n["translation"][0].as_f64().unwrap();
        let shape = n["extensions"]["OMI_physics_body"]["collider"]["shape"]
            .as_u64()
            .unwrap() as usize;
        let mesh = doc["extensions"]["OMI_physics_shape"]["shapes"][shape]["convex"]["mesh"]
            .as_u64()
            .unwrap() as usize;
        assert!(doc["meshes"][mesh]["primitives"][0]["attributes"]["POSITION"].is_u64());
    }
    assert!((total - 500.0).abs() < 1e-3, "{total} kg");
    assert!(
        (centre / total - 3.0).abs() < 1e-5,
        "the pieces are at their places"
    );
    for v in doc["bufferViews"].as_array().unwrap() {
        let end = v["byteOffset"].as_u64().unwrap() + v["byteLength"].as_u64().unwrap();
        assert!(
            bin + end as usize <= pieces.len(),
            "a view goes past the end of the file"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A param that leaves its domain in motion loses the whole clip. The file would stand still,
/// so the export names the reason and writes nothing.
#[test]
fn a_clip_that_cannot_be_baked_stops_the_export() {
    let chain = |domain: &str| {
        format!(
            "let track: Path = rect(1)
link = shape {{
  param u: ratio {domain}= 0
  part bead = cube(0.05)
  joint run = travel bead to:track -> t = u
}}
belt = shape {{
  param phase: ratio in 0..1 = 0
  part links = map(count: 8) of {{ i: index -> link(u: phase + i / 8) }}
  animate phase loop period: 4
}}"
        )
    };
    let (ok, err, file) = export_source("lost_clip", &chain("in 0..1 "), &[]);
    assert!(!ok && file.is_none(), "{err}");
    assert!(
        err.contains("E-CONSTR: param `u` of shape `link`") && err.contains("no file is written"),
        "{err}"
    );
    let (ok, err, file) = export_source("kept_clip", &chain(""), &[]);
    let (doc, _) = glb_json(&file.expect("a file"));
    let moves = doc["animations"][0]["channels"].as_array().unwrap().len();
    assert!(ok && moves == 16, "{moves} channels: {err}");
}

/// `--clip` takes the name of a DOF, and one that two joints have stops the export.
#[test]
fn a_clip_of_a_dof_that_two_joints_have_stops_the_export() {
    let hub = |name: &str| {
        format!("  part {name} = cube(0.1)\n  joint j_{name} = spin {name} to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> turn: angle in 0..tau\n")
    };
    let one = format!("s = shape {{\n{}}}\n", hub("a"));
    let two = format!("s = shape {{\n{}{}}}\n", hub("a"), hub("b"));
    let (ok, err, file) = export_source("clip_of_two", &two, &["--clip", "idle=turn"]);
    assert!(
        !ok && file.is_none() && err.contains("['j_a', 'j_b']"),
        "{err}"
    );
    for (src, name) in [(&one, "turn"), (&one, "j_a"), (&two, "j_b")] {
        let (ok, err, file) =
            export_source("clip_of_one", src, &["--clip", &format!("idle={name}")]);
        let (doc, _) = glb_json(&file.expect("a file"));
        assert!(
            ok && doc["animations"][0]["name"] == "idle",
            "{name}: {err}"
        );
    }
}

/// The names of the nodes that have the red material.
fn red_parts(doc: &serde_json::Value) -> Vec<String> {
    let red = |m: &serde_json::Value| {
        let c = &doc["materials"][m.as_u64().unwrap() as usize]["pbrMetallicRoughness"];
        c["baseColorFactor"][0] == 1.0 && c["baseColorFactor"][1] == 0.0
    };
    let nodes = doc["nodes"].as_array().unwrap().iter();
    let painted = nodes.filter(|n| {
        let mesh = n["mesh"].as_u64().map(|m| &doc["meshes"][m as usize]);
        mesh.is_some_and(|m| {
            m["primitives"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| red(&p["material"]))
        })
    });
    painted
        .map(|n| n["name"].as_str().unwrap().to_string())
        .collect()
}

/// `finish p.top.lid` paints that part and no other. It painted each part of `p` (AF-427), and
/// `finish q.top` with an array `q` painted nothing.
#[test]
fn a_finish_paints_a_part_of_a_part() {
    let src = |target: &str| {
        format!(
            "red = material(base_colour: (1, 0, 0))
lamp = shape {{
  part lid = cube(0.1)
  part base = cube(0.2) |> move((0, 0, 1))
}}
unit = shape {{
  part body = cube(0.3)
  part top = lamp() |> move((0, 0, 2))
  part row = linear(count: 2, offset: (0, 0, 3)) of {{ lamp() }} |> move((0, 0, 5))
}}
s = shape {{
  part p = unit()
  part q = linear(count: 2, offset: (3, 0, 0)) of {{ unit() }} |> move((9, 0, 0))
  finish {target} with: red
}}"
        )
    };
    for (i, (target, want)) in [
        ("p.top.lid", vec!["p__top__lid"]),
        ("p.top", vec!["p__top__lid", "p__top__base"]),
        ("p.row.lid", vec!["p__row__0__lid", "p__row__1__lid"]),
        ("q.top.lid", vec!["q__0__top__lid", "q__1__top__lid"]),
        (
            "q.top",
            vec![
                "q__0__top__lid",
                "q__0__top__base",
                "q__1__top__lid",
                "q__1__top__base",
            ],
        ),
        ("q.body", vec!["q__0__body", "q__1__body"]),
    ]
    .into_iter()
    .enumerate()
    {
        let (ok, err, file) = export_source(&format!("nested_{i}"), &src(target), &["--force"]);
        assert!(ok, "{target}: {err}");
        assert_eq!(red_parts(&glb_json(&file.unwrap()).0), want, "{target}");
    }
}

/// A file with a value that is no number is never written, whatever made the value. The last case
/// has no expression that the build refuses: only the guard at the end of the export sees it.
#[test]
fn a_value_that_is_no_number_is_never_written() {
    let big = format!("1{}", "0".repeat(39)); // more than a 32-bit float holds
    let paint = |n: &str| {
        format!("part a = cube(1)\n  finish a with: material(base_colour: (0, 0, 0), emission: (1, 1, 1), emission_strength: {n})")
    };
    for (i, (body, want)) in [
        ("part a = cube(acos(x))".to_string(), "math domain error"),
        (format!("part a = cube({big})"), "too large for a file"),
        (
            format!("part a = cube(1) |> move(({big}, 0, 0))"),
            "too large for a file",
        ),
        (
            paint(&big),
            "too large for a 32-bit float (file.materials[1]",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let src = format!("s = shape {{\n  param x: distance = 2\n  {body}\n}}");
        for more in [&["--force"][..], &["--force", "--allow-partial"]] {
            let (ok, err, file) = export_source(&format!("no_number_{i}"), &src, more);
            assert!(!ok && file.is_none(), "{body}: {err}");
            assert!(err.contains(want), "{body}: {err}");
        }
    }
    let src = format!("s = shape {{\n  {}\n}}", paint("3"));
    assert!(export_source("numbers", &src, &["--force"]).0);
}

/// `--merge` has three levels, and `parts` is the default. The pieces of a `break` never merge.
#[test]
fn the_merge_is_on_by_default_and_each_level_says_what_it_did() {
    let dir = std::env::temp_dir().join(format!("aitna-cli-merge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("fence.aitna");
    let program = "
let red: Material = material(base_colour: (1, 0, 0), density: 500)
slat = shape {
  part board = cube((0.1, 0.02, 1))
  finish board with: red
}
fence = shape {
  part row = linear(count: 3, offset: (0.2, 0, 0)) of { slat() }
  part rail = box((-1, 0.02, 0), (1, 0.05, 0.1))
  part gate = cube(0.3) |> move((3, 0, 0))
  finish rail with: material(name: \"Rail\", base_colour: (1, 0, 0), density: 500)
  finish gate with: red inside: red
  param q: angle in 0..1 = 0
  joint open = hinge gate to: (axis(segment((3, 0, 0), (3, 0, 1)))) -> a = q
  animate q pingpong period: 2
  break gate with: fracture(count: 4, seed: 1)
}
";
    std::fs::write(&src, program).unwrap();
    let run = |flags: &[&str]| {
        let out = dir.join("fence.glb");
        let r = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["export", "glb", "--clip", "swing=q"])
            .arg(&src)
            .arg("-o")
            .arg(&out)
            .args(flags)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&[r.stdout, r.stderr].concat()).into_owned();
        assert!(r.status.success(), "{said}");
        let glb = std::fs::read(&out).unwrap();
        let pieces = std::fs::read(dir.join("fence.pieces.glb")).unwrap();
        (glb, pieces, said)
    };
    let names = |glb: &[u8]| -> Vec<String> {
        let doc = glb_json(glb).0;
        assert_eq!(doc["animations"][0]["name"], "swing");
        let nodes = doc["nodes"].as_array().unwrap().iter();
        nodes
            .map(|n| n["name"].as_str().unwrap().to_string())
            .collect()
    };
    let (none, pieces, said) = run(&["--merge", "none"]);
    assert_eq!(
        names(&none),
        [
            "open",
            "row__0__board",
            "row__1__board",
            "row__2__board",
            "rail",
            "gate"
        ]
    );
    assert!(!said.contains("merged"), "{said}");
    let (default, also_pieces, said) = run(&[]);
    assert_eq!(names(&default), ["open", "rail", "gate", "row__board"]);
    assert!(said.contains("merged 5 draws to 3"), "{said}");
    assert!(pieces == also_pieces && default == run(&["--merge=parts"]).0);
    let (all, _, _) = run(&["--merge", "all"]);
    assert_eq!(names(&all), ["open", "gate", "merged"]);

    let (_, _, json) = run(&["--json"]);
    let review: serde_json::Value = serde_json::from_str(json.lines().next().unwrap()).unwrap();
    assert_eq!(review["merge"]["level"], "parts");
    assert_eq!(review["merge"]["draws"], serde_json::json!([5, 3]));

    let bad = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb", "--merge", "some"])
        .arg(&src)
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("parts, all, or none"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_decal_is_in_the_picture_or_a_mesh_of_its_own() {
    let dir = std::env::temp_dir().join(format!("aitna-cli-decals-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("sign.aitna");
    let program = "
sign = shape {
  part board = box((-0.5, 0, 0), (0.5, 0.02, 0.4))
  surface front = planar(normal: (0, 1, 0)) on board
  surface badge = quad(0.2, 0.1) on front @ (30%, 50%)
  surface dot = disc(0.02) on front @ (30%, 50%)
  finish board with: material(base_colour: (0.5, 0.5, 0.5))
  finish badge with: material(name: \"Paint\", base_colour: (0.8, 0.02, 0.02), metallic: 1, roughness: 0.2)
  finish dot with: material(base_colour: (1, 1, 1))
}
";
    std::fs::write(&src, program).unwrap();
    let run = |flags: &[&str]| {
        let out = dir.join("sign.glb");
        let r = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["export", "glb"])
            .arg(&src)
            .arg("-o")
            .arg(&out)
            .args(flags)
            .output()
            .unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        let glb = std::fs::read(&out).unwrap();
        (glb, String::from_utf8_lossy(&r.stdout).into_owned())
    };
    let (default, _) = run(&[]);
    assert!(default == run(&["--decals", "baked"]).0);
    let doc = glb_json(&default).0;
    assert_eq!(doc["nodes"].as_array().unwrap().len(), 1);
    assert!(doc["images"].is_array());

    let (layers, said) = run(&["--decals=layers", "--json"]);
    let review: serde_json::Value = serde_json::from_str(said.lines().next().unwrap()).unwrap();
    assert_eq!(
        review["decals"],
        serde_json::json!({ "mode": "layers", "marks": 2 })
    );
    let doc = glb_json(&layers).0;
    assert!(
        doc["images"].is_null(),
        "a plain rectangle and a disc need no picture"
    );
    let nodes = doc["nodes"].as_array().unwrap();
    let names: Vec<&str> = nodes.iter().map(|n| n["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["board", "board__badge", "board__dot"]);
    assert_eq!(nodes[0]["children"], serde_json::json!([1, 2]));
    let drawn = |i: usize| {
        let mesh = nodes[i]["mesh"].as_u64().unwrap() as usize;
        let p = &doc["meshes"][mesh]["primitives"][0];
        let at = |v: &serde_json::Value| v.as_u64().unwrap() as usize;
        (
            doc["materials"][at(&p["material"])].clone(),
            doc["accessors"][at(&p["attributes"]["POSITION"])].clone(),
        )
    };
    let (paint, _) = drawn(1);
    assert_eq!(paint["name"], "badge");
    assert_eq!(
        paint["pbrMetallicRoughness"]["baseColorFactor"],
        serde_json::json!([0.8, 0.02, 0.02, 1.0])
    );
    assert_eq!(paint["pbrMetallicRoughness"]["roughnessFactor"], 0.2);
    // the front is at -z in the file: the badge is 0.5 mm in front of it, and the dot 0.5 mm more
    let front = drawn(0).1["min"][2].as_f64().unwrap();
    for (i, level) in [(1, 1.0), (2, 2.0)] {
        let gap = front - drawn(i).1["min"][2].as_f64().unwrap();
        assert!((gap / (level * 4.768e-4) - 1.0).abs() < 1e-3, "{gap}");
    }

    // the name of the `surface` is not in the wire
    let wire = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .arg("compile")
        .arg(&src)
        .arg("--json")
        .output()
        .unwrap();
    let wire = String::from_utf8_lossy(&wire.stdout).into_owned();
    assert!(
        wire.contains("decal\\\"") && !wire.contains("badge"),
        "{wire}"
    );

    let bad = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb", "--decals", "both"])
        .arg(&src)
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("--decals must be baked or layers"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A motion that no GLB shows stops the export, and `--force` writes the file and says so.
#[test]
fn a_motion_that_a_glb_cannot_show_stops_the_export() {
    let src = "s = shape {\n  param q: ratio in 0..1 = 0\n  \
        part p = cube(0.2) |> rotz(q * tau / 12) |> scale((1, 1 + q, 1))\n  animate q pingpong period: 2\n}\n";
    let (ok, err, file) = export_source("still_motion", src, &[]);
    assert!(!ok && file.is_none(), "{err}");
    for part in [
        "error E-ANIM-TARGET",
        "part `p`",
        "motion of `q`",
        "shear",
        "Use --force",
    ] {
        assert!(err.contains(part), "{part}: {err}");
    }
    let (ok, err, file) = export_source("still_motion_forced", src, &["--force"]);
    assert!(
        ok && file.is_some() && err.contains("WARNING E-ANIM-TARGET"),
        "{err}"
    );
    let (ok, err, _) = export_source("still_motion_partial", src, &["--allow-partial"]);
    assert!(!ok, "a lost part is another fault: {err}");
    let size = src.replace(
        "cube(0.2) |> rotz(q * tau / 12) |> scale((1, 1 + q, 1))",
        "cyl(0.1 + 0.1 * q, 0.2)",
    );
    let (ok, err, file) = export_source("a_size_moves", &size, &[]);
    let (doc, _) = glb_json(&file.expect("a file"));
    assert!(ok && !err.contains("E-ANIM"), "{err}");
    assert_eq!(
        doc["animations"][0]["channels"][0]["target"]["path"],
        "weights"
    );
}

/// `--loadout all` writes one file for each loadout and one with the defaults, and the file names its loadout.
#[test]
fn a_loadout_has_a_file_of_its_own() {
    let dir = std::env::temp_dir().join(format!("aitna-cli-{}-loadouts", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("post.aitna");
    std::fs::copy(asset("loadout_probe.aitna"), &source).unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["export", "glb"])
            .arg(&source)
            .args(args)
            .output()
            .expect("launch aitna");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let named = |name: &str| -> serde_json::Value {
        let glb = std::fs::read(dir.join(name)).unwrap();
        let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: serde_json::Value = serde_json::from_slice(&glb[20..20 + len]).unwrap();
        doc["asset"]["extras"]["aitna_loadout"].clone()
    };
    assert_eq!(run(&["--loadout", "all"]).0, Some(0));
    for name in ["garden", "street", "stub"] {
        assert_eq!(named(&format!("post.{name}.glb")), name);
    }
    assert!(named("post.default.glb").is_null());
    // `--params` goes on top, and the model is then no loadout
    let given = dir.join("own.glb");
    let own = [
        "--loadout",
        "stub",
        "--params",
        r#"{"steps": 3}"#,
        "-o",
        given.to_str().unwrap(),
    ];
    assert_eq!(run(&own).0, Some(0));
    assert!(named("own.glb").is_null());
    let (code, why) = run(&["--loadout", "gardn"]);
    assert_eq!(code, Some(2));
    assert!(
        why.contains("no loadout `gardn`; did you mean `garden`?"),
        "{why}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
