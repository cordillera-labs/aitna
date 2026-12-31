"""Read the pages of `docs/language/`. `check.py` and `pictures.py` both use this.

A page is `docs/language/SECTION/NAME.md`:

    ---
    title: Wood grain
    summary: one sentence, which the index shows
    heads: rings frame                 # the built-in heads that this page is the home of
    also: walnut, oak, end grain       # the words that an author of another tool would search
    ---

Its first `aitna` block is THE PROGRAM: complete, and the source of the picture. Later blocks:

    ```aitna              with a `shape`: a complete program. Without one: lines that go at
                          the end of the shape of THE PROGRAM. A `part X =` or a `finish X with:`
                          replaces the statement there that starts with the same words.
    ```aitna warns CODE   as `aitna`, for a correct program on which the tools report CODE.
    ```aitna wrong        one mistake on each line, `line   # CODE: the repair`. Each line alone
                          goes into THE PROGRAM, and the tools must then report CODE.
    ```aitna wrong CODE   one mistake that needs more than a line. With a `shape`, a complete program.
    ```aitna file PATH    another file, `PATH`, beside each program of the page, for an `import`.

`picture: none` in the header is for a page that has nothing to show. The header can have `codes:`, the codes that it explains in its
text with no program, such as an image that does not load.
"""
import hashlib
import re
from pathlib import Path
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "docs/language"
SECTIONS = ("start", "shapes", "combine", "place", "motion", "materials", "controls", "export",
            "together", "errors")
KEYS = ("title", "summary", "heads", "also")
SHAPE = re.compile(r"^\w+ = shape \{", re.M)
FENCE = re.compile(r"^```([^\n]*)\n(.*?)^```$", re.M | re.S)
WRONG = re.compile(r"^(.*?\S)\s+# ([EWINS]-[A-Z0-9-]+): \S")


class Program(NamedTuple):
    page: str      # `materials/wood.md`
    line: int      # of the block, or of the mistake
    source: str
    code: str      # what the tools must report; "" for nothing
    right: bool    # a correct program: it builds, and CODE is the only message
    files: dict    # the other files of the page: a path beside the program -> its text


class Page(NamedTuple):
    name: str
    text: str
    head: dict     # the header: `title`, `summary`, `heads` as a list, `also` as a list
    body: str
    blocks: list   # (line, info, code)

    @property
    def program(self):
        return next((code for _, info, code in self.blocks if info == "aitna"), "")

    @property
    def files(self):
        out = {info[len("aitna file "):]: code for _, info, code in self.blocks if info.startswith("aitna file ")}
        for path in out:
            if not re.fullmatch(r"(\w+/)*\w+\.aitna", path):
                raise SystemExit(f"{self.name}: `{path}` is no path of a file beside the program")
        return out

    @property
    def has_picture(self):
        return self.head.get("picture") != "none"

    @property
    def picture(self):
        """The picture of THE PROGRAM: `images/materials-wood.webp`."""
        return DOCS / "images" / (self.name[:-3].replace("/", "-") + ".webp")


def read(path):
    text = path.read_text()
    found = re.match(r"---\n(.*?)\n---\n", text, re.S)
    if not found:
        raise SystemExit(f"{path}: no header between two lines `---`")
    head = dict(re.findall(r"^(\w+): *(.*)$", found[1], re.M))
    head["heads"] = head.get("heads", "").split()
    head["codes"] = head.get("codes", "").split()
    head["also"] = [w.strip() for w in head.get("also", "").split(",") if w.strip()]
    blocks = [(text.count("\n", 0, m.start()) + 1, m[1].strip(), m[2]) for m in FENCE.finditer(text)]
    return Page(path.relative_to(DOCS).as_posix(), text, head, text[found.end():], blocks)


def pages():
    """Every page, in the order of the index."""
    out = [read(p) for p in DOCS.glob("*/*.md")]
    for page in out:
        if page.name.split("/")[0] not in SECTIONS:
            raise SystemExit(f"{page.name}: no such section; the sections are {', '.join(SECTIONS)}")
    return sorted(out, key=lambda p: (SECTIONS.index(p.name.split("/")[0]), p.name))


def inside(program, lines, replace=False):
    """THE PROGRAM with `lines` at the end of its last shape. With `replace`, a line `part X =`,
    `finish X with:` or `break X with:` takes the place of the statement that starts with the same words."""
    if replace:
        for start in re.findall(r"^(?:part \w+ =|finish [\w.]+ with:|break \w+ with:)", lines, re.M):
            # the statement goes on in the lines that are indented more than its first line
            program = re.sub(rf"^( *){re.escape(start)}.*\n(?:\1 .*\n)*", "", program, flags=re.M)
    body, brace, _ = program.rstrip().rpartition("}")
    return f"{body}  {lines.strip()}\n{brace}\n"


def programs(page):
    """Each program that the page shows, and one for each mistake."""
    for line, info, code in page.blocks:
        if info == "aitna" or info.startswith("aitna warns "):
            source = code if SHAPE.search(code) else inside(page.program, code, True)
            yield Program(page.name, line, source, info[len("aitna warns "):], True, page.files)
        elif info.startswith("aitna wrong "):
            source = code if SHAPE.search(code) else inside(page.program, code, True)
            yield Program(page.name, line, source, info[len("aitna wrong "):], False, page.files)
        elif info == "aitna wrong":
            for i, row in enumerate(code.splitlines(), line + 1):
                if row.strip():
                    found = WRONG.match(row)
                    if not found:
                        raise SystemExit(f"{page.name}:{i}: a mistake is `line   # CODE: the repair`")
                    yield Program(page.name, i, inside(page.program, found[1]), found[2], False, page.files)


def write(folder, name, source, files):
    """The program as `folder/name`, with the other files of its page beside it."""
    for path, text in {**files, name: source}.items():
        (folder / path).parent.mkdir(parents=True, exist_ok=True)
        (folder / path).write_text(text)
    return folder / name


def digest(page, shot):
    """What a picture depends on: the program, the files that it can import, and the camera."""
    files = "".join(f"\n{path}\n{text}" for path, text in page.files.items())
    return hashlib.sha256(f"{page.program}{files}\n{sorted(shot.items())}".encode()).hexdigest()[:16]
