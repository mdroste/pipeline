import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

import {
  AUTOMATION_STATUS_GROUPS,
  automationFilterLabels,
  automationListQuery,
  automationListView,
  automationTypeLabel,
} from "./automationClient";
import { workStatus } from "./workStatus";

describe("automation presentation", () => {
  it("names each automation by the starting point the researcher chose", () => {
    expect(automationTypeLabel({ kind: "task", template: "review" })).toBe(
      "Review and revise",
    );
    expect(automationTypeLabel({ kind: "task", template: "followUp" })).toBe(
      "Follow-up",
    );
    expect(automationTypeLabel({ kind: "task", template: "input" })).toBe(
      "Wait for input",
    );
    expect(automationTypeLabel({ kind: "task", template: null })).toBe(
      "Custom steps",
    );
    expect(automationTypeLabel({ kind: "research" })).toBe("Investigation");
    expect(automationTypeLabel({ kind: "discovery" })).toBe("Discovery");
  });

  it("knows which list holds an automation, as the backend splits them", () => {
    expect(automationListView("task", "finished")).toBe("history");
    expect(automationListView("task", "attention")).toBe("active");
    expect(automationListView("research", "exhausted")).toBe("history");
    expect(automationListView("research", "paused")).toBe("active");
    expect(automationListView("discovery", "blocked")).toBe("history");
    expect(automationListView("discovery", "awaitingSelection")).toBe("active");
  });

  it("filters by status group and type, translating to raw states", () => {
    expect(
      automationListQuery("active", {
        query: "",
        project: "",
        kind: "review",
        state: "needs-you",
      }),
    ).toEqual({
      query: "",
      project: "",
      kind: "task",
      template: "review",
      state: "",
      states: AUTOMATION_STATUS_GROUPS.active[0].states,
    });
    const history = automationListQuery("history", {
      query: "",
      project: "",
      kind: "research",
      state: "stopped",
    });
    expect(history).toMatchObject({ kind: "research", template: "" });
    expect(history.states).toEqual(["cancelled", "stopped", "blocked"]);
  });

  it("keeps Dashboard sections saved with a plain kind and raw state", () => {
    expect(
      automationListQuery("active", {
        query: "",
        project: "",
        kind: "task",
        state: "paused",
      }),
    ).toMatchObject({
      kind: "task",
      template: "",
      state: "paused",
      states: [],
    });
    expect(
      automationFilterLabels("active", { kind: "task", state: "paused" }),
    ).toEqual({ type: "Step automations", status: "Paused" });
    expect(
      automationFilterLabels("history", { kind: "discovery", state: "limit" }),
    ).toEqual({ type: "Discovery", status: "Limit reached" });
  });

  it("labels every filter group with the shared status word of its states", () => {
    for (const groups of Object.values(AUTOMATION_STATUS_GROUPS))
      for (const group of groups)
        if (group.id !== "waiting")
          expect(
            group.states.some(
              (state) => workStatus(state).label === group.label,
            ),
          ).toBe(true);
  });
});

describe("discovery names", () => {
  it("names a discovery by the first line of its topic, up to 80 characters", async () => {
    const { discoveryTitle } = await import("./discoveryClient");
    expect(discoveryTitle("Menu costs\nand pass-through in retail")).toBe(
      "Menu costs",
    );
    const long = "Pricing ".repeat(20);
    const title = discoveryTitle(long);
    expect(title).toHaveLength(80);
    expect(title.endsWith("…")).toBe(true);
    expect(discoveryTitle("   ")).toBe("Research discovery");
  });
  it("lists a discovery under its short name", async () => {
    const { invoke } = await import("@tauri-apps/api/core");
    const { automationClient } = await import("./automationClient");
    vi.mocked(invoke).mockResolvedValueOnce([
      { kind: "discovery", id: "d", name: "Labor markets\nwith detail" },
      { kind: "task", id: "t", name: "Line one\nline two" },
    ]);
    const rows = await automationClient.list("active");
    expect(rows.map((r) => r.name)).toEqual([
      "Labor markets",
      "Line one\nline two",
    ]);
  });
});
