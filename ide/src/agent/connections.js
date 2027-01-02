/**
 * The AI connections of the chat: the broker, the list, the wizard and the model picker, put together for `panel.js`.
 * `broker.js` holds the keys. Nothing here sees one.
 */
import { createBroker } from "./broker.js";
import { createConnectionsView } from "./connections-view.js";
import { createModelPicker } from "./model-picker.js";
import { createVia } from "./via.js";
import { createWizard } from "./connect-wizard.js";
import { AGENT_SETTINGS_KEY } from "./settings.js";
import { canReach, connectSources, unreachableMessage } from "./reach.js";
import { makeProvider } from "./providers.js";

const storage = () => { try { return window.localStorage; } catch { return null; } };

/**
 * @param {object} o
 * @param {HTMLElement} o.box  the place of the list
 * @param {HTMLElement} o.opener  the button with the model in use; `o.place` is the row that it stands in
 * @param {object} o.modal  the modal helpers of `main.js`
 * @param {function} o.changed  runs after each change
 * @param {function} o.opened  runs before the list opens
 */
export function installConnections({ box, opener, place, modal, changed, opened = () => {} }) {
  const via = createVia({ origin: location.origin });
  // The policy of this page, from the header of its own address (`reach.js`).
  const sources = fetch(location.pathname, { method: "HEAD" })
    .then((r) => connectSources(r.headers.get("content-security-policy"))).catch(() => null);
  const closed = async (baseUrl) => (canReach(await sources, baseUrl, location.origin) ? "" : unreachableMessage(baseUrl));
  const store = createBroker({ storage: storage(), via, origin: location.origin, closed, changed: () => { view.draw(); picker.draw(); changed(); } });

  const show = (on) => {
    if (on) { opened(); picker.close(false); }
    box.hidden = !on;
    view.draw();
  };
  const wizard = createWizard({ modal, store, via, done: (id) => { show(true); view.focusOn(id, ".conn-edit"); } });
  const view = createConnectionsView({ box, store, wizard, close: () => { show(false); opener.focus(); } });
  const picker = createModelPicker({ opener, place, store, wizard, manage: () => show(true) });
  window.addEventListener("storage", (event) => { if (event.key === AGENT_SETTINGS_KEY) store.reread(); });

  return {
    store, show, settings: () => store.settings(),
    /** For a request now: `{ provider, send, settings }`, or `{ refused }` with a text for the person. `send` has the form of `fetch`. */
    async live() {
      const settings = store.settings(), why = await store.trouble(settings.id);
      if (why) return { refused: why };
      return { settings, provider: makeProvider(settings), send: (_, { body, signal }) => store.send(settings.id, body, { signal }) };
    },
  };
}
