/**
 * A film as a WebM file, one frame at a time. The browser encodes each frame (WebCodecs), and
 * this file writes the container. The time of a frame is its number, not the clock, so a slow
 * machine makes the same film as a fast one.
 */
const KEY_EVERY = 30;               // a player can jump to a key frame alone
const CODECS = [["vp09.00.51.08", "V_VP9"], ["vp8", "V_VP8"]];

const bytes = (n, length) => Uint8Array.from({ length }, (_, i) => Math.floor(n / 256 ** (length - 1 - i)) % 256);
const float = (x) => { const b = new DataView(new ArrayBuffer(8)); b.setFloat64(0, x); return new Uint8Array(b.buffer); };
const text = (s) => new TextEncoder().encode(s);
const number = (n) => { let k = 1; while (n >= 256 ** k) k++; return bytes(n, k); };
const sizeOf = (parts) => parts.reduce((n, p) => n + p.length, 0);

// One element of EBML: the id, the size, and the content. The result is a list of buffers.
function element(id, ...content) {
  const body = content.flat();
  const size = sizeOf(body);
  let k = 1;
  while (size >= 2 ** (7 * k) - 1) k++;
  const length = bytes(size, k);
  length[0] |= 0x80 >> (k - 1);
  return [number(id), length, ...body];
}

// The numbers of ISO/IEC 23091-2 that WebM takes.
const MATRIX = { rgb: 0, bt709: 1, bt470bg: 5, smpte170m: 6, "bt2020-ncl": 9 };
const TRANSFER = { bt709: 1, smpte170m: 6, linear: 8, "iec61966-2-1": 13 };
const PRIMARIES = { bt709: 1, bt470bg: 5, smpte170m: 6, bt2020: 9 };
const colour = (c) => (!c ? [] : element(0x55b0,
  element(0x55b1, number(MATRIX[c.matrix] ?? 2)), element(0x55b9, number(c.fullRange ? 2 : 1)),
  element(0x55ba, number(TRANSFER[c.transfer] ?? 2)), element(0x55bb, number(PRIMARIES[c.primaries] ?? 2))));

/** The WebM file of `chunks`: `[{ data, key }]`, `fps` of them for each second. */
export function webm({ chunks, codec, width, height, fps, colorSpace }) {
  const at = (i) => Math.round((i * 1000) / fps);
  const clusters = [];
  chunks.forEach(({ data, key }, i) => {
    if (key) clusters.push({ time: at(i), blocks: [] });
    const { time, blocks } = clusters.at(-1);
    blocks.push(element(0xa3, [Uint8Array.of(0x81), bytes(at(i) - time, 2), Uint8Array.of(key ? 0x80 : 0), data]));
  });
  const info = element(0x1549a966, element(0x2ad7b1, number(1e6)), element(0x4489, float(at(chunks.length))),
    element(0x4d80, text("aitna")), element(0x5741, text("aitna")));
  const tracks = element(0x1654ae6b, element(0xae,
    element(0xd7, number(1)), element(0x73c5, number(1)), element(0x9c, number(0)), element(0x83, number(1)),
    element(0x86, text(codec)), element(0x23e383, number(Math.round(1e9 / fps))),
    element(0xe0, element(0xb0, number(width)), element(0xba, number(height)), colour(colorSpace))));
  const film = clusters.map(({ time, blocks }) => element(0x1f43b675, element(0xe7, number(time)), blocks.flat()));
  // The index stands before the film, and its places have a fixed length.
  const cues = (places) => element(0x1c53bb6b, clusters.map(({ time }, i) => element(0xbb, element(0xb3, number(time)),
    element(0xb7, element(0xf7, number(1)), element(0xf1, bytes(places[i], 8))))).flat());
  let place = sizeOf(info) + sizeOf(tracks) + sizeOf(cues(film.map(() => 0)));
  const places = film.map((c) => { const p = place; place += sizeOf(c); return p; });
  return new Blob([
    ...element(0x1a45dfa3, element(0x4286, number(1)), element(0x42f7, number(1)), element(0x42f2, number(4)),
      element(0x42f3, number(8)), element(0x4282, text("webm")), element(0x4287, number(4)), element(0x4285, number(2))),
    ...element(0x18538067, info, tracks, cues(places), film.flat()),
  ], { type: "video/webm" });
}

/** Takes the pictures of a film in their order: `add`, and then `finish`, or `stop`. */
export class Film {
  #encoder; #codec; #chunks = []; #colour; #error; #size; #fps; #count = 0;

  constructor(encoderOf, codec, size, fps) {
    this.#codec = codec;
    this.#size = size;
    this.#fps = fps;
    this.#encoder = encoderOf({
      output: (chunk, meta) => {
        const data = new Uint8Array(chunk.byteLength);
        chunk.copyTo(data);
        this.#chunks.push({ data, key: chunk.type === "key" });
        this.#colour ??= meta?.decoderConfig?.colorSpace;
      },
      error: (e) => { this.#error ??= e; },
    });
  }

  /** A film of `width` × `height` pixels (both even), or null when the browser encodes none. */
  static async open(width, height, fps) {
    if (typeof VideoEncoder === "undefined") return null;
    for (const [codec, name] of CODECS) {
      const config = { codec, width, height, framerate: fps, bitrate: Math.round(width * height * fps * 0.2) };
      const { supported } = await VideoEncoder.isConfigSupported(config).catch(() => ({}));
      if (!supported) continue;
      return new Film((io) => { const e = new VideoEncoder(io); e.configure(config); return e; }, name, { width, height }, fps);
    }
    return null;
  }

  /** The next picture: `rgba`, four bytes for each pixel, from the top. */
  async add(rgba) {
    if (this.#error) throw this.#error;
    const frame = new VideoFrame(rgba, { format: "RGBX", codedWidth: this.#size.width, codedHeight: this.#size.height,
      timestamp: Math.round((this.#count * 1e6) / this.#fps), duration: Math.round(1e6 / this.#fps) });
    this.#encoder.encode(frame, { keyFrame: this.#count % KEY_EVERY === 0 });
    frame.close();
    this.#count++;
    // each picture that waits holds its pixels
    while (this.#encoder.state === "configured" && this.#encoder.encodeQueueSize > 4) await new Promise((go) => setTimeout(go, 2));
  }

  async finish() {
    if (this.#error) throw this.#error;
    await this.#encoder.flush();
    if (this.#error) throw this.#error;
    this.#encoder.close();
    return webm({ chunks: this.#chunks, codec: this.#codec, ...this.#size, fps: this.#fps, colorSpace: this.#colour });
  }

  stop() { if (this.#encoder.state !== "closed") this.#encoder.close(); }
}
