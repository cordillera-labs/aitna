"""The IR 6.0 DEVELOPMENT SWITCH (`B-ZFIGHT` Part 2, the exact value layer).

Part 2 of `agent-plans/2026-10-19-zfight-visibility-precision.md` makes each
numeric value its EXACT design value and moves the lowering to float into the
consumers (DECISIONS, "The value layer is EXACT; a float is a lowering"). It
changes the meaning of `Xf` on the wire, so it is an IR MAJOR change. It
follows the build order of IR 4.0 (texture-sort plan, the 2026-10-19 row):
the work lands behind this switch, the switch is OFF by default, and a
separate RELEASE commit turns IR 6.0 on and regolds the wire goldens. Other
6.0 constructs may join that release (ruling S9), so this switch is named for
the wire version, not for the exact layer.

- OFF (the default): the evaluator computes in f64, as before, and the
  producers emit IR 5.x, byte-identical to the 5.x goldens.
- ON (`AITNA_IR6=1`, or `forced(True)` in a test): the evaluator computes
  with exact values (`aitna/exactnum.py`), and the producers emit IR 6.0.

The switch governs the VALUE LAYER and the WIRE together. (The 4.0 switch
governed the wire only.) The value layer cannot stay exact under a 5.x wire
without a regold: lowering an exact value rounds once where f64 arithmetic
rounds at each step, so the floats on a 5.x wire would change bits.

The release commit deletes this module and makes the ON behaviour the only
behaviour. The Rust twin is `aitna_core::ir6`.
"""
import contextlib
import os

_override = None


def enabled() -> bool:
    """True when the value layer is exact and the producers emit IR 6.0."""
    if _override is not None:
        return _override
    return os.environ.get("AITNA_IR6") == "1"


@contextlib.contextmanager
def forced(on: bool):
    """Set the switch for the body of a `with` block (tests only)."""
    global _override
    prev = _override
    _override = bool(on)
    try:
        yield
    finally:
        _override = prev


def wire_version():
    """The (major, minor) the producers emit now."""
    from . import ir
    return (6, 0) if enabled() else (ir.IR_MAJOR, ir.IR_MINOR)
