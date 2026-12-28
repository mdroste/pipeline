import { expect, it } from "vitest";
import { meetings, type Meeting } from "./calendar";
import { issues } from "./feeds";
const calendar = `BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VEVENT
UID:series
SUMMARY:Coauthor discussion
DTSTART:20260501T150000Z
DTEND:20260501T160000Z
RRULE:FREQ=WEEKLY;COUNT=5
EXDATE:20260508T150000Z
END:VEVENT
BEGIN:VEVENT
UID:series
RECURRENCE-ID:20260522T150000Z
DTSTART:20260522T150000Z
STATUS:CANCELLED
END:VEVENT
BEGIN:VEVENT
UID:lunch
SUMMARY:Lunch
DTSTART:20260514T120000Z
DTEND:20260514T130000Z
END:VEVENT
END:VCALENDAR`;
it("expands meetings with exclusions and cancellations and remembers the previous meeting", () => {
  const { events: list } = meetings(calendar, Date.parse("2026-05-10"), false);
  expect(list.map((m) => new Date(m.start).getUTCDate())).toEqual([14, 15, 29]);
  expect(list[1].previous).toBe(Date.parse("2026-05-01T15:00Z"));
  expect(list[2].previous).toBe(list[1].start);
  expect(list[0].title).toBe("Lunch");
  expect(
    meetings(calendar, Date.parse("2026-05-10"), true).events.every(
      (m) => m.title === "Busy",
    ),
  ).toBe(true);
});
const zone = `BEGIN:VTIMEZONE
TZID:America/New_York
BEGIN:DAYLIGHT
TZOFFSETFROM:-0500
TZOFFSETTO:-0400
DTSTART:19700308T020000
RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU
END:DAYLIGHT
BEGIN:STANDARD
TZOFFSETFROM:-0400
TZOFFSETTO:-0500
DTSTART:19701101T020000
RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU
END:STANDARD
END:VTIMEZONE`;
const event = (uid: string, lines: string) =>
  `BEGIN:VEVENT\nUID:${uid}\nSUMMARY:${uid}\n${lines}\nEND:VEVENT`;
const wrap = (...parts: string[]) =>
  ["BEGIN:VCALENDAR", "VERSION:2.0", zone, ...parts, "END:VCALENDAR"].join(
    "\n",
  );
const first = (list: Meeting[], series: string) =>
  list.find((m) => m.series === series);
it("marks a linked calendar incomplete only above the row or step limit", () => {
  const when = Date.parse("2026-12-16T12:00Z");
  const rows = Array.from({ length: 501 }, (_, i) =>
    event("event" + i, "DTSTART:20261217T150000Z"),
  );
  const full = meetings(wrap(...rows.slice(0, 500)), when, false);
  expect(full.events).toHaveLength(500);
  expect(full.truncated).toEqual([]);
  const capped = meetings(wrap(...rows), when, true);
  expect(capped.events).toHaveLength(500);
  expect(capped.events.every((e) => e.title === "Busy")).toBe(true);
  expect(capped.truncated).toEqual(["events"]);
  const short = meetings(wrap(...rows.slice(0, 3)), when, false, 2);
  expect(short.events).toHaveLength(2);
  expect(short.truncated).toEqual(["calendar"]);
});
it("reads a calendar with years of repeating meetings", () => {
  // Ten daily series of fifteen years exceed the old shared step budget.
  const daily = Array.from({ length: 10 }, (_, i) =>
    event(
      "daily" + i,
      "DTSTART:20111201T150000Z\nDTEND:20111201T160000Z\nRRULE:FREQ=DAILY",
    ),
  );
  const text = wrap(
    ...daily,
    event(
      "fortnightly",
      "DTSTART:20120110T170000Z\nDTEND:20120110T180000Z\nRRULE:FREQ=WEEKLY;INTERVAL=2",
    ),
    event(
      "seminar",
      "DTSTART;TZID=America/New_York:20110307T100000\nDTEND;TZID=America/New_York:20110307T110000\nRRULE:FREQ=WEEKLY;BYDAY=TU,TH",
    ),
  );
  const { events: list } = meetings(
    text,
    Date.parse("2026-12-16T12:00Z"),
    false,
  );

  expect(first(list, "daily9")).toMatchObject({
    start: Date.parse("2026-12-16T15:00Z"),
    previous: Date.parse("2026-12-15T15:00Z"),
  });
  // Starting late keeps the rule's weekdays, local time and fortnight.
  expect(first(list, "seminar")).toMatchObject({
    start: Date.parse("2026-12-17T15:00Z"),
    previous: Date.parse("2026-12-15T15:00Z"),
  });
  expect(first(list, "fortnightly")).toMatchObject({
    start: Date.parse("2026-12-22T17:00Z"),
    previous: Date.parse("2026-12-08T17:00Z"),
  });
});
it("leaves out a series too long to expand and keeps the rest", () => {
  const text = wrap(
    event(
      "every-minute",
      "DTSTART:20261101T000000Z\nDTEND:20261101T000100Z\nRRULE:FREQ=MINUTELY",
    ),
    event("lunch", "DTSTART:20261217T120000Z\nDTEND:20261217T130000Z"),
  );
  const { events: list, truncated } = meetings(
    text,
    Date.parse("2026-12-16T12:00Z"),
    false,
  );
  expect(truncated).toEqual(["series"]);
  expect(list.map((m) => m.series)).toEqual(["lunch"]);
});
it("lists an invitation to one date of someone else's series", () => {
  const text = wrap(
    event(
      "committee",
      "RECURRENCE-ID:20261222T150000Z\nDTSTART:20261222T160000Z\nDTEND:20261222T170000Z",
    ),
    event(
      "called-off",
      "RECURRENCE-ID:20261222T150000Z\nDTSTART:20261222T160000Z\nDTEND:20261222T170000Z\nSTATUS:CANCELLED",
    ),
    event(
      "seminar",
      "DTSTART:20261214T150000Z\nDTEND:20261214T160000Z\nRRULE:FREQ=WEEKLY;COUNT=2",
    ),
    event(
      "seminar",
      "RECURRENCE-ID:20261221T150000Z\nDTSTART:20261221T180000Z\nDTEND:20261221T190000Z",
    ),
  );
  const { events: list } = meetings(
    text,
    Date.parse("2026-12-16T12:00Z"),
    false,
  );
  expect(list.map((m) => [m.series, m.start])).toEqual([
    ["seminar", Date.parse("2026-12-21T18:00Z")],
    ["committee", Date.parse("2026-12-22T16:00Z")],
  ]);
});
it("excludes pull requests and external destinations from issue results", () => {
  const issue = {
    number: 2,
    title: "Fix",
    html_url: "https://github.com/org/repo/issues/2",
  };
  expect(
    issues(
      JSON.stringify({
        rows: [
          issue,
          { ...issue, pull_request: {} },
          { ...issue, html_url: "https://example.org" },
        ],
      }),
    ),
  ).toEqual([{ title: "Fix", url: issue.html_url, number: 2 }]);
});
