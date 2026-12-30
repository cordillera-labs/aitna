/**
 * The revisions of the program text, so that an agent never writes over a text that it did not
 * read. A person and an agent, or two agents, work on one design at the same time.
 *
 * `get_source` gives a revision with the text. Each tool that writes the text names the revision
 * that its change starts from. The editor writes only when that is still the text on screen.
 * Otherwise nothing changes, and the answer holds the present text and what changed since.
 *
 * This module is PURE. The revision is a key of the content, so an undo makes an old one valid again.
 */
import { textKey } from "../history/history.js";

const KEPT = 60;                   // the texts that an answer can compare with

export function createRevisions() {
  const texts = new Map();         // revision -> text, oldest first
  /** The revision of `text`. `place` names the design and the file that hold it. */
  function of(place, text) {
    const revision = textKey(`${place}\n${text}`).split("-")[1];
    texts.delete(revision);
    texts.set(revision, text);
    if (texts.size > KEPT) texts.delete(texts.keys().next().value);
    return revision;
  }
  return {
    of,
    /** null when `revision` is the text now. Otherwise the present text, for the answer. */
    conflict(revision, place, text) {
      const before = texts.get(revision);
      const now = of(place, text);
      return now === revision ? null : { revision: now, source: text, before };
    },
  };
}
