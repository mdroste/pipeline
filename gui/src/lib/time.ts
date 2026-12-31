/**
 * The app's ways to show a moment, in the researcher's locale and local
 * time zone (like localDateTime.ts):
 *
 * - relativeTime: "just now", "5 min ago", "3 hr ago", "yesterday", then a
 *   short date ("Dec 16", with the year when it is not this year). Use it in
 *   lists and summaries where recency matters more than the exact time.
 * - dateLabel: "Dec 16, 2026", for a day.
 * - dateTimeLabel: "Dec 16, 2026, 3:04 PM", for an exact moment, such as when
 *   a review finished.
 * - timeLabel: "3:04 PM", where the day is already named, such as in a list
 *   grouped by day.
 *
 * Each accepts a Date, an ISO string, or epoch milliseconds, and returns ""
 * for a missing or invalid value. `locale` exists for tests; callers omit it.
 */
export type TimeInput = Date | string | number | null | undefined;

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

function toDate(value: TimeInput): Date | null {
  if (value === null || value === undefined || value === "") return null;
  const date = value instanceof Date ? value : new Date(value);
  return Number.isFinite(date.getTime()) ? date : null;
}

function startOfDay(date: Date): number {
  return new Date(
    date.getFullYear(),
    date.getMonth(),
    date.getDate(),
  ).getTime();
}

function shortDate(date: Date, now: Date, locale?: string): string {
  return date.toLocaleDateString(locale, {
    month: "short",
    day: "numeric",
    year: date.getFullYear() === now.getFullYear() ? undefined : "numeric",
  });
}

export function relativeTime(
  value: TimeInput,
  now: TimeInput = Date.now(),
  locale?: string,
): string {
  const date = toDate(value);
  const current = toDate(now) ?? new Date();
  if (!date) return "";
  const elapsed = current.getTime() - date.getTime();
  // A moment slightly in the future is clock skew; a later one is a date.
  if (elapsed < MINUTE)
    return elapsed > -MINUTE ? "just now" : shortDate(date, current, locale);
  if (elapsed < HOUR) return `${Math.floor(elapsed / MINUTE)} min ago`;
  if (elapsed < 24 * HOUR) return `${Math.floor(elapsed / HOUR)} hr ago`;
  const yesterday = new Date(current);
  yesterday.setDate(yesterday.getDate() - 1);
  if (startOfDay(date) === startOfDay(yesterday)) return "yesterday";
  return shortDate(date, current, locale);
}

export function dateLabel(value: TimeInput, locale?: string): string {
  const date = toDate(value);
  return date
    ? date.toLocaleDateString(locale, {
        month: "short",
        day: "numeric",
        year: "numeric",
      })
    : "";
}

export function dateTimeLabel(value: TimeInput, locale?: string): string {
  const date = toDate(value);
  return date
    ? date.toLocaleString(locale, {
        month: "short",
        day: "numeric",
        year: "numeric",
        hour: "numeric",
        minute: "2-digit",
      })
    : "";
}

export function timeLabel(value: TimeInput, locale?: string): string {
  const date = toDate(value);
  return date
    ? date.toLocaleTimeString(locale, { hour: "numeric", minute: "2-digit" })
    : "";
}
