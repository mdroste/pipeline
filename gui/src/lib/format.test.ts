import { describe, expect, it } from "vitest";
import {
  fileName,
  formatBytes,
  formatClock,
  formatDuration,
  plural,
} from "./format";

describe("formatBytes", () => {
  it("counts in thousands, as Finder does", () => {
    expect(formatBytes(0)).toBe("0 bytes");
    expect(formatBytes(1)).toBe("1 byte");
    expect(formatBytes(999)).toBe("999 bytes");
    expect(formatBytes(1024)).toBe("1 KB");
    expect(formatBytes(12_480)).toBe("12.5 KB");
    expect(formatBytes(5_000_000)).toBe("5 MB");
    expect(formatBytes(300 * 1024 ** 2)).toBe("315 MB");
    expect(formatBytes(23_938_333_577)).toBe("23.9 GB");
  });

  it("moves to the next unit in place of 1000 of the last", () => {
    expect(formatBytes(999_499)).toBe("999 KB");
    expect(formatBytes(999_960)).toBe("1 MB");
    expect(formatBytes(4_200_000_000_000_000)).toBe("4200 TB");
  });
});

describe("formatDuration", () => {
  it("shows the two units that matter", () => {
    expect(formatDuration(0)).toBe("0s");
    expect(formatDuration(0.4)).toBe("1s");
    expect(formatDuration(59.6)).toBe("1m");
    expect(formatDuration(72)).toBe("1m 12s");
    expect(formatDuration(120)).toBe("2m");
    expect(formatDuration(3_600)).toBe("1h");
    expect(formatDuration(3_840)).toBe("1h 4m");
  });
});

it("writes a clock time", () => {
  expect(formatClock(0)).toBe("0:00");
  expect(formatClock(65)).toBe("1:05");
  expect(formatClock(3_729)).toBe("1:02:09");
});

describe("fileName", () => {
  it("takes the last part of a path from either system", () => {
    expect(fileName("/papers/draft.tex")).toBe("draft.tex");
    expect(fileName("C:\\papers\\draft.tex")).toBe("draft.tex");
  });

  it("is empty when the path ends in a separator", () => {
    expect(fileName("/papers/")).toBe("");
  });
});

it("counts things", () => {
  expect(plural(1, "file")).toBe("1 file");
  expect(plural(1_204, "file")).toBe("1,204 files");
  expect(plural(2, "reply", "replies")).toBe("2 replies");
});
