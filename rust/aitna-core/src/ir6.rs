//! The IR 6.0 DEVELOPMENT SWITCH (`B-ZFIGHT` Part 2, the exact value layer).
//! The twin of `aitna/ir6.py`; read its docstring.
//!
//! - OFF (the default): the evaluator computes in f64 and the producers emit
//!   IR 5.x, byte-identical to the 5.x goldens.
//! - ON (`AITNA_IR6=1`, or [`forced`] in a test): the evaluator computes with
//!   exact values ([`crate::exactnum`]) and the producers emit IR 6.0.
//!
//! The switch governs the VALUE LAYER and the WIRE together. The release
//! commit deletes this module and makes the ON behaviour the only behaviour.
//! The wasm build reads no environment, so there the switch is OFF unless the
//! host calls [`set_enabled`] (the wasm export `ir6_set`).

use std::cell::Cell;

thread_local! {
    static OVERRIDE: Cell<Option<bool>> = const { Cell::new(None) };
    static ENV: Cell<Option<bool>> = const { Cell::new(None) };
}

/// True when the value layer is exact and the producers emit IR 6.0. A test
/// override is per thread, so `cargo test`'s threads do not share it.
pub fn enabled() -> bool {
    if let Some(on) = OVERRIDE.with(|c| c.get()) {
        return on;
    }
    ENV.with(|c| match c.get() {
        Some(v) => v,
        None => {
            #[cfg(not(target_arch = "wasm32"))]
            let v = std::env::var("AITNA_IR6").map(|v| v == "1").unwrap_or(false);
            #[cfg(target_arch = "wasm32")]
            let v = false;
            c.set(Some(v));
            v
        }
    })
}

/// Set the switch for this thread, in place of the environment. The wasm
/// host calls it once, before the first compile (the export `ir6_set`); a
/// wasm module runs on one thread, so this is the whole module.
pub fn set_enabled(on: bool) {
    ENV.with(|c| c.set(Some(on)));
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
        (6, 0)
    } else {
        (crate::ir::IR_MAJOR, crate::ir::IR_MINOR)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_is_off_by_default_and_forced_sets_it_per_thread() {
        if std::env::var("AITNA_IR6").as_deref() == Ok("1") {
            return;
        }
        assert!(!enabled());
        assert_eq!(wire_version(), (crate::ir::IR_MAJOR, crate::ir::IR_MINOR));
        forced(true, || {
            assert!(enabled());
            assert_eq!(wire_version(), (6, 0));
        });
        assert!(!enabled());
    }
}
