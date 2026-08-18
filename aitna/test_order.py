"""Seeded case-order shuffle for a suite's OWN case list.

A suite holds its cases in a literal list, dict, or tuple, and runs them in the
order the author wrote them. That order is a hidden contract: a case that leaks
state — a module global, a memo, a monkey-patch it forgets to undo — passes only
because the case it damages runs before it.

This module permutes such a table from ONE seed per process, and prints that
seed. The design target is a shuffle that can be the DEFAULT, not only a
diagnostic flag:

  * one seed for the whole run, so a run replays with one number;
  * the order line prints in EVERY mode, so a red log reproduces itself with no
    other record of how it ran;
  * a pinned seed to bisect a failure;
  * per-table permutation from `Random(seed)`, so a new table does not move the
    permutation of the tables beside it;
  * the cost is one list copy and one shuffle per table.

`AITNA_TEST_SHUFFLE` selects the mode:

    AITNA_TEST_SHUFFLE=off      source order (the order the author wrote)
    AITNA_TEST_SHUFFLE=fresh    a new seed from the entropy pool, printed
    AITNA_TEST_SHUFFLE=SEED     that seed — replays a `fresh` run exactly

`DEFAULT_MODE` below holds the mode when the variable is absent. Move it from
`off` to `fresh` to shuffle every run; nothing else changes.

    AITNA_TEST_SHUFFLE=7 python3 -m aitna.run_tests
    AITNA_TEST_SHUFFLE=7 python3 -m aitna.bpy.test_eval

The shuffle permutes the cases INSIDE one suite. `aitna.tests --order=` permutes
the suites themselves.
"""
import os
import random

MODE_ENV = "AITNA_TEST_SHUFFLE"

# The mode when MODE_ENV is absent. `off` keeps the historical order.
DEFAULT_MODE = "fresh"

_OFF = ("off", "0", "no", "none", "source")
_FRESH = ("fresh", "random", "1", "yes", "on")

_seed = None            # the seed for this process, None when the shuffle is off
_resolved = False
_announced = False


def seed():
    """The seed for this process, or None when the shuffle is off.

    Resolved ONCE. Every table in the process reads the same seed, so the run
    replays from the one number the header prints.
    """
    global _seed, _resolved
    if _resolved:
        return _seed
    raw = (os.environ.get(MODE_ENV) or DEFAULT_MODE).strip().lower()
    if raw in _OFF:
        _seed = None
    elif raw in _FRESH:
        _seed = random.SystemRandom().randrange(2 ** 32)
    else:
        try:
            _seed = int(raw)
        except ValueError:
            raise SystemExit(f"{MODE_ENV}={raw!r}: expected off, fresh, or an "
                             "integer seed")
    _resolved = True
    return _seed


def header():
    """Print the case-order line once per process, in every mode."""
    global _announced
    if _announced:
        return
    _announced = True
    s = seed()
    if s is None:
        print(f"CASE ORDER: source order ({MODE_ENV}=off)", flush=True)
    else:
        print(f"CASE ORDER: shuffle seed {s} — replay this run with "
              f"{MODE_ENV}={s}", flush=True)


def cases(items, label=""):
    """Return the cases as a list, permuted when the shuffle is on.

    `items` is any iterable of cases — pass `d.items()` for a dict table.
    `label` names the table, for a caller that wants it in its own output.
    """
    header()
    rows = list(items)
    s = seed()
    if s is not None:
        random.Random(s).shuffle(rows)
    return rows
