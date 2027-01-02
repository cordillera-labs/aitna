/**
 * The decals over the look of their host, which can be a number, a raster or a pattern. The formula is in
 * `rust/aitna-wasm/src/realize/masks.rs`: the masks hold which part of a pixel each material of the decals shows, and
 * two rows of numbers hold the look of each material.
 *
 * `uv` is the attribute of the masks, and `"uv"` says that the host has no texture. `rows` and `masks` are counts, and
 * `names` has the samplers. The answer is a list of `[chunk, text]`: each text goes before the chunk that reads its
 * channel.
 */
export function markTexts({ uv, rows, masks, names }) {
  const count = rows / 2;
  const each = (n, line) => Array.from({ length: n }, (_, i) => line(i)).join("\n");
  // the sum over the materials of the mask times the look
  const sum = (row, part) => Array.from({ length: count }, (_, i) => `aitnaW[${i}] * aitnaMarkRows[${2 * i + row}].${part}`).join(" + ");
  const paint = (name, part) => (names.includes(name) ? ` + texture2D(${name}, vAitnaMark).${part}` : "");
  return [
    ["common", /* glsl */ `varying vec2 vAitnaMark;
uniform vec4 aitnaMarkRows[${rows}];
${names.map((n) => `uniform sampler2D ${n};`).join("\n")}
float aitnaW[${count}], aitnaKeep_;`],
    ["alphamap_fragment", /* glsl */ `${each(masks, (i) => `vec3 aitnaM${i} = texture2D(aitnaMask${i}, vAitnaMark).rgb;`)}
aitnaKeep_ = 1.0;
${each(count, (i) => `aitnaKeep_ -= aitnaW[${i}] = aitnaM${Math.floor(i / 3)}.${"xyz"[i % 3]};`)}
aitnaKeep_ = max(aitnaKeep_, 0.0);
diffuseColor.rgb = aitnaKeep_ * diffuseColor.rgb + ${sum(0, "rgb")}${paint("aitnaMarkColour", "rgb")};`],
    ["metalnessmap_fragment", `roughnessFactor = aitnaKeep_ * roughnessFactor + ${sum(0, "a")}${paint("aitnaMarkGloss", "g")};`],
    ["normal_fragment_begin", `metalnessFactor = aitnaKeep_ * metalnessFactor + ${sum(1, "a")}${paint("aitnaMarkGloss", "b")};`],
    // A decal lies flat over the bumps of its host. On a host with none, the normal map is that of the decals.
    ...(uv === "uv" ? [] : [["clearcoat_normal_fragment_begin", /* glsl */ `normal /= max(dot(normal, nonPerturbedNormal), 1e-3);
normal = normalize(mix(nonPerturbedNormal, normal, aitnaKeep_));`]]),
    ["lights_physical_fragment", `totalEmissiveRadiance = aitnaKeep_ * totalEmissiveRadiance + ${sum(1, "rgb")}${paint("aitnaMarkLight", "rgb")};`],
  ];
}
