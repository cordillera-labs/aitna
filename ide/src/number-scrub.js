// The number that a drag writes. One step is one unit of the last digit in the text:
// 0.01 for `0.25`, 1 for `40`, 0.00001 for `1e-05`, 100000 for `1e5`. `fine` is ten times less.
export function scrubbed(raw, steps, fine = false) {
  const [digits, exponent = "0"] = raw.toLowerCase().split("e");
  const decimals = (digits.split(".")[1] || "").length - Number(exponent) + (fine ? 1 : 0);
  const value = Number(raw) + steps * Math.pow(10, -decimals);
  // the sum of two floats has digits below the step
  const clean = decimals >= 0 && decimals <= 100 ? +value.toFixed(decimals) : +value.toPrecision(12);
  return String(clean === 0 ? 0 : clean);
}
