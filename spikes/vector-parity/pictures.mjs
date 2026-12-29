// Comparing pictures of vectors: exact coverage from supersampled ones, and how far others are off.
/** AC 4: share of an icon's box that may be off by more than 8/255 from exact coverage, and its ink. */
export const OFF_LIMIT = 0.03, INK_LIMIT = 0.01;
const OFF = 8;

/** How finely Chromium's picture is supersampled for what an exact one would be. */
export const SAMPLES = 16;
/** `big` as a picture of 1/`samples` the size, each pixel the mean of what it covers. */
export function averaged(big, samples = SAMPLES) {
  const [width, height] = [big.width / samples, big.height / samples];
  const data = new Float64Array(width * height * 4).fill(255);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++)
      for (let c = 0; c < 3; c++) {
        let sum = 0;
        for (let j = 0; j < samples; j++)
          for (let i = 0; i < samples; i++)
            sum += big.data[((y * samples + j) * big.width + x * samples + i) * 4 + c];
        data[(y * width + x) * 4 + c] = sum / samples ** 2;
      }
  return { width, height, data };
}

/** Channels over white. */
const over = ({ data }, i) => [0, 1, 2].map((c) => (data[i + c] * data[i + 3]) / 255 + 255 - data[i + 3]);
/** `a` against `b`, which may be a picture of the area alone. */
export function compare(a, b, [x, y, w, h], scale) {
  const alone = b.width === w * scale && b.height === h * scale;
  if (!alone && (a.width !== b.width || a.height !== b.height)) throw Error("The pictures differ in size");
  let off = 0;
  const ink = [0, 0];
  for (let row = y * scale; row < (y + h) * scale; row++)
    for (let column = x * scale; column < (x + w) * scale; column++) {
      const j = alone ? (row - y * scale) * b.width + column - x * scale : row * b.width + column;
      const p = over(a, (row * a.width + column) * 4), q = over(b, j * 4);
      if (p.some((v, c) => Math.abs(v - q[c]) > OFF)) off++;
      p.forEach((v, c) => { ink[0] += 255 - v; ink[1] += 255 - q[c]; });
    }
  return { off: off / (w * h * scale * scale), ink: ink[0] / ink[1] - 1 };
}
