//! The help pages: `aitna --help` and `aitna <command> --help`.
//!
//! A page says what the command answers, each option of [`crate::args::flags`], an example, and when
//! the command ends with 1. The tests below hold the pages and the options together.

/// The page of `aitna --help`.
pub const TOP: &str = r#"aitna: typed 3D form from a program.

usage: aitna <command> [options] <file>

to make a model:
  check         read the text: names, arguments, sorts and ranges
  review        build the form and find parts that collide, float or flicker
  measure       print where each part is, what moves it and what it sits on
  export glb    write a GLB file for a game, a web page or Blender

for tools (JSON):
  parse         the syntax tree
  module-info   what other files can import from a file
  compile       the asset IR of each shape
  ir            read an IR file and print its canonical form
  realize       the triangle mesh of each part
  materials     the material of each part
  textures      the pictures of the materials
  anim          the motion of each `animate` channel
  dump          the meshes and the materials in one pass

`aitna <command> --help` explains one command, with its options and examples.
`aitna --version` prints the version.
"#;

/// The first words that a command line can have.
pub const WORDS: &[&str] = &[
    "check", "review", "measure", "export", "parse", "module-info", "compile", "ir", "realize", "materials",
    "textures", "anim", "dump", "help", "version",
];

/// The commands with a page, in the order of [`TOP`].
#[cfg(test)]
const COMMANDS: &[&str] = &[
    "check",
    "review",
    "measure",
    "export glb",
    "parse",
    "module-info",
    "compile",
    "ir",
    "realize",
    "materials",
    "textures",
    "anim",
    "dump",
];

/// The page of one command.
pub fn page(command: &str) -> Option<String> {
    Some(match command {
        "check" => CHECK.into(),
        "review" => REVIEW.into(),
        "measure" => MEASURE.into(),
        "export" | "export glb" => EXPORT_GLB.replace("@PROFILES@", &aitna_core::profile::names().join(", ")),
        "parse" => PARSE.into(),
        "module-info" => MODULE_INFO.into(),
        "compile" => COMPILE.into(),
        "ir" => IR.into(),
        "realize" => REALIZE.into(),
        "materials" => MATERIALS.into(),
        "textures" => TEXTURES.into(),
        "anim" => ANIM.into(),
        "dump" => DUMP.into(),
        _ => return None,
    })
}

const CHECK: &str = r#"Read the text of a program: names, arguments, sorts and ranges. It does not build the form.

usage: aitna check [--styles[=RULES]] [--json] <file.aitna>...

  --styles[=RULES]  also give advice about names and clear writing. RULES is a list such as
                    `house,bevel`, and with no RULES it is every rule.
  --json            one line for each file: `{"parsed", "diags"}`, for a program

examples:
  aitna check shelf.aitna
  aitna check --styles=house shelf.aitna
  aitna check --json a.aitna b.aitna

It ends with 1 when a program has an error. A warning (W-) and a note (I-) do not stop it. With --json
it ends with 0 for each file that it can read: read the `diags`.
A correct program can still have a part in the wrong place. Run `aitna review` next.
"#;

const REVIEW: &str = r#"Build the form and look for faults: parts that pass through each other, float or flicker.

usage: aitna review [--tier TIER] [--params JSON] [options] <file.aitna or directory>...

  --tier TIER            how much to look at. Each tier includes the one before it:
                           standard   a still model (the default)
                           animation  also the parts at rest against each other, and the clips
                           mechanism  also each joint over its full range
                           off        no review
  --params JSON          review a variant, or a pose
  --loadout NAME         review the `loadout` NAME of the file, or `all` for a full review of each one.
                         Without it, `options` in the answer has what each loadout adds
  --clash-samples N[,M[,W]]  poses of an animation, and of the range of the joints, and the work of
                         the search for each two parts (0 is no search). The default is 12,64,10000
  --clash-ceiling V      the most work for a collision, as a count of contact triangles
  --list-reach           the pairs of `I-REACH`, one entry for each two joints
  --timings[=PATH]       the time of each stage, as JSON, on stderr or in PATH
  --json                 accepted, and the output is always JSON

examples:
  aitna review shelf.aitna
  aitna review --tier=animation engine.aitna | jq .advisories
  aitna review --params '{"boards": 6}' shelf.aitna

`advisories` has a code, the parts and a message with the repair for each finding. An empty list is
a clean model. `not_run`, also on stderr, names each rule that this tier did not measure in full.
The motion tiers sample poses, so an empty list is no proof. The command ends with 0 when the review
ran, also with findings. It ends with 1 for a file that `aitna check` refuses.
"#;

const MEASURE: &str = r#"Print where each part of a model is: its box in the world, what moves it, and where it sits.

usage: aitna measure [--part NAME]... [--from NAME --to NAME] [--loadout NAME] [--params JSON]
                     [--json] <file.aitna>

  --part NAME     only this part. NAME is a part (`flag`), an instance with all its parts (`arm`),
                  or a part of an instance (`arm.tip`). Give it again for more parts.
  --from NAME --to NAME
                  how far these two parts are from each other: the distance between their
                  surfaces and the two nearest points, or how deep they are in each other
  --params JSON   measure at these values. A name is a param of the shape, or the free value of
                  a joint (`t`, or `arm.t` in an instance). With no value, it is the model at rest.
  --json          one JSON object, for a program

examples:
  aitna measure rig.aitna
  aitna measure rig.aitna --part arm.tip
  aitna measure rig.aitna --from flag --to arm.tip
  aitna measure rig.aitna --params '{"lift": 0.2, "arm.t": 1.5}'

The first table has a row for each part:
  min, max, size   the box, along the axes of the world
  moves with       the joint that moves the part
  sits on          the part that its `attach` or its joint puts it on
The second table has a row for each `attach`, and for each joint that places a part:
  at               the point where the part landed
  faces            the direction that the surface faces there
  line             the line of the statement in the file
It leaves out the statements inside an instance.

All lengths are in metres. The boxes come from the mesh, so a round part is a little smaller
here than its exact shape, and the distance between two round parts a little greater. The points
of the second table are exact.
"#;

const EXPORT_GLB: &str = r#"Write a GLB file (glTF 2.0) with the form, the materials and the animation.

usage: aitna export glb [options] <file.aitna> [-o <out.glb>]

  -o, --output PATH        the file to write. The default is the source name with `.glb`
  --params JSON            export a variant
  --loadout NAME           export the `loadout` NAME of the file, or `all` for one file for each loadout
                           and one with the defaults. The name goes into the file name
  --target PROFILE         the program that will read the file. The default is generic
                           (@PROFILES@)
  --json                   the report of the export as JSON

animation:
  --clip NAME=CHANNEL,...  one named clip from these `animate` channels. Give it again for more clips
  --keys-per-second N      keys for each second of a clip. The default is 24
  --keys N                 or this count of keys for each clip

size and quality:
  --geometry-detail LEVEL  low, standard (the default) or high: how near the mesh is to the curves
  --texture-detail LEVEL   low, standard (the default) or high: how much of a pattern the textures keep
  --texture-size N         the exact size of each picture: 256, 512, 1024, 2048, 4096 or 8192 pixels
  --texture-size NAME=N    the exact size for one material. Give it once for each material
  --max-texture-size N     a limit for the sizes that the export chooses
  --texture-memory SIZE    the graphics memory of all pictures together, for example 64MB
  --texel-size LENGTH      or the length of one pixel on the surface, for example 0.2mm
  --merge LEVEL            parts (the default), all or none: which parts share one mesh
  --decals PLACE           baked (the default) or layers: where a finish of a flat shape on a face is

problems:
  --force                  export without the images that do not load (the missing-texture marker
                           shows), and without the exact motion that a GLB cannot show
  --allow-partial          export the other parts when one cannot be written
  --timings[=PATH]         the time of each stage, as JSON, on stderr or in PATH

examples:
  aitna export glb shelf.aitna
  aitna export glb shelf.aitna --params '{"boards": 5}' -o shelf5.glb
  aitna export glb walker.aitna --loadout all
  aitna export glb crane.aitna --target godot --clip lift=hoist,slew

The export stops, and writes no file, when an image does not load, when a part cannot be written, and
when the source has an error. No option permits an error in the source.

--geometry-detail: `low` lets a facet be 0.02 % of the size of the model away from its curve, and
`high` 0.005 %. The size is the diagonal of the box around the WHOLE model, so a part that you export
alone has another mesh than the same part in a large scene. A part keeps `standard`, and the report
names it, when the detail would open or split it, press it into another part by more than that
error, or make it flicker against another part. It changes no texture. A `bevel`, a `prism` and the
marks of `emboss`, `engrave` and a decal have the same points at each detail.

--texture-detail: this is for a view where the model is 1500 pixels long. `low` gives a smaller file,
and `high` larger textures inside the same budget of the file. The report names each material that
the budget holds back. It changes no mesh, no picture, and no pattern that repeats on a surface
(`uv: chart`). --texel-size and --texture-size N give each size, so one of them together with it is
an error.

--texture-size: the size of each picture that the export makes from a pattern. The size of one
material, by its name in the program, goes before the plain size, before --texel-size and before
--texture-detail. No budget makes a size that you give smaller. A picture with `image:` keeps its
size, and a plain colour has no picture. 8192 needs about 4 GB of memory.

--texture-memory: 128MB is the default, and 64MB for a game engine. The unit is needed, MB or GB. The
material that loses the least detail gets a smaller picture first. An image, and a pattern that repeats
on a surface, keep their size and count first.

--merge: few meshes give an engine few draws. A part never merges across a joint, and equal
materials become one.
  parts  the copies inside one named part. A large copy stays apart, because the copies share
         their vertices
  all    also the named parts that move together
  none   a node for each part and each copy
A merged node lists its parts in `extras.aitna_merged_parts`.

--decals: `baked` puts a decal in the picture of the part below it, and it is the fastest to draw.
`layers` makes a thin mesh of its own, 0.5 mm in front of the part. The mesh and its material carry the
name of the `surface`, so a game changes the mark alone. That name also serves --texture-size NAME=N.
"#;

const PARSE: &str = r#"Read the grammar of a program, and nothing else. `aitna check` also reads its meaning.

usage: aitna parse [--json] <file.aitna>...

  --json   the syntax tree as JSON, or the place of the error

examples:
  aitna parse shelf.aitna
  aitna parse --json shelf.aitna

It ends with 1 when a file does not parse.
"#;

const MODULE_INFO: &str = r#"Print what other files can import from a file: its names with their types, and the params of its shapes.

usage: aitna module-info [--json] <file.aitna or directory>...

  --json   accepted, and the output is always JSON

example:
  aitna module-info lib/clevis_hinge.aitna | jq .exports

One line for each file: `exports` has the type of each name, `sigs` the params of each shape, and
`diags` the findings of the checker. The command ends with 0 for a file with an error: read `parsed`
and `diags`.
"#;

const COMPILE: &str = r#"Compile each shape of a file to the asset IR, the form that every backend reads.

usage: aitna compile [--params JSON] [--json] <file.aitna or directory>...

  --params JSON   values for the params of the main shape of the file
  --json          one line for each shape: `{"path", "shape", "wire"}`. The `wire` is the IR as text.
                  Without it, the command prints the name of each shape and the length of its IR.

examples:
  aitna compile rig.aitna
  aitna compile --json rig.aitna | jq -r .wire

The main shape is the one with the name of the file, or else the last one.
A file with an error ends the command with 1. A directory is a batch: it continues after each error
and ends with 0. The format is in `spec/aitna_asset_ir.md`.
"#;

const IR: &str = r#"Read an asset IR file and print it again in its canonical form.

usage: aitna ir [--check] <wire.json>...

  --check   print no IR. Say whether the file is already in the canonical form, byte for byte

examples:
  aitna ir rig.json
  aitna ir --check rig.json

It ends with 1 for a file of another version, and with --check for a file that differs.
`aitna compile --json` writes the IR.
"#;

const REALIZE: &str = r#"Build the triangle mesh of each part of the main shape, at rest, in the frame of the world.

usage: aitna realize [--params JSON] [--json] <file.aitna or directory>...

  --params JSON   values for the params of the shape
  --json          accepted, and the output is always JSON

examples:
  aitna realize rig.aitna | jq '.parts[].name'
  aitna realize --params '{"lift": 0.2}' rig.aitna

One line for each file: `parts` has the `name`, the `positions` (x, y, z, x, y, z, ..., in metres) and
the `triangles` (three indices each). A part that has no mesh is not there. For the size and the
place of a part use `aitna measure`, and for a file that other tools read use `aitna export glb`.
"#;

const MATERIALS: &str = r#"Print the material of each part of the main shape, after each `finish` is on its faces.

usage: aitna materials [--json] <file.aitna or directory>...

  --json   accepted, and the output is always JSON

example:
  aitna materials rig.aitna | jq '.parts[] | {name, slots: [.slots[].name]}'

One line for each file: each part has `slots`, and each slot a material with its values and its area
in square metres. A file that does not build has an `error`, and the command still ends with 0.
"#;

const TEXTURES: &str = r#"Draw each texture that the materials of the main shape use.

usage: aitna textures [--json] <file.aitna or directory>...
       aitna textures --tree <cases.json>

  --json          accepted, and the output is always JSON
  --tree FILE     sample the textures of a test file (`grammar_freeze/texture_equiv.py` writes it)

example:
  aitna textures rig.aitna > textures.json

One line for each file, with each picture as PNG and as raw RGB, in base64. A file that does not
build has an `error`, and the command still ends with 0.
"#;

const ANIM: &str = r#"Print the motion of the main shape: each `animate` channel and the matrices of its joints.

usage: aitna anim [--json] <file.aitna or directory>...

  --json   accepted, and the output is always JSON

example:
  aitna anim engine.aitna | jq .channels

One line for each file, with 17 samples of one cycle of each channel. A file with no `animate`
prints nothing. A file that does not build has an `error`, and the command still ends with 0.
"#;

const DUMP: &str = r#"Print the meshes and the materials of each part in one pass. The conformance tests of Aitna use it.

usage: aitna dump [--json] <file.aitna or directory>...

  --json   accepted, and the output is always JSON

example:
  aitna dump rig.aitna

One line for each file: `mesh_parts` is the `parts` of `aitna realize`, and `material_parts` is the
`parts` of `aitna materials`. A file that does not build has an `error`, and the command still ends
with 0.
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_command_has_a_page_with_its_options_and_an_example() {
        for command in COMMANDS {
            assert!(TOP.contains(&format!("\n  {command} ")), "{command} is not in the first page");
            let page = page(command).unwrap();
            assert!(page.contains(&format!("usage: aitna {command}")), "{command}");
            assert!(page.contains("\nexample"), "{command} has no example");
            for (option, _) in crate::args::flags(command) {
                // `--quality` is there to name the two real options
                assert!(page.contains(option) || *option == "--quality", "{command} does not explain {option}");
            }
            for line in page.lines().chain(TOP.lines()) {
                assert!(line.chars().count() <= 104, "too wide: {line}");
            }
        }
    }
}
