/** Occurrence expansion runs in a disposable worker. Keep the last actual
 * occurrence for meeting preparation, omitting cancellations and exclusions. */
import ICAL from "ical.js";
export type Meeting = {
  id: string;
  series: string;
  title: string;
  start: number;
  end: number;
  previous?: number;
  allDay: boolean;
};
export function meetings(text: string, now: number, busy: boolean): Meeting[] {
  const cal = new ICAL.Component(ICAL.parse(text));
  if (cal.name !== "vcalendar") throw Error("Expected iCalendar");
  for (const zone of cal.getAllSubcomponents("vtimezone"))
    ICAL.TimezoneService.register(zone);
  const events = cal.getAllSubcomponents("vevent");
  const exceptions = new Map<string, typeof events>();
  for (const c of events)
    if (c.hasProperty("recurrence-id")) {
      const uid = String(c.getFirstPropertyValue("uid"));
      exceptions.set(uid, [...(exceptions.get(uid) ?? []), c]);
    }
  const until = now + 60 * 86400000,
    results: Meeting[] = [];
  let steps = 0;
  for (const c of events) {
    if (
      c.hasProperty("recurrence-id") ||
      !c.hasProperty("dtstart") ||
      c.getFirstPropertyValue("status") === "CANCELLED"
    )
      continue;
    const event = new ICAL.Event(c, {
      exceptions: exceptions.get(String(c.getFirstPropertyValue("uid"))) ?? [],
    });
    const iter = event.iterator();
    const uid = String(c.getFirstPropertyValue("uid") || "");
    const seriesId =
      uid.length > 0 && uid.length <= 512 ? uid : crypto.randomUUID();
    const series: Meeting[] = [];
    let previous: number | undefined;
    for (let occurrence = iter.next(); occurrence; occurrence = iter.next()) {
      if (++steps > 50000) throw Error("Too many occurrences");
      const { startDate, endDate, item } =
        event.getOccurrenceDetails(occurrence);
      const start = startDate.toJSDate().getTime(),
        end = endDate.toJSDate().getTime();
      if (occurrence.toJSDate().getTime() > until) break;
      if (
        item.component.getFirstPropertyValue("status") === "CANCELLED" ||
        !Number.isFinite(start)
      )
        continue;
      if (Math.max(end, start) < now) {
        previous = Math.max(previous ?? -Infinity, start);
        continue;
      }
      if (start > until) continue;
      series.push({
        id: JSON.stringify([seriesId, start]),
        series: seriesId,
        title: busy
          ? "Busy"
          : String(item.summary || "Untitled meeting").slice(0, 300),
        start,
        end,
        allDay: startDate.isDate,
      });
    }
    for (const item of series.sort((a, b) => a.start - b.start)) {
      results.push({ ...item, previous });
      previous = item.start;
    }
  }
  return results.sort((a, b) => a.start - b.start).slice(0, 500);
}
