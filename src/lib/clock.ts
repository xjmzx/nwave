import type { Status } from "./tauri";

/** A longer advance than this between two reports is a seek, not playback. */
const MAX_STEP = 0.15;

/** Smooths the playhead. The player's counter moves a whole output buffer at a
    time (about 43 ms on Linux), which shows as jumps once zoomed in. When the
    counter moves from P to Q, that buffer is only now being played, so draw
    the playhead running from P towards Q — never past it. */
export function makeClock(): (s: Status, now: number) => number {
  let last = 0;
  let from = 0;
  let step = 0;
  let at = 0;
  return (s, now) => {
    // As the player does: a loop ends with the sample, if not before.
    const end = s.looping ? Math.min(s.looping[1], s.duration) : 0;
    const loop = s.looping && end > s.looping[0] ? [s.looping[0], end] : null;
    if (s.position !== last) {
      let d = s.position - last;
      if (d < 0 && loop) d += loop[1] - loop[0];
      const played = s.playing && d > 0 && d < MAX_STEP;
      from = played ? last : s.position;
      step = played ? d : 0;
      at = now;
      last = s.position;
    }
    if (!s.playing) return s.position;
    const t = from + Math.min(step, (now - at) / 1000);
    return loop && from < loop[1] && t >= loop[1] ? t - (loop[1] - loop[0]) : t;
  };
}
