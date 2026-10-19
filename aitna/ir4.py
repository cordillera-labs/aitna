"""The IR 4.0 DEVELOPMENT SWITCH (texture-sort plan, R16 and the 4.0 build order).

Ruling R16 puts every incompatible wire change of the texture thread in ONE
release commit, the first 4.0 emission. Until that commit, the work lands
behind this switch, and the switch is OFF by default:

- OFF: both producers emit 3.x, byte-identical to the 3.x goldens. A value that
  3.x cannot carry (a `TexOp`, a stated `filter: nearest`, a decode that is not
  the one the slot implies) is a compile ERROR, never a silent drop.
- ON (`AITNA_IR4=1`, or `forced(True)` in a test): the producers emit 4.0.

The release commit deletes this module and makes the ON behaviour the only
behaviour. The Rust twin is `aitna_core::ir4`.

The switch governs the WIRE only. The value layer (the evaluator, the
realizers) always holds the 4.0 values; the 3.x emitter lowers them.
"""
import contextlib
import os

_override = None


def enabled() -> bool:
    """True when the producers emit IR 4.0."""
    if _override is not None:
        return _override
    return os.environ.get("AITNA_IR4") == "1"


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
    return (4, 0) if enabled() else (ir.IR_MAJOR, ir.IR_MINOR)


class Ir3Unrepresentable(ValueError):
    """A value the 3.x wire cannot carry, met while the switch is OFF."""
