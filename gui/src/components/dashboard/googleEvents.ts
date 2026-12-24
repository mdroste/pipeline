/** Google expands recurrences. Keep date-only boundaries in local time so
 * all-day events don't shift a day west of UTC. The first event of a series
 * comes with the start of the meeting before it. */
import type { Meeting } from "./calendar";
import { rowsOf } from "../../lib/dashboardClient";
type When = { date?: string; dateTime?: string };
function time(value?: When) {
  return Date.parse(
    value?.date ? value.date + "T00:00:00" : (value?.dateTime ?? ""),
  );
}
export function googleEvents(raw: string, busy: boolean): Meeting[] {
  const results: Meeting[] = [];
  const previous = new Map<string, number>();
  for (const row of rowsOf(raw)) {
    const start = time(row?.start),
      end = time(row?.end);
    if (
      !Number.isFinite(start) ||
      !Number.isFinite(end) ||
      row.status === "cancelled" ||
      typeof row.id !== "string"
    )
      continue;
    const series =
      typeof row.recurringEventId === "string" ? row.recurringEventId : row.id;
    results.push({
      id: row.id,
      series,
      start,
      end,
      allDay: !!row.start.date,
      title: busy
        ? "Busy"
        : String(row.summary || "Untitled meeting").slice(0, 300),
      previous: previous.get(series) ?? (time(row.previous) || undefined),
    });
    previous.set(series, start);
  }
  return results;
}
