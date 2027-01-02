/** The list of the saved chats, in the place of the chat (`chats.js`). */
const el = (tag, className, text) => Object.assign(document.createElement(tag), { className, textContent: text ?? "" });

export function timeAgo(at, now = Date.now()) {
  const minutes = Math.floor((now - at) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  if (minutes < 24 * 60) return `${Math.floor(minutes / 60)} h ago`;
  const days = Math.floor(minutes / (24 * 60));
  return days < 14 ? `${days} ${days === 1 ? "day" : "days"} ago` : new Date(at).toISOString().slice(0, 10);
}

/**
 * Draw `infos` in `root`: first the chats of the open design `here`, then the others. `open(id)` and
 * `remove(id)` are the acts, and `now` is the id of the chat on screen.
 */
export function drawChats(root, infos, { now, here, kept, open, remove }) {
  const parts = [["This design", infos.filter((info) => info.path === here)], ["Other designs", infos.filter((info) => info.path !== here)]]
    .filter(([, some]) => some.length).map(([name, some]) => {
      const part = el("section", "chat-list-part");
      part.append(el("h3", "", name), drawPart(some, { now, open, remove, design: name !== "This design" }));
      return part;
    });
  root.replaceChildren(...(parts.length ? parts : [el("p", "chat-list-none", "No chats yet. Your next request starts one.")]),
    el("p", "chat-list-none", kept ? "The chats stay in this browser only." : "This browser keeps nothing: the chats are gone when the page closes."));
}

function drawPart(infos, { now, open, remove, design }) {
  const list = el("ul", "chat-list");
  for (const info of infos) {
    const row = el("li", "chat-list-row");
    const go = el("button", "chat-list-open");
    go.type = "button";
    go.append(el("strong", "", info.title || "A chat"),
      el("span", "", [design && info.design, info.model, timeAgo(info.changed)].filter(Boolean).join(" · ")));
    if (info.id === now) { row.classList.add("on"); go.setAttribute("aria-current", "true"); }
    go.onclick = () => open(info.id);
    const drop = el("button", "chat-list-drop", "delete");
    drop.type = "button";
    drop.setAttribute("aria-label", `delete the chat “${info.title}”`);
    // The first tap asks, and the second deletes.
    drop.onclick = () => { if (drop.dataset.sure) remove(info.id); else { drop.dataset.sure = "1"; drop.textContent = "sure?"; } };
    drop.onblur = () => { delete drop.dataset.sure; drop.textContent = "delete"; };
    row.append(go, drop);
    list.append(row);
  }
  return list;
}
