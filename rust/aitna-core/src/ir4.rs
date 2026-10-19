//! The IR 4.0 DEVELOPMENT SWITCH (texture-sort plan, R16 and the 4.0 build
//! order). The twin of `aitna/ir4.py`.
//!
//! Every incompatible wire change of the texture thread ships in ONE release
//! commit, the first 4.0 emission. Until then the work lands behind this
//! switch, which is OFF by default:
//!
//! - OFF: the producers emit 3.x, byte-identical to the 3.x goldens. A value
//!   that 3.x cannot carry is a compile ERROR, never a silent drop.
//! - ON (`AITNA_IR4=1`, or [`forced`] in a test): the producers emit 4.0.
//!
//! The switch governs the WIRE only; the value layer always holds the 4.0
//! values. The release commit deletes this module.

use std::cell::Cell;

thread_local! {
    static OVERRIDE: Cell<Option<bool>> = const { Cell::new(None) };
}

/// True when the producers emit IR 4.0. A test override is per thread, so
/// `cargo test`'s threads do not share it.
pub fn enabled() -> bool {
    if let Some(on) = OVERRIDE.with(|c| c.get()) {
        return on;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var("AITNA_IR4").map(|v| v == "1").unwrap_or(false)
    }
    #[cfg(target_arch = "wasm32")]
    {
        false
    }
}

/// Run `f` with the switch set on this thread (tests only).
pub fn forced<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let prev = OVERRIDE.with(|c| c.replace(Some(on)));
    let out = f();
    OVERRIDE.with(|c| c.set(prev));
    out
}

/// The (major, minor) the producers emit now.
pub fn wire_version() -> (u32, u32) {
    if enabled() {
        (4, 0)
    } else {
        (crate::ir::IR_MAJOR, crate::ir::IR_MINOR)
    }
}

/// The 4.0-only FIELDS of each geo tag: absent from a 3.x wire. The value
/// layer always holds them, because the Rust realizers read the compiled IR's
/// in-memory JSON (`PartNode.geo`, `AssetIR.finishes`); only the WIRE text and
/// the hashes that must agree with the Python wire are lowered.
const IR4_FIELDS: &[(&str, &[&str])] = &[("Xf", &["place"])];

/// The JSON a 3.x wire carries for `v`, when the switch is OFF; `v` itself
/// when it is ON. Apply it wherever a wire text or a wire-derived hash is
/// written (`AssetIR::to_wire`, the IDE envelope and `ide::geo_hash`), never to
/// the in-memory IR a realizer reads. The Python twin is the lowering inside
/// `ir.geo_to_json`.
pub fn wire_value(v: &serde_json::Value) -> Result<serde_json::Value, String> {
    if enabled() {
        return Ok(v.clone());
    }
    let mut out = v.clone();
    lower(&mut out)?;
    Ok(out)
}

fn lower(v: &mut serde_json::Value) -> Result<(), String> {
    use serde_json::Value;
    match v {
        Value::Object(m) => {
            if let Some(Value::String(tag)) = m.get("$") {
                let tag = tag.clone();
                // An unstated material channel holds `null` (`∅`). A 4.0 wire
                // writes the `null`; a 3.x wire carries the COMPLETED material
                // (texture-sort plan §6).
                if tag == "MaterialDef" {
                    crate::geo::complete_object(m);
                }
                for (t, fields) in IR4_FIELDS {
                    if *t == tag {
                        for f in *fields {
                            m.remove(*f);
                        }
                    }
                }
            }
            for (_, x) in m.iter_mut() {
                lower(x)?;
            }
        }
        Value::Array(a) => {
            for x in a.iter_mut() {
                lower(x)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_is_off_by_default_and_forced_sets_it_per_thread() {
        if std::env::var("AITNA_IR4").as_deref() == Ok("1") {
            return;
        }
        assert!(!enabled());
        assert_eq!(wire_version(), (crate::ir::IR_MAJOR, crate::ir::IR_MINOR));
        forced(true, || {
            assert!(enabled());
            assert_eq!(wire_version(), (4, 0));
        });
        assert!(!enabled());
    }
}
