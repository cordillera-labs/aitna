//! One reader for the arguments of every subcommand.
//!
//! `flags` is the whole list of the options. An argument that starts with `-` and is not in
//! the list of its subcommand is an error, and never a file name or a thing to skip: a
//! command that ignores `--params` answers a question that nobody asked (AF-258).

use std::process::ExitCode;

/// What stands after the name of an option.
#[derive(Clone, Copy, PartialEq)]
pub enum Takes {
    Nothing,
    /// `--name VALUE` or `--name=VALUE`.
    Value,
    /// `--name` or `--name=VALUE`.
    MaybeValue,
}
use Takes::{MaybeValue, Nothing, Value};

/// The options of a subcommand. `--help` and `-h` hold for each one.
pub fn flags(command: &str) -> &'static [(&'static str, Takes)] {
    const JSON: (&str, Takes) = ("--json", Nothing);
    match command {
        "parse" | "module-info" | "materials" | "anim" | "dump" => &[JSON],
        "compile" | "realize" => &[JSON, ("--params", Value)],
        "measure" => &[JSON, ("--part", Value), ("--from", Value), ("--to", Value), ("--params", Value), ("--loadout", Value)],
        "check" => &[JSON, ("--styles", MaybeValue)],
        "ir" => &[("--check", Nothing)],
        "textures" => &[JSON, ("--tree", Value)],
        "review" => &[
            JSON,
            ("--tier", Value),
            ("--params", Value),
            ("--loadout", Value),
            ("--clash-samples", Value),
            ("--clash-ceiling", Value),
            ("--list-reach", Nothing),
            ("--timings", MaybeValue),
        ],
        "export glb" => &[
            JSON,
            ("--output", Value),
            ("--target", Value),
            ("--texture-size", Value),
            ("--max-texture-size", Value),
            ("--texture-memory", Value),
            ("--texel-size", Value),
            ("--clip", Value),
            ("--keys-per-second", Value),
            ("--keys", Value),
            ("--params", Value),
            ("--loadout", Value),
            ("--force", Nothing),
            ("--allow-partial", Nothing),
            ("--merge", Value),
            ("--geometry-detail", Value),
            ("--texture-detail", Value),
            // no option: the command names the two above
            ("--quality", MaybeValue),
            ("--decals", Value),
            ("--timings", MaybeValue),
        ],
        _ => &[],
    }
}

/// The arguments of one subcommand: its options in the order of the command line, and the rest.
#[derive(Debug, Default)]
pub struct Args {
    options: Vec<(&'static str, Option<String>)>,
    pub files: Vec<String>,
    pub help: bool,
}

impl Args {
    /// Read `args`, or say why not. The text names the legal option that is the nearest.
    pub fn parse(command: &str, args: &[String]) -> Result<Args, String> {
        let legal = flags(command);
        let mut out = Args::default();
        let mut rest = args.iter();
        while let Some(a) = rest.next() {
            if a == "-h" || a == "--help" {
                out.help = true;
                continue;
            }
            // `-` alone is a file name, as in most tools
            if !a.starts_with('-') || a == "-" {
                out.files.push(a.clone());
                continue;
            }
            let (written, attached) = match a.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (a.as_str(), None),
            };
            let name = if written == "-o" { "--output" } else { written };
            let Some(&(name, takes)) = legal.iter().find(|(n, _)| *n == name) else {
                return Err(unknown(written, legal));
            };
            let value = match (takes, attached) {
                (Nothing, Some(_)) => return Err(format!("{written} takes no value")),
                (Value, None) => match rest.next() {
                    Some(v) if !v.starts_with("--") => Some(v.clone()),
                    _ => return Err(format!("missing value for {written}")),
                },
                (_, attached) => attached,
            };
            out.options.push((name, value));
        }
        Ok(out)
    }

    /// [`Args::parse`], with an error printed and the exit code of a wrong command line.
    pub fn read(command: &str, args: &[String]) -> Result<Args, ExitCode> {
        Args::parse(command, args).map_err(|why| {
            eprintln!("aitna {command}: {why}");
            ExitCode::from(2)
        })
    }

    /// The same arguments with other values for some options, and without `--loadout`.
    pub fn with(&self, options: Vec<(&'static str, String)>) -> Args {
        let mut out = Args { options: self.options.clone(), files: self.files.clone(), help: self.help };
        out.options.retain(|(n, _)| *n != "--loadout" && options.iter().all(|o| o.0 != *n));
        out.options.extend(options.into_iter().map(|(n, v)| (n, Some(v))));
        out
    }

    pub fn has(&self, name: &str) -> bool {
        self.options.iter().any(|(n, _)| *n == name)
    }

    /// Each value of an option. `None` stands for the option with no value.
    pub fn all<'a>(&'a self, name: &'a str) -> impl DoubleEndedIterator<Item = Option<&'a str>> {
        self.options.iter().filter(move |(n, _)| *n == name).map(|(_, v)| v.as_deref())
    }

    /// The value of an option. The last one wins.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.options.iter().rev().find(|(n, _)| *n == name).and_then(|(_, v)| v.as_deref())
    }
}

fn unknown(written: &str, legal: &[(&'static str, Takes)]) -> String {
    let names: Vec<&str> = legal.iter().map(|(n, _)| *n).collect();
    match aitna_core::nearest_name(written, &names) {
        Some(near) => format!("unknown option {written}; did you mean {near}?"),
        None => format!("unknown option {written}; the options are {}", names.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(command: &str, line: &str) -> Result<Args, String> {
        Args::parse(command, &line.split(' ').map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn an_option_reads_the_same_with_and_without_the_equals_sign() {
        for line in ["--tier=animation m.aitna", "--tier animation m.aitna", "m.aitna --tier animation"] {
            let a = parse("review", line).unwrap();
            assert_eq!((a.value("--tier"), a.files.as_slice()), (Some("animation"), &["m.aitna".into()][..]));
        }
        let a = parse("review", "--timings m.aitna").unwrap();
        assert!(a.has("--timings") && a.value("--timings").is_none() && a.files.len() == 1);
        let a = parse("export glb", "m.aitna -o a.glb --clip a=x,y --clip b=z").unwrap();
        assert_eq!(a.value("--output"), Some("a.glb"));
        assert_eq!(a.all("--clip").flatten().collect::<Vec<_>>(), ["a=x,y", "b=z"]);
    }

    #[test]
    fn a_wrong_option_is_refused_with_the_nearest_one() {
        for (command, line, why) in [
            ("review", "--parms {} m.aitna", "unknown option --parms; did you mean --params?"),
            ("review", "--teir=animation m.aitna", "unknown option --teir; did you mean --tier?"),
            ("ir", "--json w.json", "unknown option --json; the options are --check"),
            ("compile", "-j m.aitna", "unknown option -j; the options are --json, --params"),
            ("check", "--json=1 m.aitna", "--json takes no value"),
            ("review", "m.aitna --tier", "missing value for --tier"),
            ("review", "--params --json m.aitna", "missing value for --params"),
        ] {
            assert_eq!(parse(command, line).expect_err(line), why, "{command} {line}");
        }
    }
}
