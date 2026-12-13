import { expect, it } from "vitest";
import { meetings } from "./calendar";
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
  const list = meetings(calendar, Date.parse("2026-05-10"), false);
  expect(list.map((m) => new Date(m.start).getUTCDate())).toEqual([14, 15, 29]);
  expect(list[1].previous).toBe(Date.parse("2026-05-01T15:00Z"));
  expect(list[2].previous).toBe(list[1].start);
  expect(list[0].title).toBe("Lunch");
  expect(
    meetings(calendar, Date.parse("2026-05-10"), true).every(
      (m) => m.title === "Busy",
    ),
  ).toBe(true);
});
it("excludes pull requests and external destinations from issue results", () => {
  const issue = {
    number: 2,
    title: "Fix",
    html_url: "https://github.com/org/repo/issues/2",
  };
  expect(
    issues(
      JSON.stringify([
        issue,
        { ...issue, pull_request: {} },
        { ...issue, html_url: "https://example.org" },
      ]),
    ),
  ).toEqual([{ title: "Fix", url: issue.html_url, number: 2 }]);
});
