import { describe, expect, it } from "vitest";
import {
  filterLogs,
  fmtClock,
  logText,
  mixesCalls,
  parseRunLog,
  summarizeLogs,
} from "./consolePresentation";
import type { LogEntry } from "./reviewRuntimeTypes";

const day = new Date(2026, 11, 4, 15, 30);

describe("parseRunLog", () => {
  it("reads the level, session and label of each line", () => {
    const entries = parseRunLog(
      [
        "[14:01:56] [info] Starting review",
        "[14:01:57] [info] [3:Step: Technical [Section 2 · Codex]] Sent to Codex",
        "[14:02:41] [warn] [3] WARNING: slow response",
        "[14:03:09] [error] [4:Merge: Technical] ERROR: merge failed",
        "",
      ].join("\n"),
      day,
    );
    expect(
      entries.map(({ line, session, label, level }) => ({
        line,
        session,
        label,
        level,
      })),
    ).toEqual([
      { line: "Starting review", session: null, label: null, level: "info" },
      {
        line: "Sent to Codex",
        session: 3,
        label: "Step: Technical [Section 2 · Codex]",
        level: "info",
      },
      {
        line: "WARNING: slow response",
        session: 3,
        label: null,
        level: "warn",
      },
      {
        line: "ERROR: merge failed",
        session: 4,
        label: "Merge: Technical",
        level: "error",
      },
    ]);
    expect(entries.map((entry) => fmtClock(entry.t))).toEqual([
      "14:01:56",
      "14:01:57",
      "14:02:41",
      "14:03:09",
    ]);
    // summarizeLogs keeps a session's first label.
    expect(summarizeLogs(entries).sessions.map((s) => s.label)).toEqual([
      "Step: Technical [Section 2 · Codex]",
      "Merge: Technical",
    ]);
  });

  it("keeps bracketed text that is not a session tag", () => {
    const [stderr, plain] = parseRunLog(
      "[09:00:00] [stderr] [stderr] noise\r\n[09:00:01] [stdout] [out] progress\r\n",
      day,
    );
    expect(stderr).toMatchObject({
      line: "[stderr] noise",
      session: null,
      level: "stderr",
    });
    expect(plain).toMatchObject({ line: "[out] progress", session: null });
  });

  it("joins lines without a timestamp to the line before", () => {
    const entries = parseRunLog(
      "stray first line\n[10:00:00] [error] [2:Step: A] ERROR: failed\n  at step A\n\n  caused by B\n",
      day,
    );
    expect(entries).toHaveLength(2);
    expect(entries[0]).toMatchObject({
      line: "stray first line",
      session: null,
    });
    expect(entries[1].line).toBe("ERROR: failed\n  at step A\n\n  caused by B");
    expect(entries[1].session).toBe(2);
  });

  it("moves to the next day when the clock passes midnight", () => {
    const entries = parseRunLog(
      "[23:59:58] [info] late\n[00:00:03] [info] early\n[00:00:02] [info] same day\n",
      day,
    );
    expect(entries[1].t - entries[0].t).toBe(5_000);
    expect(entries[2].t - entries[1].t).toBe(-1_000);
    expect(new Date(entries[0].t).getDate()).toBe(4);
    expect(new Date(entries[1].t).getDate()).toBe(5);
  });
});

describe("filterLogs and logText", () => {
  const entries = parseRunLog(
    "[08:00:00] [info] [1:Step: A] one\n[08:00:01] [warn] [1:Step: A] two\n[08:00:02] [error] [2:Step: B] three\n",
    day,
  );

  it("filters by session, level and text", () => {
    expect(filterLogs(entries, "master", "all", "").length).toBe(3);
    expect(filterLogs(entries, 1, "all", "").map((e) => e.line)).toEqual([
      "one",
      "two",
    ]);
    expect(filterLogs(entries, "master", "warn", "").length).toBe(2);
    expect(filterLogs(entries, "master", "error", "").length).toBe(1);
    expect(filterLogs(entries, "master", "all", " THREE ").length).toBe(1);
  });

  it("copies lines with or without their times", () => {
    expect(logText(entries.slice(0, 2), false)).toBe("one\ntwo");
    expect(logText(entries.slice(0, 1), true)).toBe("[08:00:00] one");
  });

  it("names each line's call when the lines mix calls", () => {
    expect(mixesCalls(entries.slice(0, 2))).toBe(false);
    expect(mixesCalls(entries)).toBe(true);
    expect(logText(entries, false)).toBe("A · one\nA · two\nB · three");
    // A view that mixes calls keeps naming them when a search narrows it.
    expect(logText(entries.slice(0, 2), false, true)).toBe("A · one\nA · two");
    expect(
      filterLogs(entries, "master", "all", "b").map((e) => e.line),
    ).toEqual(["three"]);
    expect(filterLogs(entries, 1, "all", "a")).toEqual([]);
  });

  it("leaves streaming previews out of every view", () => {
    const live: LogEntry = {
      ...entries[0],
      line: "Writing response…",
      response: { text: "1. A comment", state: "streaming" },
    };
    const done: LogEntry = {
      ...live,
      line: "Response received (12s)",
      response: { text: "1. A comment", state: "complete" },
    };
    expect(filterLogs([live, done], "master", "all", "")).toEqual([done]);
    expect(filterLogs([live, done], 1, "all", "")).toEqual([done]);
  });
});
