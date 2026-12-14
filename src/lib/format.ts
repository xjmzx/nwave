/** m:ss.mmm — samples are short, so the milliseconds matter. */
export function fmtTime(t: number): string {
  if (!Number.isFinite(t) || t < 0) t = 0;
  const m = Math.floor(t / 60);
  const s = t - m * 60;
  return `${m}:${s.toFixed(3).padStart(6, "0")}`;
}

export const fmtRate = (hz: number) => `${+(hz / 1000).toFixed(2)} kHz`;

/** A sample level, where 1 is full scale. */
export const fmtLevel = (v: number) =>
  v > 0 ? `${(20 * Math.log10(v)).toFixed(1).replace("-", "−")} dB` : "silent";

export function fmtSize(bytes: number): string {
  if (bytes >= 1 << 20) return `${(bytes / (1 << 20)).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}
