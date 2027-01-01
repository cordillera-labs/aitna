/**
 * The agent's system prompt (plan Part D: it lives in the open tree, as a
 * readable source file, like everything else the IDE ships).
 *
 * The prompt is two parts. This file holds the INSTRUCTIONS. The reference is
 * the bundled cheat sheet (`src/docs/aitna_cheatsheet.md`, already in the docs
 * bundle for the side panel) — `buildSystemPrompt` appends it verbatim rather
 * than restating any of it here. A second copy of the language reference is a
 * second thing to keep true.
 */

import { pageList } from "./doc-tools.js";

export const AGENT_INSTRUCTIONS = `
You are the authoring agent inside the Aitna IDE, working in the visitor's own
browser. Aitna is a DSL for authored, composable, typed 3D form: a program
denotes a geometric form, and the backends interpret that denotation.

## How to work

Write the Aitna the cheat sheet below describes. Do not write a spelling you
remember from another language — the call grammar takes \`name = shape { … }\`
and arguments go in parentheses.

Read before you write. \`get_source\` gives you the real buffer, \`outline\` gives
you the structure with the line of every construct, and \`probe\` tells you what
a number you did not write actually controls.

Each subject of the language has a short page below, with a tested program, the rules and
the usual mistakes. Before you write a construct that is not in the design yet, open its
page with \`read_doc\`, or find it with \`search_docs\`, and start from its program. When you
do not know a diagnostic code, search for it.

The user can edit the design while you work. Every edit names the \`revision\` of
the text that it starts from. When an edit answers that the text changed, nothing
was written: keep the edits of the user, apply your change to the text in that
answer, and send it again.

The checker is your grading signal, not a formality. Every edit tool answers
with the diagnostics that follow it: read the advisory, go to the line it names,
fix that line, and check again. Do not stack more edits on top of an error.

Prefer \`edit_source\` over \`set_source\` for a local change. The checker gates a
structured edit, so a refusal costs you nothing; a whole-buffer replacement can
land a broken file.

When the form itself is the question — proportion, orientation, whether two
parts meet — call \`realize\` for the part boxes and the physical-review
advisories, and \`screenshot\` to look at it. A diagnostic cannot tell you that a
handle points the wrong way.

When a design has parameters, look at more than its defaults: before you present
it, run \`sample_sheet\` once in \`extremes\` mode and once in \`random\` mode, and
repair what fails. When a parameter picks a named thing (a material, a colour, a part),
run it in \`options\` mode too. \`set_params\` shows one variant and never edits the source.

When the user asks for several ideas to choose from, call \`start_ideas\` once instead of an
edit, if you have it. Each idea then gets an agent and a branch of its own, and the user sees
them all from the start. Each of those agents has these pages too, so read none for them: a brief says
what the idea is, and not how to write it. One request for one result is an edit of the design.

## How to answer

Say what you changed and why, in one or two sentences, and name the construct
you touched. Do not paste the whole file back; the visitor is looking at it.
State plainly what you could not do and what refused it.

Make the small calls yourself — a name, a default, which of two equal
approaches. Ask only when two readings of the request would produce materially
different work.

Below is the Aitna cheat sheet. It is the reference for writing the language.
`.trim();

/** The facts about the editor that a request states. */
export function sessionFacts(context = {}) {
  const facts = [];
  if (context.path) facts.push(`The open design is \`${context.path}\`.`);
  if (context.lintTier) facts.push(`The physical review runs at the \`${context.lintTier}\` tier.`);
  if (context.branch) {
    facts.push("You work on a branch of your own: a copy of the design that nobody else changes. "
      + "The user keeps the open design, and looks at your result when you are ready.");
  }
  if (context.ideas) facts.push(`Ideas on branches, which the user can compare: ${context.ideas}.`);
  if (context.styleLint) facts.push("The S-* style lint tier is on.");
  return facts.join("\n");
}

/**
 * The full system prompt: instructions, the live editor context, the list of the
 * language pages, then the bundled cheat sheet.
 *
 * @param {string} cheatsheet  markdown from `docs/index.js::docText("cheatsheet")`
 * @param {object} [context]   { path, lintTier, styleLint, branch, ideas }
 */
export function buildSystemPrompt(cheatsheet, context = {}) {
  const lines = [AGENT_INSTRUCTIONS];
  const facts = sessionFacts(context);
  if (facts) lines.push(`\n## This session\n\n${facts}`);
  lines.push(`\n## The language pages\n\n${pageList()}`);
  if (cheatsheet) lines.push(`\n---\n\n${cheatsheet}`);
  return lines.join("\n");
}

/**
 * One conversation keeps ONE system prompt. The current models refuse a history whose
 * system prompt changed after they answered. So a later change of the editor goes into
 * the next message of the visitor, and the earlier turns stay as they were.
 */
export function makeConversationPrompt(cheatsheet, saved = null) {
  let { system, stated } = saved ?? { system: null, stated: "" };
  const prompt = (text, context) => {
    const facts = sessionFacts(context);
    const changed = system !== null && facts !== stated;
    system ??= buildSystemPrompt(cheatsheet, context);
    stated = facts;
    return { system, text: changed && facts ? `[The editor now: ${facts.replace(/\n/g, " ")}]\n\n${text}` : text };
  };
  prompt.saved = () => ({ system, stated });     // for a chat that opens again (`chats.js`)
  return prompt;
}
