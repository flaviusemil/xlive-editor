/** Formatting helpers, ported from the design prototype. */

export const pad = (n: number): string => String(n).padStart(2, '0');

/** `H:MM:SS`, hours omitted when zero. */
export function fmt(sec: number): string {
  sec = Math.max(0, Math.floor(sec));
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  return (h > 0 ? h + ':' : '') + pad(m) + ':' + pad(s);
}

/** Always `HH:MM:SS`. */
export function fmtH(sec: number): string {
  sec = Math.max(0, Math.floor(sec));
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  return pad(h) + ':' + pad(m) + ':' + pad(s);
}

/** `HH:MM:SS:FF`, frames at 25 fps (prototype convention). */
export function fmtF(sec: number): string {
  const whole = Math.floor(sec);
  const fr = Math.floor((sec - whole) * 25);
  return fmtH(whole) + ':' + pad(fr);
}

/** "48 kHz" / "44.1 kHz" / "96 kHz". */
export function rateLabel(hz: number): string {
  const k = hz / 1000;
  return (Number.isInteger(k) ? String(k) : k.toFixed(1)) + ' kHz';
}

/**
 * Map a linear amplitude (0..1) to a meter fill percentage on a dB scale
 * (−48..0 dBFS) so real-world levels light the meter like hardware instead of
 * a linear crush (a −15 dBFS signal reads ~69%, not 18%). 0 → empty.
 */
export function levelToMeterPct(level: number): string {
  if (level <= 1e-6) return '0%';
  const db = 20 * Math.log10(Math.min(1, level));
  const pos = Math.max(0, Math.min(1, (db + 48) / 48));
  return Math.round(pos * 100) + '%';
}

/** Human-readable byte size, e.g. "60.1 GB". */
export function fmtBytes(bytes: number): string {
  if (bytes >= 1024 ** 3) return (bytes / 1024 ** 3).toFixed(1) + ' GB';
  if (bytes >= 1024 ** 2) return (bytes / 1024 ** 2).toFixed(0) + ' MB';
  if (bytes >= 1024) return (bytes / 1024).toFixed(0) + ' KB';
  return bytes + ' B';
}
