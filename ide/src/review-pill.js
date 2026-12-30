/**
 * The pill of an answer with `not_run` rows. A row with the reason `tier` names a check that this level does not
 * do: that is a fact and no fault, so alone it has no warning colour. Each other row is a check that gave no answer.
 */
const AT_THIS_LEVEL = {
  "W-CLASH": "joints not tested at this level",
  "W-OVERLAP": "overlaps not measured at this level",
};

export function missedPill(rows) {
  const faults = rows.filter((n) => n.reason !== "tier");
  const title = [...faults, ...rows.filter((n) => n.reason === "tier")]
    .map((n) => `${n.code} (${n.reason}): ${n.msg}`).join("\n\n");
  if (faults.length)
    return { className: "pill warn", text: `⚠ ${faults.length} check${faults.length > 1 ? "s" : ""} incomplete`, title };
  const text = rows.length === 1 && AT_THIS_LEVEL[rows[0].code]
    || `${rows.length} check${rows.length > 1 ? "s" : ""} not done at this level`;
  return { className: "pill", text, title };
}
