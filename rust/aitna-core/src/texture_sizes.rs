//! The sizes that a person states for the textures of an export.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::texbake::TexRes;

/// The sides that a person can state, in pixels.
pub const SIDES: [u32; 6] = [256, 512, 1024, 2048, 4096, 8192];

/// The largest stated side in a browser. A raster of 8192 needs more memory than wasm can have.
pub const BROWSER_SIDE: u32 = 4096;

/// How an export sizes its rasters: one rule for all materials, and an exact side for some.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextureSizes {
    /// The rule for each material that has no size of its own.
    pub all: TexRes,
    /// The exact side of a material, by the name that the author wrote.
    pub own: BTreeMap<String, u32>,
    /// The largest side of an AUTOMATIC raster (`--max-texture-size`).
    pub max: Option<u32>,
    /// The graphics memory of the automatic rasters and of the exact ones together, in bytes
    /// (`--texture-memory`). It takes the place of the budget of the target.
    pub memory: Option<u64>,
}

impl TextureSizes {
    /// The rule for the material `name` of the file.
    pub fn of(&self, name: &str) -> TexRes {
        match (self.own.get(written_name(name)), self.all, self.max) {
            (Some(&n), ..) => TexRes::Exact(n),
            (None, TexRes::Auto, Some(n)) => TexRes::AtMost(n),
            (None, all, _) => all,
        }
    }

    /// The exact sides that a person states, the largest first.
    pub fn largest(&self) -> Option<u32> {
        let all = match self.all {
            TexRes::Exact(n) => Some(n),
            _ => None,
        };
        self.own.values().copied().chain(all).max()
    }

    /// Why no export can take these sizes. `detail` says that `--texture-detail` is there too.
    pub fn refused(&self, detail: bool) -> Option<String> {
        let sides = self.own.values().chain(&self.max).copied().chain(match self.all {
            TexRes::Exact(n) => Some(n),
            _ => None,
        });
        if let Some(n) = sides.into_iter().find(|n| !SIDES.contains(n)) {
            return Some(format!("a texture size is {}, not {n}", listed()));
        }
        if let (Some(max), Some(n)) = (self.max, self.largest()) {
            if n > max {
                return Some(format!(
                    "--texture-size {n} is above --max-texture-size {max}. Give a smaller size, or a larger limit"
                ));
            }
        }
        if self.memory.is_some() && !matches!(self.all, TexRes::Auto) {
            let what = match self.all {
                TexRes::Texel(_) => "--texel-size gives".to_string(),
                _ => "--texture-size for all gives".to_string(),
            };
            return Some(format!(
                "{what} the size of each picture, so --texture-memory has nothing to choose. Give one of them"
            ));
        }
        match self.all {
            TexRes::Exact(n) if detail => Some(format!(
                "--texture-size {n} gives the size of each picture, so --texture-detail has nothing to choose. \
                 Give one of them, or --texture-size MATERIAL={n} for one material"
            )),
            TexRes::Texel(_) if self.max.is_some() => Some(
                "--texel-size gives the size of each picture, so --max-texture-size limits nothing. Give one of them"
                    .into(),
            ),
            _ => None,
        }
    }

    /// The names in [`TextureSizes::own`] against the materials of the model: each with its name in the
    /// file, and whether the export bakes a picture for it.
    pub fn unknown(&self, materials: &[(String, bool)]) -> Option<String> {
        let name = |m: &(String, bool)| written_name(&m.0).to_string();
        let mut baked: Vec<String> = materials.iter().filter(|m| m.1).map(name).collect();
        baked.sort();
        baked.dedup();
        let wrong = self.own.keys().find(|k| !baked.contains(k))?;
        let why = if materials.iter().any(|m| name(m) == *wrong) {
            format!("the material `{wrong}` has no pattern, so the export makes no picture for it")
        } else {
            format!("the model has no material `{wrong}`")
        };
        let list: Vec<String> = baked.iter().map(|n| format!("`{n}`")).collect();
        Some(match list.len() {
            0 => format!("--texture-size: {why}. No material of the model has a pattern"),
            _ => format!("--texture-size: {why}. The materials with a pattern are {}", list.join(", ")),
        })
    }

    /// The option of the browser: `{"size": 1024, "sizes": {"walnut": 2048}, "max": 2048,
    /// "memory": "64MB"}`, each key optional.
    pub fn from_json(text: Option<&str>) -> Result<TextureSizes, String> {
        let Some(text) = text.filter(|t| !t.is_empty()) else {
            return Ok(TextureSizes::default());
        };
        let bad = |k: &str| format!("textures: `{k}` must be {}", listed());
        let v: Value = serde_json::from_str(text).map_err(|e| format!("textures: {e}"))?;
        let map = v.as_object().ok_or("textures: expected an object")?;
        let side = |k: &str, v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| bad(k));
        let mut out = TextureSizes::default();
        for (key, v) in map {
            match key.as_str() {
                "size" => out.all = TexRes::Exact(side(key, v)?),
                "max" => out.max = Some(side(key, v)?),
                "memory" => out.memory = Some(memory(v.as_str().unwrap_or(""))?),
                "sizes" => {
                    for (name, n) in v.as_object().ok_or("textures: `sizes` must be an object")? {
                        out.own.insert(name.clone(), side(name, n)?);
                    }
                }
                _ => return Err(format!("textures: there is no key `{key}`")),
            }
        }
        Ok(out)
    }
}

impl From<TexRes> for TextureSizes {
    fn from(all: TexRes) -> Self {
        TextureSizes { all, ..Default::default() }
    }
}

/// The bytes of `64MB` or `1.5GB`. The unit is needed, so that nobody writes bytes for megabytes.
pub fn memory(text: &str) -> Result<u64, String> {
    let units = [("MB", 20), ("GB", 30)];
    let read = |(unit, power): (&str, i32)| {
        let n = text.strip_suffix(unit)?.trim().parse::<f64>().ok()?;
        Some(n * f64::from(1 << power))
    };
    let bytes = units.into_iter().find_map(read);
    let bytes = bytes.filter(|b| (1048576.0..=68719476736.0).contains(b));
    bytes.map(|b| b as u64).ok_or_else(|| {
        format!("the texture memory needs a number with its unit, from 1MB to 64GB, for example 64MB, not {text:?}")
    })
}

/// `256, 512, 1024, 2048, 4096 or 8192`
pub fn listed() -> String {
    let [first @ .., last] = SIDES;
    format!("{} or {last}", first.map(|n| n.to_string()).join(", "))
}

/// The name of a material without the number that a file gives to the second one of that name:
/// `walnut` for `walnut.012`.
pub fn written_name(material: &str) -> &str {
    match material.rsplit_once('.') {
        Some((name, n)) if n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => material,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_numbered_material_has_the_name_that_the_author_wrote() {
        let names = ["walnut", "walnut.012", "walnut.12", "a.b.001", "walnut.01x"];
        let written = ["walnut", "walnut", "walnut.12", "a.b", "walnut.01x"];
        assert_eq!(names.map(written_name), written);
    }

    #[test]
    fn the_size_of_a_material_goes_before_the_size_of_all() {
        let s = TextureSizes::from_json(Some(r#"{"size": 1024, "sizes": {"walnut": 4096}}"#)).unwrap();
        assert_eq!(s.of("walnut.003"), TexRes::Exact(4096));
        assert_eq!(s.of("oak"), TexRes::Exact(1024));
        let s = TextureSizes::from_json(Some(r#"{"max": 512, "sizes": {"walnut": 256}}"#)).unwrap();
        assert_eq!((s.of("walnut"), s.of("oak")), (TexRes::Exact(256), TexRes::AtMost(512)));
        assert_eq!(s.refused(true), None);
        assert_eq!(TextureSizes::from_json(None).unwrap(), TextureSizes::default());
        assert!(TextureSizes::from_json(Some(r#"{"side": 512}"#)).is_err());
    }

    #[test]
    fn sizes_that_fight_are_refused() {
        let of = |t: &str| TextureSizes::from_json(Some(t)).unwrap();
        for (text, detail, says) in [
            (r#"{"size": 1000}"#, false, "4096 or 8192, not 1000"),
            (r#"{"size": 4096, "max": 2048}"#, false, "above --max-texture-size 2048"),
            (r#"{"sizes": {"oak": 4096}, "max": 2048}"#, false, "above --max-texture-size 2048"),
            (r#"{"size": 1024}"#, true, "--texture-detail has nothing to choose"),
        ] {
            let why = of(text).refused(detail).unwrap_or_default();
            assert!(why.contains(says), "{text}: {why}");
        }
        assert!(of(r#"{"size": 512, "memory": "64MB"}"#).refused(false).is_some());
        assert_eq!(of(r#"{"memory": "64MB", "max": 512}"#).memory, Some(64 << 20));
        assert_eq!((memory("1.5GB"), memory("64 MB")), (Ok(3 << 29), Ok(64 << 20)));
        for bad in ["64", "", "MB", "0MB", "-3MB", "64mb", "NaNMB", "900GB"] {
            assert!(memory(bad).is_err(), "{bad}");
        }
        let texel = TextureSizes { max: Some(512), ..TexRes::Texel(1e-3).into() };
        assert!(texel.refused(false).is_some());
    }

    #[test]
    fn a_material_with_no_picture_is_refused_by_name() {
        let model = [("walnut".to_string(), true), ("walnut.001".into(), true), ("gold".into(), false)];
        let of = |name: &str| TextureSizes { own: [(name.to_string(), 512)].into(), ..Default::default() };
        assert_eq!(of("walnut").unknown(&model), None);
        let (gold, oak) = (of("gold").unknown(&model).unwrap(), of("oak").unknown(&model).unwrap());
        assert!(gold.contains("`gold` has no pattern") && gold.ends_with("are `walnut`"), "{gold}");
        assert!(oak.contains("no material `oak`"), "{oak}");
    }
}
