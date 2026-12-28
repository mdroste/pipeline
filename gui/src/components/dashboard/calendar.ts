/** Occurrence expansion runs in a disposable worker. Keep the last actual
 * occurrence for meeting preparation, omitting cancellations and exclusions.
 * A calendar address can carry years of history, so a daily or weekly series
 * starts a whole number of periods before a short lookback instead of at its
 * DTSTART. Each series has its own step budget; a series that exceeds it is
 * left out and the rest of the calendar still loads. */
import ICAL from "ical.js";

const DAY = 86400000;
/** Past occurrences are needed only to find the previous meeting. */
const LOOKBACK_DAYS = 90;
const SERIES_STEPS = 20000;
/** Keeps the whole calendar within the worker's time limit. */
const CALENDAR_STEPS = 250000;
const EVENT_LIMIT = 500;
/** Repetition parts that a shift by whole weeks or days leaves unchanged. */
const SHIFTABLE_PARTS: Record<string, string[]> = {
  DAILY: ["BYHOUR", "BYMINUTE", "BYSECOND"],
  WEEKLY: ["BYDAY", "BYHOUR", "BYMINUTE", "BYSECOND"],
};

/** Where to start expanding a series. A daily or weekly rule without a count
 * repeats with a fixed period, so starting a whole number of periods later
 * yields the same later occurrences. One extra period of margin keeps a
 * DTSTART that does not match the rule (which iCalendar still counts) older
 * than any real recent occurrence. Every other series starts at DTSTART. */
function seriesStart(
  component: ICAL.Component,
  event: ICAL.Event,
  from: number,
): ICAL.Time | undefined {
  const rules = component.getAllProperties("rrule");
  if (rules.length !== 1 || component.hasProperty("rdate")) return;
  const rule = rules[0].getFirstValue() as ICAL.Recur;
  const allowed = SHIFTABLE_PARTS[rule.freq];
  if (!allowed || rule.count) return;
  if (
    Object.entries(rule.parts).some(
      ([part, values]) => values?.length && !allowed.includes(part),
    )
  )
    return;
  const period = (rule.freq === "WEEKLY" ? 7 : 1) * (rule.interval || 1);
  const begin = event.startDate.toJSDate().getTime();
  const periods = Math.floor((from - begin) / DAY / period) - 1;
  if (!Number.isFinite(periods) || periods <= 0) return;
  const start = event.startDate.clone();
  start.adjust(periods * period, 0, 0, 0);
  return start;
}

export type Meeting = {
  id: string;
  series: string;
  title: string;
  start: number;
  end: number;
  previous?: number;
  allDay: boolean;
};
type Truncation = "series" | "calendar" | "events";
export type CalendarRead = { events: Meeting[]; truncated: Truncation[] };
export function meetings(
  text: string,
  now: number,
  busy: boolean,
  budget = CALENDAR_STEPS,
): CalendarRead {
  const cal = new ICAL.Component(ICAL.parse(text));
  if (cal.name !== "vcalendar") throw Error("Expected iCalendar");
  for (const zone of cal.getAllSubcomponents("vtimezone"))
    ICAL.TimezoneService.register(zone);
  const events = cal.getAllSubcomponents("vevent");
  const uidOf = (c: ICAL.Component) => String(c.getFirstPropertyValue("uid"));
  const exceptions = new Map<string, typeof events>();
  const series = new Set<string>();
  for (const c of events)
    if (c.hasProperty("recurrence-id")) {
      const uid = uidOf(c);
      const group = exceptions.get(uid) ?? [];
      group.push(c);
      exceptions.set(uid, group);
    } else series.add(uidOf(c));
  const until = now + 60 * DAY,
    lookback = now - LOOKBACK_DAYS * DAY,
    results: Meeting[] = [];
  const truncated = new Set<Truncation>();
  let total = 0;
  calendar: for (const c of events) {
    // An invitation to one date of someone else's series comes without the
    // series, so it is an event of its own.
    const alone = c.hasProperty("recurrence-id") && !series.has(uidOf(c));
    if (
      (c.hasProperty("recurrence-id") && !alone) ||
      !c.hasProperty("dtstart") ||
      c.getFirstPropertyValue("status") === "CANCELLED"
    )
      continue;
    if (alone) c.removeAllProperties("recurrence-id");
    const event = new ICAL.Event(c, {
      exceptions: alone ? [] : (exceptions.get(uidOf(c)) ?? []),
    });
    const iter = event.iterator(seriesStart(c, event, lookback));
    const uid = String(c.getFirstPropertyValue("uid") || "");
    const seriesId =
      uid.length > 0 && uid.length <= 512 ? uid : crypto.randomUUID();
    const upcoming: Meeting[] = [];
    let previous: number | undefined;
    let steps = 0;
    let overflow = false;
    for (let occurrence = iter.next(); occurrence; occurrence = iter.next()) {
      if (++total > budget) {
        truncated.add("calendar");
        break calendar;
      }
      if (++steps > SERIES_STEPS) {
        truncated.add("series");
        overflow = true;
        break;
      }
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
      upcoming.push({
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
    if (overflow) continue;
    for (const item of upcoming.sort((a, b) => a.start - b.start)) {
      results.push({ ...item, previous });
      previous = item.start;
    }
  }
  if (results.length > EVENT_LIMIT) truncated.add("events");
  return {
    events: results.sort((a, b) => a.start - b.start).slice(0, EVENT_LIMIT),
    truncated: [...truncated],
  };
}
