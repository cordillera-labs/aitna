/** What the browser tests share to connect a model: the steps of the wizard, as a person does them. */
export const openList = async (page) => { if (await page.locator("#chat-setup").isHidden()) await page.click("#chat-settings-btn"); };
export const openWizard = async (page, provider) => {
  await openList(page);
  await page.click("#chat-setup .conn-add");
  if (provider) await page.click(`.connect-tile[data-provider="${provider}"]`);
};
export const nextStep = (page) => page.click(".connect-next");
export const atStep = (page, name) => page.waitForFunction((want) => document.querySelector(".connect-steps .now")?.textContent === want, name, { timeout: 20_000 });
export const wizardClosed = (page) => page.waitForSelector("#connect-modal-bg", { state: "hidden" });
/** From the step of the key to the end. */
export async function finishWizard(page, { model, name } = {}) {
  await nextStep(page);
  await atStep(page, "Model");
  if (model) {
    await page.fill(".connect-body .models-search", model);
    await page.keyboard.press("Enter");
  }
  await nextStep(page);
  await atStep(page, "Name");
  if (name) await page.fill("#connect-name", name);
  await nextStep(page);
  await wizardClosed(page);
}
/** A server with an address of its own. Its `/models` must answer. */
export async function addServer(page, { address, key = "", ...more }) {
  await openWizard(page, "custom");
  await page.fill("#connect-address", address);
  if (key) await page.fill("#connect-key", key);
  await finishWizard(page, more);
}
/** With no `remember` the box stays as the wizard gives it. */
export async function addCloud(page, { provider, key, remember, ...more }) {
  await openWizard(page, provider);
  await page.fill("#connect-key", key);
  if (remember !== undefined) await page.setChecked(".connect-check input", remember);
  await finishWizard(page, more);
}
/** Choose a model in the picker at the top of the chat. */
export async function pickModel(page, words) {
  await page.click("#chat-conn");
  await page.fill("#chat-picker .models-search", words);
  await page.waitForFunction((want) => document.querySelector("#chat-picker .models-row.at")?.textContent.includes(want), words);
  await page.keyboard.press("Enter");
  await page.waitForSelector("#chat-picker", { state: "hidden" });
}
