/** Peak-pricing schedule helpers (client mirror of the backend rule).
 *
 *  The backend owns the truth (server/src/pricing.rs `is_peak_at`): Beijing time,
 *  weekend and holiday are off-peak, and every window inside the day is peak.
 *  The menu shows the current state, and a snapshot taken at startup goes stale
 *  in a long-running window - so the same rule is replayed here over the schedule
 *  the backend sends. Display only: nothing bills off this.
 */

import type { PeakSchedule } from '../../services/contracts';

function toMinutes(hhmm: string): number {
  const [h, m] = hhmm.split(':');
  const hh = Number(h);
  const mm = Number(m);
  if (!Number.isFinite(hh) || !Number.isFinite(mm)) return 0;
  return hh * 60 + mm;
}

/** Beijing wall-clock date (YYYY-MM-DD) for the given instant. */
export function beijingDate(now: Date): string {
  const bj = new Date(now.getTime() + (now.getTimezoneOffset() + 480) * 60000);
  const p = (n: number) => String(n).padStart(2, '0');
  return `${bj.getFullYear()}-${p(bj.getMonth() + 1)}-${p(bj.getDate())}`;
}

/** Is the given instant inside a peak window? Mirrors the backend rule. */
export function isPeakNow(schedule: PeakSchedule | undefined, now: Date = new Date()): boolean {
  if (!schedule || !schedule.enabled) return false;
  const bj = new Date(now.getTime() + (now.getTimezoneOffset() + 480) * 60000);
  if (schedule.weekends_off && (bj.getDay() === 0 || bj.getDay() === 6)) return false;
  if (schedule.holidays.includes(beijingDate(now))) return false;
  const hm = bj.getHours() * 60 + bj.getMinutes();
  return schedule.windows.some((w) => {
    const s = toMinutes(w.start);
    const e = toMinutes(w.end);
    return hm >= s && hm < e;
  });
}

/** "09:00-12:00 / 14:00-18:00" - the peak windows as one readable line. */
export function peakWindowsText(schedule: PeakSchedule | undefined): string {
  if (!schedule || !schedule.enabled || !schedule.windows.length) return '';
  return schedule.windows.map((w) => `${w.start}-${w.end}`).join(' / ');
}
