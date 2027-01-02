/**
 * Aitna syntax highlighting — a CodeMirror StreamLanguage over the same
 * lexicon aitna/vocab.py + the parser define (comments `#`, strings, the
 * unicode-with-ascii-twin operator set, statement keywords, builder heads,
 * sorts, constants). Keep the word sets in sync with the cheatsheet.
 */
import { StreamLanguage } from "@codemirror/language";

const KEYWORDS = new Set([
  "shape", "part", "param", "let", "anchor", "joint", "animate", "cinematic",
  "finish", "break", "import", "as", "map", "with", "index", "fn", "clip", "sequence", "rangeset", "loadout",
]);
const JOINTS = new Set(["hinge", "slide", "travel", "spin"]);
const CONNECT = new Set([
  "of", "to", "on", "about", "over", "in", "along", "at", "from", "count",
  "drive", "phase",
]);
const BUILDERS = new Set([
  "box", "cube", "cyl", "cone", "sphere", "prism", "disc", "annulus", "sector",
  "quad", "rect", "circle", "plane", "segment", "polyline", "catmull", "arc",
  "axis", "material", "sweep", "extrude", "revolve", "loft", "shell", "offset",
  "hull", "weld", "smin", "fill", "skin", "faces", "edges", "section", "bevel",
  "round", "mirror", "ring", "radial", "linear", "grid", "place", "panel",
  "fracture", "bridge", "chain", "planar", "cylindrical", "spherical",
  "conical", "tubular", "surf",
]);
const MODES = new Set(["loop", "pingpong", "once", "period", "rate", "ease"]);
const SORTS = new Set([
  "Solid", "Surface", "Path", "Frame", "Material", "Texture", "Ease",
  "ratio", "angle", "length", "int",
]);
const CONSTS = new Set([
  "pi", "tau", "phi", "euler", "plastic", "supergolden", "varpi",
  "true", "false", "π", "τ", "φ", "ℯ", "ϖ",
]);
const MATH = new Set([
  "cos", "sin", "tan", "asin", "acos", "atan", "atan2", "sqrt", "abs", "deg", "turns",
  "min", "max", "hash", "rand", "lerp", "clamp",
]);

const OPCHARS = "∪∩∖•∂∅√°◌@=<>*/+-|.,:";

export const aitnaLanguage = StreamLanguage.define({
  name: "aitna",
  startState: () => ({}),
  token(stream) {
    if (stream.match("#")) { stream.skipToEnd(); return "comment"; }
    if (stream.eatSpace()) return null;
    if (stream.match(/^"[^"\n]*"?/) || stream.match(/^'[^'\n]*'?/)) return "string";
    if (stream.match(/^\d+(\.\d+)?([eE][+-]?\d+)?/)) return "number";
    if (stream.match(/^\.\d+([eE][+-]?\d+)?/)) return "number";
    if (stream.match(/^[A-Za-zπτφℯϖ_][\w]*/)) {
      const w = stream.current();
      if (stream.match(/^\s*:/, false) && !SORTS.has(w) && !KEYWORDS.has(w)) {
        // a keyword-argument label (radius:, name:, drive:)
        return "propertyName";
      }
      if (KEYWORDS.has(w)) return "keyword";
      if (JOINTS.has(w)) return "keyword";
      if (BUILDERS.has(w)) return "typeName";
      if (SORTS.has(w)) return "className";
      if (MODES.has(w)) return "modifier";
      if (CONSTS.has(w)) return "atom";
      if (MATH.has(w)) return "function";
      if (CONNECT.has(w)) return "operatorKeyword";
      return "variableName";
    }
    if (stream.match("|>") || stream.match("->") || stream.match("..")) return "operator";
    const ch = stream.next();
    if (ch && OPCHARS.includes(ch)) return "operator";
    return null;
  },
  languageData: {
    commentTokens: { line: "#" },
  },
});
