"""Aitna reference checker — parses and validates Aitna programs against the
operational semantics (references/aitna_operational_semantics.md).

Public API:
    check_text(src, name="<src>", library=False) -> CheckResult
    check_file(path, library=False) -> CheckResult
"""
from .checker import check_text, check_file, CheckResult, Diagnostic  # noqa: F401
