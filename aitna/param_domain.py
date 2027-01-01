"""Does a caller hold the contract of a shape's params (AF-31)? A value outside the kind, the
declared domain or a `where` of the shape is `E-CONSTR` (opsem section 11). The checker asks
where the argument is a constant, the evaluator when it builds the instance. The checker
judges the defaults, so a call that gives no value asks nothing here.

The Rust twins are `param_domain.rs` and `param_fault.rs` in `rust/aitna-core/src/`.
"""
import decimal

# A value may miss a bound by this much, relative to the bound, and at least by this much: a
# clip computes the last key of `lo..hi`, and a JSON number is an f64.
SLACK = 1e-9


def _near(a, b):
    return abs(a - b) <= SLACK * max(abs(a), abs(b), 1.0)


def shown(v):
    """A number as a message shows it: 6 significant digits, with no exponent."""
    text = format(decimal.Decimal(repr(float(f"{float(v):.5e}"))), "f")
    return text[:-2] if text.endswith(".0") else text


def fault(kind, bounds, v):
    """Why `v` is no value of a param, or None. `bounds` is None, `("range", lo, hi)` or
    `("choice", [value, …])`."""
    v, kind = float(v), (kind or "").lower()
    if kind in ("count", "index") and (not _near(v, round(v)) or v < -SLACK):
        return f"a {kind} must be a whole number of 0 or more"
    if kind == "length" and v < -SLACK:
        return "a length must be 0 or more"
    if kind == "bool" and not _near(v, 0.0) and not _near(v, 1.0):
        return "a bool must be true or false"
    if bounds is None:
        return None
    if bounds[0] == "choice":
        if any(_near(float(x), v) for x in bounds[1]):
            return None
        return f"its choices are {', '.join(shown(x) for x in bounds[1])}"
    a, b = float(bounds[1]), float(bounds[2])
    lo, hi = min(a, b), max(a, b)
    if lo <= v <= hi or _near(v, lo) or _near(v, hi):
        return None
    return (f"its domain is {shown(a)}..{shown(b)}. If the param takes any value, "
            f"declare it with no `in`")


def param_text(shape, param, v, why):
    return f"param `{param}` of shape `{shape}` is {shown(v)}, but {why}"


def where_text(shape, values):
    """`values` are the params that the `where` reads, by name."""
    at = ", ".join(f"{n} = {shown(v)}" for n, v in values)
    return f"a `where` of shape `{shape}` is false at {at}"
