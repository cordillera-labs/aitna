/** One element with its class and its text. The text is a text node, never HTML. */
export const el = (tag, className, text) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
};
/** A button that does not send a form. */
export const button = (className, text, run) => {
  const node = el("button", className, text);
  node.type = "button";
  node.onclick = run;
  return node;
};
