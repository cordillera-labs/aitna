/** The prices that this page knows. OpenRouter states the cost of each call itself. */

/**
 * Model ids and list prices (USD per million tokens), 2026-12. The first row is the
 * default. `long` is the price of a request whose prompt is above `long.above`
 * tokens. Prices drive the running spend estimate only. They never change what the
 * page sends.
 */
export const ANTHROPIC_MODELS = [
  { id: "claude-sonnet-5-6", label: "Claude Sonnet 5.6", input: 2, output: 10 },
  { id: "claude-opus-5-6", label: "Claude Opus 5.6", input: 4, output: 20 },
  { id: "claude-haiku-5-5", label: "Claude Haiku 5.5", input: 0.10, output: 0.50,
    long: { above: 100_000, input: 0.50, output: 2.50 } },
];

/**
 * The listed model for a stored id: the id itself, or the current model of the same
 * family. A record that a browser saved earlier thus continues to work, and the
 * spend limit keeps a price.
 */
export function currentAnthropicModel(id) {
  if (ANTHROPIC_MODELS.some((m) => m.id === id)) return id;
  const family = ["opus", "haiku"].find((name) => String(id).includes(name)) || "sonnet";
  return ANTHROPIC_MODELS.find((m) => m.id.includes(family)).id;
}
