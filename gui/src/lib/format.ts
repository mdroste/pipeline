/** How sizes, durations and counts read everywhere in the app. Dates and "5 min
 *  ago" are in time.ts; token and dollar amounts are in usageEstimate.ts. */

const SIZE_UNITS = ["KB", "MB", "GB", "TB"];

/** "1 byte", "12.5 KB", "300 MB". Units of 1000, like Finder, so a file has the
 *  same size here as in its folder. */
export function formatBytes(bytes: number): string {
  if (bytes < 1000) return plural(bytes, "byte");
  let value = bytes / 1000;
  let unit = 0;
  // 999.96 KB would round to "1000 KB".
  while (value >= 999.5 && unit < SIZE_UNITS.length - 1) {
    value /= 1000;
    unit++;
  }
  const shown = value < 100 ? Number(value.toFixed(1)) : Math.round(value);
  return `${shown} ${SIZE_UNITS[unit]}`;
}

/** "0s", "8s", "1m 12s", "2m", "1h 4m". Anything that took time took at least a
 *  second. */
export function formatDuration(seconds: number): string {
  const total = seconds > 0 ? Math.max(1, Math.round(seconds)) : 0;
  if (total < 60) return `${total}s`;
  if (total < 3600)
    return twoUnits(Math.floor(total / 60), "m", total % 60, "s");
  const minutes = Math.floor((total % 3600) / 60);
  return twoUnits(Math.floor(total / 3600), "h", minutes, "m");
}

const twoUnits = (large: number, unit: string, small: number, rest: string) =>
  small ? `${large}${unit} ${small}${rest}` : `${large}${unit}`;

/** "4:07" or "1:02:09", for times that line up in a column. */
export function formatClock(seconds: number): string {
  const total = Math.max(0, Math.round(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = String(total % 60).padStart(2, "0");
  return hours
    ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}`
    : `${minutes}:${rest}`;
}

/** The last segment of a path, for either separator. Empty when the path ends in
 *  one. */
export const fileName = (path: string): string =>
  path.split(/[\\/]/).pop() ?? "";

/** "1 file", "1,204 files", or with a word of its own, "2 replies". */
export function plural(count: number, one: string, many = `${one}s`): string {
  return `${count.toLocaleString()} ${count === 1 ? one : many}`;
}
