/**
 * Does a model take pictures, when the list of its provider does not say? OpenAI, Groq, Cerebras, Together AI, Gemini and NVIDIA
 * send no such fact. Each rule has its source: the official documentation, read in a search result in January 2027. A model with
 * no rule is "not stated", and the editor says so. The word of a provider always wins over this table.
 */
const RULES = [
  // The name says it.
  [/(^|[-_/])(vl|vlm|vision|omni)([-_.:]|$)|pixtral|llava/, true],
  // The model card of gpt-oss. inference-docs.cerebras.ai, "Cerebras Inference on Hugging Face": text input only.
  [/(^|\/)gpt-oss/, false],
  // developers.openai.com/api/docs/models: "All latest OpenAI models support text and image input".
  [/^(openai\/)?gpt-6/, true],
  // The list of Anthropic says it itself (`capabilities.image_input`). This is for the same models at another provider.
  [/(^|\/)claude-/, true],
  // ai.google.dev: the Gemini models understand images. docs.cloud.google.com, "Image understanding", lists Gemini 4.
  [/^(google\/)?gemini-\d/, true],
  // docs.x.ai/developers/models/grok-4.7: "text, image -> text".
  [/^(x-ai\/)?grok-4[.-]7/, true],
  // api-docs.deepseek.com, "Vision" and "Messages API".
  [/^deepseek-flash/, true],
  [/(^|\/)deepseek-v4-pro/, false],
  // console.groq.com/docs/vision and inference-docs.cerebras.ai/capabilities/image-inputs.
  [/(^|\/)qwen-?3\.8-27b/, true],
  // The model cards at build.nvidia.com: "Input Type(s): Text".
  [/(^|\/)nemotron-3-(ultra|super)/, false],
];

/** true, false, or null for "not stated". */
export function knownSight(id) {
  const name = String(id).toLowerCase();
  return RULES.find(([pattern]) => pattern.test(name))?.[1] ?? null;
}
