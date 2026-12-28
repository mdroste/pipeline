import { expect, it } from "vitest";
import {
  describeTrigger,
  intervalUnit,
  occurrenceTime,
  scheduledTime,
  schedulePreset,
  zoneLabel,
} from "./schedulePresentation";

it("shows the selected zone across daylight-saving changes", () => {
  for (const instant of ["2026-10-30T13:00:00Z", "2026-11-02T14:00:00Z"]) {
    const at = Date.parse(instant) / 1000;
    const shown = scheduledTime(at, "America/New_York");
    expect(shown).toBe(
      new Intl.DateTimeFormat(undefined, {
        timeZone: "America/New_York",
        dateStyle: "medium",
        timeStyle: "short",
      }).format(new Date(at * 1000)),
    );
    expect(shown).not.toBe(scheduledTime(at, "UTC"));
  }
  expect(zoneLabel("America/New_York")).toContain("America / New York");
  expect(
    zoneLabel("America/New_York", Date.parse("2026-10-30T13:00:00Z") / 1000),
  ).toContain("GMT-4");
  expect(
    zoneLabel("America/New_York", Date.parse("2026-11-02T14:00:00Z") / 1000),
  ).toContain("GMT-5");
});
it("distinguishes two occurrences of the same local clock reading without changing either instant", () => {
  const zone = "America/New_York";
  const first = Date.parse("2026-11-01T05:30:00Z") / 1000;
  const second = first + 3600;
  expect(scheduledTime(first, zone)).toEqual(scheduledTime(second, zone));
  expect(occurrenceTime(first, zone)).toContain("America/New_York (GMT-4)");
  expect(occurrenceTime(second, zone)).toContain("America/New_York (GMT-5)");
  expect(occurrenceTime(first, "UTC")).toBe(
    `${scheduledTime(first, "UTC")} · UTC`,
  );
});

it("shows the actual dates supplied by the scheduler across a skipped spring clock hour", () => {
  const zone = "America/New_York";
  const before = Date.parse("2026-03-07T07:30:00Z") / 1000;
  const after = Date.parse("2026-03-09T06:30:00Z") / 1000;
  expect(occurrenceTime(before, zone)).toBe(
    `${scheduledTime(before, zone)} · America/New_York (GMT-5)`,
  );
  expect(occurrenceTime(after, zone)).toBe(
    `${scheduledTime(after, zone)} · America/New_York (GMT-4)`,
  );
});

it("keeps calendar presets in their selected zone and chooses exact interval units", () => {
  expect(schedulePreset("weekly", "Asia/Tokyo")).toMatchObject({
    kind: "calendar",
    timezone: "Asia/Tokyo",
    weekdays: [0],
    hour: 9,
  });
  expect(intervalUnit(86400)).toBe(86400);
  expect(intervalUnit(7200)).toBe(3600);
  expect(intervalUnit(5400)).toBe(60);
});
it("describes how a trigger repeats in one sentence", () => {
  const nine = new Date(2000, 0, 1, 9, 0).toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  });
  const calendar = (weekdays: number[]) =>
    describeTrigger({
      kind: "calendar",
      timezone: "America/New_York",
      hour: 9,
      minute: 0,
      weekdays,
    });
  expect(calendar([0, 1, 2, 3, 4])).toBe(
    `Every weekday at ${nine} (America/New_York)`,
  );
  expect(calendar([0])).toBe(`Every Monday at ${nine} (America/New_York)`);
  expect(calendar([4, 0, 2])).toBe(
    `Every Monday, Wednesday and Friday at ${nine} (America/New_York)`,
  );
  expect(calendar([0, 1, 2, 3, 4, 5, 6])).toMatch(/^Every day at /);
  expect(describeTrigger({ kind: "interval", seconds: 21600, anchor: 0 })).toBe(
    "Every 6 hours",
  );
  expect(describeTrigger({ kind: "interval", seconds: 86400, anchor: 0 })).toBe(
    "Every day",
  );
  expect(describeTrigger({ kind: "now" })).toBe("Once, when you start it");
  const later = new Date();
  later.setHours(9, 0, 0, 0);
  expect(
    describeTrigger({ kind: "once", at: Math.floor(later.getTime() / 1000) }),
  ).toMatch(new RegExp(`^Once on .+ at ${nine}$`));
  expect(
    describeTrigger(
      {
        kind: "event",
        on: { event: "build", outcome: "any" },
        settleSeconds: 60,
      },
      "Port Harlan",
    ),
  ).toBe("After each build in Port Harlan");
});
