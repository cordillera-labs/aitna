/** The window with the failure log (`failures.js`). The settings menu opens it, and the details of a failed call do. */
import { timeAgo } from "./chat-list.js";
import { button, el } from "./dom.js";
import { endText, toText, tryText, whoseCall } from "./failures.js";

export function createFailureLog({ failures, modal }) {
  const bg = el("div");
  bg.id = "failures-modal-bg";
  bg.hidden = true;
  const sheet = el("div", "pp-modal failures-modal"), title = el("div", "pp-modal-title", "Failure log"), head = el("div", "failures-head");
  title.id = "failures-title";
  sheet.setAttribute("aria-labelledby", title.id);
  const close = button("failures-close", "close", () => modal.hide(bg));
  const list = el("div", "failures-list");
  const copy = button("failures-copy", "copy", async () => {
    try { await navigator.clipboard.writeText(toText(failures.list())); copy.textContent = "copied"; } catch { copy.textContent = "the browser refused"; }
  });
  // The first tap asks, and the second deletes.
  const clear = button("failures-clear", "clear", () => { if (clear.dataset.sure) { failures.clear(); draw(); } else { clear.dataset.sure = "1"; clear.textContent = "sure?"; } });
  const rest = () => { delete clear.dataset.sure; clear.textContent = "clear"; copy.textContent = "copy"; };
  const actions = el("div", "pp-modal-actions");
  head.append(title, close);
  actions.append(copy, clear);
  sheet.append(head, el("p", "pp-modal-sub", "The last calls to an AI model that failed or needed a new try. The log stays in this browser. It has no key and no message of yours."), list, actions);
  bg.append(sheet);
  document.body.append(bg);
  modal.install(bg, () => modal.hide(bg));
  bg.addEventListener("click", (event) => { if (event.target === bg) modal.hide(bg); });

  /** `open` is the id of the record that stands open. */
  function draw(open = "") {
    rest();
    const records = failures.list();
    actions.hidden = !records.length;
    list.replaceChildren(...(records.length ? records.map((record) => {
      const row = el("details", `failures-row ${record.end}`), summary = el("summary"), tries = el("ol");
      row.open = record.id === open;
      summary.append(el("b", null, endText(record)),
        el("span", null, [timeAgo(record.at), whoseCall(record), record.who === "idea" && "an idea"].filter(Boolean).join(" · ")), el("span", null, record.model));
      tries.append(...record.tries.map((one) => el("li", null, tryText(one))));
      row.append(summary, tries, el("p", null, new Date(record.at).toLocaleString()));
      return row;
    }) : [el("p", "failures-none", "No call has failed.")]));
  }
  return { open(id) {
    draw(id);
    modal.show(bg, close);
    list.querySelector("details[open]")?.scrollIntoView({ block: "nearest" });
  } };
}
