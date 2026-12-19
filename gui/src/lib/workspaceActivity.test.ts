import { describe, expect, it } from "vitest";
import {
  displayPath,
  liveLabel,
  MAX_LISTED_STEPS,
  shownCommand,
  turnWork,
  workByMessage,
  workDuration,
  workSteps,
  workSummary,
} from "./workspaceActivity";
import type {
  ConversationTurn,
  TranscriptItem,
} from "./workbench/sessionTypes";

const turn = (
  id: string,
  createdAt = "2026-12-16T10:00:00Z",
  terminalAt: string | null = "2026-12-16T10:01:12Z",
): ConversationTurn => ({
  id,
  bindingId: "b",
  clientSubmissionId: `s-${id}`,
  providerTurnId: id,
  state: terminalAt ? "completed" : "inProgress",
  error: null,
  createdAt,
  updatedAt: createdAt,
  terminalAt,
});
let next = 0;
const item = (
  turnId: string,
  itemKind: string,
  payload: Record<string, unknown>,
): TranscriptItem => ({
  id: `item-${(next += 1)}`,
  turnId,
  providerItemId: `p-${next}`,
  itemKind,
  payload,
  isFinal: true,
  createdAt: "2026-12-16T10:00:00Z",
  updatedAt: "2026-12-16T10:00:00Z",
});

describe("workSteps", () => {
  it("describes ChatGPT commands, reads, edits and searches", () => {
    expect(
      workSteps(
        "commandExecution",
        {
          id: "c1",
          command: "/bin/zsh -lc 'stata -b do analysis/main.do'",
          commandActions: [{ type: "unknown", command: "stata" }],
          cwd: "/p",
          durationMs: 18_000,
          status: "completed",
        },
        ["/p"],
      ),
    ).toEqual([
      expect.objectContaining({
        category: "command",
        verb: "Ran",
        detail: "stata -b do analysis/main.do",
        code: true,
        durationMs: 18_000,
        live: "Running a command",
      }),
    ]);
    const reads = workSteps("commandExecution", {
      id: "c2",
      command: "cat a.do b.do",
      commandActions: [
        { type: "read", command: "cat", name: "a.do", path: "/p/a.do" },
        { type: "read", command: "cat", name: "b.do", path: "b.do" },
      ],
      cwd: "/p",
      status: "completed",
    });
    expect(reads.map((step) => [step.verb, step.detail])).toEqual([
      ["Read", "a.do"],
      ["Read", "b.do"],
    ]);
    expect(
      workSteps(
        "fileChange",
        {
          id: "f",
          status: "declined",
          changes: [
            { path: "/p/paper/results.tex", kind: { type: "update" } },
            { path: "/p/new.tex", kind: { type: "add" } },
          ],
        },
        ["/p"],
      ).map((step) => [step.verb, step.detail, step.state]),
    ).toEqual([
      ["Edited", "paper/results.tex", "declined"],
      ["Created", "new.tex", "declined"],
    ]);
    expect(
      workSteps("webSearch", { id: "w", query: "spillovers" })[0],
    ).toMatchObject({ verb: "Searched the web for", detail: "spillovers" });
  });

  it("describes API and Claude Code tool calls by their tool", () => {
    const call = (tool: string, input: unknown, status = "completed") =>
      workSteps("toolCall", { id: tool, tool, input, status })[0];
    expect(call("Bash", '{"command":"ls data"}')).toMatchObject({
      category: "command",
      detail: "ls data",
      code: true,
    });
    expect(
      call("mcp__pipeline__project_read", '{"path":"analysis/main.do"}'),
    ).toMatchObject({ category: "read", live: "Reading analysis/main.do" });
    // Arguments cut short at the size limit still name their file.
    expect(
      call("project_edit", '{"path":"paper/results.tex","content":"\\\\begin'),
    ).toMatchObject({ category: "edit", detail: "paper/results.tex" });
    expect(call("WebSearch", '{"query":"minimum wage"}')).toMatchObject({
      category: "search",
      live: "Searching the web",
    });
    expect(call("workbench_paper_page", '{"page":4}')).toMatchObject({
      verb: "Viewed",
      detail: "page 4 of the paper",
    });
    expect(call("shell", "{}", "failed")).toMatchObject({ state: "failed" });
    expect(call("something_new", "{}")).toMatchObject({
      category: "tool",
      verb: "Used",
      detail: "something new",
    });
  });

  it("leaves out reasoning, messages and kinds it does not know", () => {
    expect(workSteps("reasoning", { id: "r", summary: ["…"] })).toEqual([]);
    expect(workSteps("agentMessage", { id: "a", text: "Hi" })).toEqual([]);
    expect(workSteps("hookPrompt", { id: "h" })).toEqual([]);
    expect(workSteps("toolCall", null)).toEqual([]);
  });
});

describe("labels", () => {
  it("names the step in progress", () => {
    expect(
      liveLabel("fileChange", {
        id: "f",
        status: "inProgress",
        changes: [
          { path: "a.tex", kind: { type: "update" } },
          { path: "b.tex", kind: { type: "update" } },
        ],
      }),
    ).toBe("Editing 2 files");
    expect(liveLabel("reasoning", { id: "r" })).toBeNull();
  });

  it("shortens commands, paths and durations", () => {
    expect(shownCommand("bash -lc \"rg 'beta' analysis\"")).toBe(
      "rg 'beta' analysis",
    );
    expect(shownCommand("python run.py")).toBe("python run.py");
    expect(
      displayPath("/Users/me/paper/tables/t2.tex", ["/Users/me/paper"]),
    ).toBe("tables/t2.tex");
    expect(displayPath("/Users/me/elsewhere/deep/x.do", [])).toBe(
      "…/elsewhere/deep/x.do",
    );
    expect(workDuration(400)).toBe("1s");
    expect(workDuration(72_000)).toBe("1m 12s");
    expect(workDuration(120_000)).toBe("2m");
    expect(workDuration(3_840_000)).toBe("1h 4m");
  });
});

describe("turnWork", () => {
  const items = [
    item("t1", "userMessage", { text: "Rerun table 2" }),
    item("t1", "commandExecution", {
      id: "c1",
      command: "cat main.do",
      commandActions: [{ type: "read", path: "main.do" }],
      status: "completed",
    }),
    item("t1", "commandExecution", {
      id: "c2",
      command: "cat main.do",
      commandActions: [{ type: "read", path: "main.do" }],
      status: "completed",
    }),
    item("t1", "commandExecution", {
      id: "c3",
      command: "stata -b do main.do",
      commandActions: [],
      status: "completed",
    }),
    item("t1", "fileChange", {
      id: "f",
      status: "completed",
      changes: [
        { path: "a.tex", kind: { type: "update" } },
        { path: "b.tex", kind: { type: "update" } },
      ],
    }),
    item("t1", "agentMessage", { text: "Let me check." }),
    item("t1", "agentMessage", { text: "Done." }),
    item("t2", "userMessage", { text: "Thanks" }),
    item("t2", "agentMessage", { text: "You're welcome." }),
  ];

  it("sums each finished response and anchors it to its answer", () => {
    const work = turnWork(items, [turn("t1"), turn("t2")], true);
    const first = work.get("t1")!;
    expect(first.anchorId).toBe(items[6].id);
    expect(first.after).toBe(false);
    expect(workSummary(first)).toBe(
      "Worked for 1m 12s · read 1 file · ran 1 command · edited 2 files",
    );
    // A response with no tool activity gets no line at all.
    expect(work.has("t2")).toBe(false);
    expect(workByMessage(work).get(items[6].id)).toBe(first);
  });

  it("waits for the running response and for an unloaded opening", () => {
    expect(turnWork(items, [turn("t1", undefined, null)], true).has("t1")).toBe(
      false,
    );
    expect(turnWork(items.slice(1), [turn("t1")], false).has("t1")).toBe(false);
    expect(turnWork(items.slice(1), [turn("t1")], true).has("t1")).toBe(true);
  });

  it("follows the researcher's message when the response wrote no answer", () => {
    const stopped = [items[0], items[3]];
    const work = turnWork(stopped, [turn("t1")], true).get("t1")!;
    expect(work).toMatchObject({ anchorId: items[0].id, after: true });
  });

  it("bounds the listed steps but counts them all", () => {
    const many = [
      item("t3", "userMessage", { text: "Go" }),
      ...Array.from({ length: MAX_LISTED_STEPS + 5 }, (_, index) =>
        item("t3", "toolCall", {
          id: `x${index}`,
          tool: "shell",
          input: `{"command":"echo ${index}"}`,
          status: "completed",
        }),
      ),
      item("t3", "agentMessage", { text: "Done" }),
    ];
    const work = turnWork(many, [turn("t3")], true).get("t3")!;
    expect(work.steps).toHaveLength(MAX_LISTED_STEPS);
    expect(work.hidden).toBe(5);
    expect(work.counts.command).toBe(MAX_LISTED_STEPS + 5);
  });
});
