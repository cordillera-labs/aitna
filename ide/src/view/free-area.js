/**
 * The part of the viewport that no control covers.
 *
 * `covers` are rectangles { left, top, right, bottom } in pixels of the viewport. The answer is the rectangle
 * between them that shows a model of `aspect` (width / height on screen) at the largest size.
 */
const GAP = 8;                       // pixels between a control and the model

export function freeArea(width, height, covers, aspect = 1) {
  const near = covers.map((c) => ({ left: c.left - GAP, top: c.top - GAP, right: c.right + GAP, bottom: c.bottom + GAP }))
    .filter((c) => c.left < width && c.right > 0 && c.top < height && c.bottom > 0);
  const inside = (list, end) => [...new Set(list)].filter((v) => v >= 0 && v <= end);
  const lefts = inside([0, ...near.map((c) => c.right)], width), rights = inside([width, ...near.map((c) => c.left)], width);
  const tops = inside([0, ...near.map((c) => c.bottom)], height), bottoms = inside([height, ...near.map((c) => c.top)], height);
  let best = { left: 0, top: 0, right: width, bottom: height }, most = 0, room = 0;
  for (const left of lefts) for (const right of rights) for (const top of tops) for (const bottom of bottoms) {
    const size = Math.min((right - left) / aspect, bottom - top);
    const area = (right - left) * (bottom - top);
    if (right <= left || size < most || (size === most && area <= room)) continue;
    if (near.some((c) => c.left < right && c.right > left && c.top < bottom && c.bottom > top)) continue;
    most = size;
    room = area;
    best = { left, top, right, bottom };
  }
  return best;
}
