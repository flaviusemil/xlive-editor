/**
 * Draw a real per-channel waveform onto a canvas as a signed min/max envelope.
 *
 * `mins`/`maxs` are the per-column signed excursions (−1..1) decoded from the
 * session's WAVs by the Rust core — the true values, never altered here. The
 * body is filled between the (negative) min and the (positive) max, so DC
 * offset and asymmetric clipping are visible — not a fabricated mirror.
 *
 * View options (never mutate data):
 *   - `fit`: normalise each channel to its own peak level so quiet channels
 *     stay readable next to loud ones.
 *   - `db`: dB/log amplitude (−60 dBFS floor) so quiet content lifts off the
 *     midline. Under `fit` it reads as dB below the channel peak.
 */
export function drawPeaks(
  cv: HTMLCanvasElement,
  mins: number[] | undefined,
  maxs: number[] | undefined,
  fit: boolean,
  db: boolean,
): void {
  const rect = cv.getBoundingClientRect();
  if (rect.width < 2) return;

  const dpr = window.devicePixelRatio || 1;
  const w = rect.width;
  const h = rect.height;
  // Only resize when it actually changed — writing cv.width reallocates and
  // clears the backing store on every call otherwise.
  const pw = Math.round(w * dpr);
  const ph = Math.round(h * dpr);
  if (cv.width !== pw) cv.width = pw;
  if (cv.height !== ph) cv.height = ph;

  const ctx = cv.getContext('2d');
  if (!ctx) return;
  // setTransform (not scale) so DPR doesn't compound across redraws.
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);

  if (!maxs || maxs.length === 0) return;
  const n = maxs.length;
  const lo = mins ?? maxs;

  let scale = 1; // true levels
  if (fit) {
    let max = 0;
    for (let i = 0; i < n; i++) {
      const l = Math.max(Math.abs(lo[i] ?? 0), Math.abs(maxs[i]));
      if (l > max) max = l;
    }
    if (max < 1e-5) return; // genuine digital silence → flat
    scale = 1 / max;
  }

  // Map a signed sample to a 0..1 magnitude under the active scale.
  const mag = (a: number): number => {
    let v = Math.min(1, Math.abs(a) * scale);
    if (db) {
      if (v < 1e-5) return 0;
      v = Math.max(0, (20 * Math.log10(v) + 60) / 60); // −60 dB floor → 0..1
    }
    return v;
  };

  const mid = h / 2;
  const half = h * 0.46;
  ctx.fillStyle = '#3fbf6f';
  for (let x = 0; x < w; x += 2) {
    const pi = Math.min(n - 1, Math.floor((x / w) * n));
    const top = mid - mag(maxs[pi]) * half;
    const bot = mid + mag(lo[pi] ?? 0) * half;
    ctx.fillRect(x, top, 1.2, Math.max(bot - top, 0.6));
  }
}
