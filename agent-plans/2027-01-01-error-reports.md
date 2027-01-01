# Error reports: the agent sees the failures, and a person can choose to send them

Status: **direction from the user (2027-01-01), design UNRATIFIED, not built.**

## The problem

A call to a model can fail: a broken connection, a busy provider, a refused request. Today the chat shows
the failure to the person, and nobody else gets it. The agent does not know that a call failed before its
turn. The maintainers do not know which provider fails, or how often.

There is a second need. An agent that works with Aitna finds defects: a wrong diagnostic, a tool that
fails, a page of the docs that does not answer. It has no place to write that down.

## Part 1: one log of failures in the browser

The editor keeps the last 50 failures in the browser. One record has:

| Field | Example |
|---|---|
| `at`, `build` | the time, and the version of the editor |
| `kind` | `model-call`, `tool`, `compile-crash`, `render` |
| `provider`, `model` | `openrouter`, and the name of the model. For a server of the person: only `own server` |
| `status` | `429`, or `0` when no answer came |
| `cause` | one name of a closed list: `broke`, `busy`, `no-credit`, `bad-key`, `no-tools`, `too-long`, `other` |
| `tries`, `after_ms` | how many tries, and the time until the failure |
| `text` | the text of the provider. It stays in the browser, and no report has it unless the person sees it first |

The record never has a key, a request, an answer, a source, or the address of a server of the person.

## Part 2: the agent reads the log

A tool `recent_problems` gives the records of this design. The text of a provider is data from outside, so
the tool marks it as a quotation. The agent cannot read a failure while its own model does not answer. It
reads it at the next turn that works, or an agent on another model reads it.

## Part 3: the agent writes feedback

A tool `report_problem` takes `title`, `what_happened`, `expected`, and optionally the smallest program that
shows it. The result is a draft in the chat. **The agent cannot send it.** The person reads the whole text,
can change it, and presses "send" or "delete". A program is in the draft only if the person leaves it in.

The reason: a page that an agent reads can ask the agent to send something out. A button that only a person
can press closes that way.

## Part 4: reports that send themselves, only after a yes

- The setting is **off**. The editor asks one time, after a failure, in one line, and never again after a "no".
- A report has the fields of Part 1 without `text`. The settings show the exact next report.
- There is no identifier of the person or of the browser. The receiver does not store the network address.
- The receiver keeps counts for each day, `provider`, `model`, `cause` and `build`. It deletes the single
  records after 30 days.
- The policy of the page (`connect-src`) gets one more address, and only while the setting is on.

## Order of the work

1. Part 1 and the tool of Part 2. They need no server.
2. Part 3, with "copy the text" and "open an issue" in place of "send". It needs no server too.
3. Part 4, and the "send" of Part 3, after the decision about the receiver.

## Open questions

1. Who runs the receiver, and where? It is the first place where the editor sends something to the project.
2. Does a report name the model, or only the provider? The advice is both: a fault is mostly of one model.
