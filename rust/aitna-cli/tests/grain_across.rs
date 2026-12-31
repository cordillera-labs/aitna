//! `W-GRAIN-ACROSS` on the programs of the eval rounds r59 and r63. Authors with no checker wrote
//! them, and the lines of the wood run across 20 long pieces. The line that the message gives
//! removes the row. No other wood of these rounds has a row: copies and instances carry their grain.
use std::path::{Path, PathBuf};
use std::process::Command;

fn rounds() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval-rounds")
}

/// The parts and the message of each row.
fn rows(name: &str, src: &str) -> Vec<(Vec<String>, String)> {
    let path = std::env::temp_dir().join(format!("grain_{name}_{}.aitna", std::process::id()));
    std::fs::write(&path, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["review", "--json", "--tier=standard"])
        .arg(&path)
        .output()
        .expect("launch aitna");
    std::fs::remove_file(&path).unwrap();
    let review: serde_json::Value = serde_json::from_slice(&out.stdout).expect("review JSON");
    assert_eq!(review["part_errors"], serde_json::json!({}), "{name}");
    let text = |v: &serde_json::Value| v.as_str().unwrap().to_string();
    let all = review["advisories"].as_array().unwrap();
    all.iter()
        .filter(|a| a["code"] == "W-GRAIN-ACROSS")
        .map(|a| (a["parts"].as_array().unwrap().iter().map(text).collect(), text(&a["msg"])))
        .collect()
}

fn between<'a>(text: &'a str, a: &str, b: &str) -> Option<&'a str> {
    let rest = &text[text.find(a)? + a.len()..];
    Some(&rest[..rest.find(b)?])
}

#[test]
fn a_wood_of_the_library_gets_the_line_to_write() {
    for (name, want, pieces) in [("park_bench_haiku", 3, 6), ("walnut_photo_frame_haiku", 2, 2)] {
        let src = std::fs::read_to_string(rounds().join(format!("r63/{name}.aitna"))).unwrap();
        let found = rows(name, &src);
        assert_eq!((found.len(), found.iter().map(|r| r.0.len()).sum::<usize>()), (want, pieces), "{found:?}");
        let mut fixed = src.clone();
        for (parts, msg) in &found {
            let line = between(msg, "Write `", "`.").expect("a line to write");
            let part = parts[0].rsplit("__").next().unwrap();
            let at = fixed.find(&format!("  part {part} ")).expect("the part");
            let end = at + fixed[at..].find("\n}").expect("the end of its shape");
            fixed.insert_str(end, &format!("\n  {line}"));
        }
        assert_eq!(rows(name, &fixed), [], "{name}: after the repair");
    }
}

#[test]
fn a_wood_of_the_author_gets_the_trunk() {
    for (dir, trunk) in [
        ("docs_haiku", "frame(origin: (0, 0.02, -0.03), normal: (1, 0.04, 0.02))"),
        ("both_haiku", "frame(origin: (0, 0.02, -0.03), normal: (1, 0.04, 0.02))"),
        ("sheet_haiku", "frame(origin:(0, 0.3, -0.1), normal:(1, 0, 0))"),
    ] {
        let src = std::fs::read_to_string(rounds().join(format!("r59/{dir}/walnut_side_table.aitna"))).unwrap();
        let found = rows(dir, &src);
        assert_eq!(found.len(), 4, "{dir}: {found:?}");
        assert_eq!(src.matches(trunk).count(), 1, "{dir}: one trunk for the whole table");
        for (_, msg) in &found {
            let new = between(msg, "points along it: `", "`.").expect("a trunk");
            assert_eq!(rows(dir, &src.replace(trunk, new)), [], "{dir}: the legs with their trunk");
        }
    }
}

/// The spokes of a wheel point in ten directions, and each one carries its own grain.
#[test]
fn a_copy_and_an_instance_carry_their_grain() {
    for name in ["cart_wheel_ash_haiku", "cart_wheel_ash_sonnet", "park_bench_sonnet", "walnut_photo_frame_sonnet"] {
        let src = std::fs::read_to_string(rounds().join(format!("r63/{name}.aitna"))).unwrap();
        assert_eq!(rows(name, &src), [], "{name}");
    }
}

#[test]
fn a_comment_on_the_part_or_on_the_finish_hides_it() {
    let src = std::fs::read_to_string(rounds().join("r63/walnut_photo_frame_haiku.aitna")).unwrap();
    for line in ["part left_stile", "finish left_stile"] {
        let at = src.find(&format!("  {line}")).unwrap();
        let end = at + src[at..].find('\n').unwrap();
        let mut quiet = src.clone();
        quiet.insert_str(end, "  # aitna-ignore: W-GRAIN-ACROSS");
        let left: Vec<_> = rows("quiet", &quiet).into_iter().map(|r| r.0).collect();
        assert_eq!(left, [["right_stile"]], "{line}");
    }
}

/// The border of a broken board has strips in two directions, all from one block.
#[test]
fn the_pieces_of_one_block_share_its_grain() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/language/together/inlay-that-breaks.md");
    let page = std::fs::read_to_string(docs).unwrap();
    let src = between(&page, "```aitna\n", "```").unwrap();
    let border = "  let line: Solid = (quad(0.36, 0.21) ∖ quad(0.352, 0.202)) |> extrude(0.1) |> move((0, 0, 0.012))\n  \
                  part strips = (shards ∩ line) ∖ box((-0.17, -1, -1), (0.17, 1, 1))\n  \
                  finish strips with: wood((0.6, 0.36, 0.17), (0.35, 0.17, 0.07))\n";
    let src = src.replace("  finish board with", &format!("{border}  finish board with"));
    assert_eq!(rows("broken", &src), []);
    // the same strips from a board that is whole
    let whole = rows("whole", &src.replace("(shards ∩ line)", "(blank ∩ line)"));
    assert_eq!(whole.len(), 1, "{whole:?}");
}
