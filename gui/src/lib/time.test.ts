import { describe, expect, it } from "vitest";
import { dateLabel, dateTimeLabel, relativeTime, timeLabel } from "./time";

// Local wall times, so the expectations hold in every time zone. Newer ICU
// puts a narrow no-break space before "PM"; compare with ordinary spaces.
const at = (month: number, day: number, hour = 12, minute = 0, year = 2026) =>
  new Date(year, month - 1, day, hour, minute);
const plain = (text: string) => text.replace(/\u202f/g, " ");
const now = at(12, 18, 15, 4);

describe("relativeTime", () => {
  it("counts minutes and hours, then says yesterday", () => {
    const ago = (ms: number) => relativeTime(now.getTime() - ms, now, "en-US");
    expect(ago(20_000)).toBe("just now");
    expect(ago(5 * 60_000 + 59_000)).toBe("5 min ago");
    expect(ago(59 * 60_000)).toBe("59 min ago");
    expect(ago(3 * 3_600_000 + 30 * 60_000)).toBe("3 hr ago");
    expect(relativeTime(at(12, 17, 9), now, "en-US")).toBe("yesterday");
  });

  it("falls back to a short date, with the year only when it differs", () => {
    expect(relativeTime(at(12, 16, 9), now, "en-US")).toBe("Dec 16");
    expect(relativeTime(at(12, 16, 9, 0, 2025), now, "en-US")).toBe(
      "Dec 16, 2025",
    );
    // Just after midnight, a time 23 hours back is still counted in hours.
    expect(relativeTime(at(12, 17, 1), at(12, 18, 0, 30), "en-US")).toBe(
      "23 hr ago",
    );
  });

  it("treats small clock skew as now and a later moment as a date", () => {
    expect(relativeTime(now.getTime() + 30_000, now, "en-US")).toBe("just now");
    expect(relativeTime(at(12, 25), now, "en-US")).toBe("Dec 25");
  });

  it("accepts ISO strings and Dates, and returns nothing for bad input", () => {
    expect(
      relativeTime(new Date(now.getTime() - 120_000).toISOString(), now),
    ).toBe("2 min ago");
    expect(relativeTime(new Date(now.getTime() - 120_000), now)).toBe(
      "2 min ago",
    );
    for (const bad of ["", "not a date", Number.NaN, null, undefined])
      expect(relativeTime(bad, now)).toBe("");
  });
});

describe("dateLabel, dateTimeLabel and timeLabel", () => {
  it("spell out the day and the moment in en-US", () => {
    const moment = at(12, 16, 15, 4);
    expect(dateLabel(moment, "en-US")).toBe("Dec 16, 2026");
    expect(plain(dateTimeLabel(moment.getTime(), "en-US"))).toBe(
      "Dec 16, 2026, 3:04 PM",
    );
    expect(plain(dateTimeLabel(moment.toISOString(), "en-US"))).toBe(
      "Dec 16, 2026, 3:04 PM",
    );
    expect(plain(timeLabel(moment, "en-US"))).toBe("3:04 PM");
  });

  it("return nothing for a missing or invalid value", () => {
    expect(dateLabel("garbage")).toBe("");
    expect(dateTimeLabel(undefined)).toBe("");
    expect(timeLabel("garbage")).toBe("");
    expect(dateTimeLabel(new Date(Number.NaN))).toBe("");
  });
});
