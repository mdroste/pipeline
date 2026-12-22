/** Calendar-day arithmetic in local time for dates such as deadlines and
 * submission days. A day written "YYYY-MM-DD" means local noon, so no time
 * zone moves it to a neighbouring day. */
const DAY = 86_400_000;
const midnight = (at: number) => {
  const d = new Date(at);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
};
export function dayOf(value: string): number | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (!match) return null;
  const at = new Date(+match[1], +match[2] - 1, +match[3], 12).getTime();
  return Number.isFinite(at) ? at : null;
}
export function ymd(at: number) {
  const d = new Date(at);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}
/** Whole calendar days from now to `at`; negative once it has passed. */
export const daysUntil = (at: number, now = Date.now()) =>
  Math.round((midnight(at) - midnight(now)) / DAY);
export function countdown(at: number, now = Date.now()) {
  const days = daysUntil(at, now);
  if (days === 0) return "Today";
  if (days === 1) return "Tomorrow";
  if (days === -1) return "Yesterday";
  return days > 0 ? `In ${days} days` : `${-days} days ago`;
}
export const dayLabel = (at: number) =>
  new Date(at).toLocaleDateString(undefined, {
    weekday: "short",
    month: "short",
    day: "numeric",
  });
