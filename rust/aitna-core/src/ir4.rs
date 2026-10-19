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

/// Serde `skip_serializing_if` for a 4.0-only field that is always written
/// on a 4.0 wire.
pub fn skip_ir4_field<T>(_: &T) -> bool {
    !enabled()
}

/// Serde `skip_serializing_if` for a 4.0-only `bool` written only when true
/// (`Xf.place`).
pub fn skip_ir4_false(v: &bool) -> bool {
    !enabled() || !*v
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
