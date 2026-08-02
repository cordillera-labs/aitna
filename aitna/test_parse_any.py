"""Regression suite for `aitna.parse_any` — the dialect-tolerant front end that
tries the POST-freeze parser first, falls back to PRE-freeze for a legacy-only
spelling, and (when BOTH reject) must surface the POST-freeze diagnosis under a
PRE-freeze-compatible exception TYPE (RESEARCH: r44 blind-author round — every
failure was unreadable because the fallback silently re-diagnosed under the
RETIRED pre-freeze grammar; see `aitna/parse_any.py`'s docstring).

Stdlib-only. Run: `python3 -m aitna.test_parse_any`.
"""
from __future__ import annotations

import sys
import unittest

from aitna import parse_any
from aitna.parser import ParseError as PreParseError
from aitna.lexer import LexError as PreLexError


POST_ONLY = """asset = shape {
  # a post-freeze comment — the pre-freeze lexer cannot read `#`
  part p = cube(1)
}
"""

PRE_ONLY = """asset = shape {
  -- a pre-freeze comment — post-freeze reads `--` as subtraction, not a comment
  part p = cube(1)
}
"""

# `#`-commented (post-freeze-readable) source with a genuine post-freeze DEFECT
# elsewhere (an unclosed call). Both parsers reject it, but for DIFFERENT
# reasons: post-freeze diagnoses the real defect; pre-freeze never gets past
# the `#` it doesn't understand and complains about that instead.
BOTH_FAIL_GENUINE_DEFECT = """asset = shape {
  # a comment
  part p = cube(1
}
"""

# a genuinely PRE-freeze-dialect source (juxtaposed calls, no `#`/`--` at all
# here) whose real defect is a required clause the PRE-freeze parser checks
# in-line (`finish` needs `with:`). Post-freeze dies immediately on the first
# juxtaposed call — long before reaching `finish` — so pre-freeze's LATER,
# on-target diagnosis must win (checker.py's `check_text` pattern-matches this
# exact message to mint `E-FINISH-NOWITH`).
BOTH_FAIL_PRE_FREEZE_DIALECT_WINS = """thing = shape {
  part slab = box (-1,-1,-0.1) (1,1,0.1)
  finish slab
}
"""


class ParseAnyTests(unittest.TestCase):
    def test_post_freeze_only_source_parses(self):
        nodes = parse_any.parse(POST_ONLY)
        self.assertTrue(nodes)

    def test_pre_freeze_only_source_falls_back(self):
        # the post-freeze parser can't read `--`; the fallback to pre-freeze
        # must still succeed (legacy-corpus compatibility during migration).
        nodes = parse_any.parse(PRE_ONLY)
        self.assertTrue(nodes)

    def test_both_fail_raises_legacy_exception_type(self):
        # both parsers reject BOTH_FAIL_GENUINE_DEFECT — the raised exception
        # must still be the PRE-freeze-compatible type every existing caller
        # catches (`except (aitna.parser.ParseError, aitna.lexer.LexError)`).
        with self.assertRaises((PreParseError, PreLexError)) as ctx:
            parse_any.parse(BOTH_FAIL_GENUINE_DEFECT)
        self.assertIsInstance(ctx.exception, PreParseError)

    def test_both_fail_reports_the_post_freeze_message(self):
        # the message must be the POST-freeze parser's TRUE diagnosis (the
        # unclosed call), never the pre-freeze parser's "unexpected character
        # '#'" complaint about a comment marker it doesn't understand.
        with self.assertRaises((PreParseError, PreLexError)) as ctx:
            parse_any.parse(BOTH_FAIL_GENUINE_DEFECT)
        msg = str(ctx.exception)
        self.assertNotIn("#", msg)
        self.assertIn("'}'", msg)

    def test_hash_commented_source_with_genuine_error_reports_that_error(self):
        # same source as above, phrased as the r44 scenario directly: a `#`
        # comment plus a real defect must NOT report a comment complaint.
        with self.assertRaises((PreParseError, PreLexError)) as ctx:
            parse_any.parse(BOTH_FAIL_GENUINE_DEFECT)
        msg = str(ctx.exception).lower()
        self.assertNotIn("character '#'", msg)
        self.assertNotIn("comment", msg)

    def test_pre_freeze_dialect_defect_still_wins_when_it_diagnoses_further(self):
        # the flip side: a real pre-freeze-dialect file must keep PRE-freeze's
        # diagnosis when pre-freeze gets further into the source than
        # post-freeze does (post-freeze dies on the first juxtaposed call).
        with self.assertRaises(PreParseError) as ctx:
            parse_any.parse(BOTH_FAIL_PRE_FREEZE_DIALECT_WINS)
        self.assertIn("finish needs a material", str(ctx.exception))


if __name__ == "__main__":
    unittest.main(verbosity=2, argv=sys.argv[:1])
