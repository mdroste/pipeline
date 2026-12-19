import { describe, expect, it } from "vitest";
import {
  accessLabel,
  accessLevel,
  accessOptions,
  accessSettings,
  savedAccessMode,
} from "./conversationAccess";

describe("conversation access", () => {
  it("names one level for the access mode and approvals together", () => {
    expect(accessLevel("inspect", "sandbox", true)).toBe("read");
    expect(accessLevel("edit", "ask", true)).toBe("ask");
    expect(accessLevel(null, "auto", true)).toBe("review");
    expect(accessLevel(null, "sandbox", true)).toBe("free");
    // Connections without approval prompts only read or edit.
    expect(accessLevel("edit", "ask", false)).toBe("free");
  });

  it("saves both settings for a level", () => {
    expect(accessSettings("read")).toEqual({
      mode: "inspect",
      approvalMode: "ask",
    });
    expect(accessSettings("ask")).toEqual({
      mode: "edit",
      approvalMode: "ask",
    });
    expect(accessSettings("review")).toEqual({
      mode: "edit",
      approvalMode: "auto",
    });
    expect(accessSettings("free")).toEqual({
      mode: "edit",
      approvalMode: "sandbox",
    });
  });

  it("uses the same words for every connection and names who reviews", () => {
    expect(accessOptions("Claude", true).map((option) => option.label)).toEqual(
      ["Read only", "Ask before changes", "Automatic review", "Work freely"],
    );
    expect(accessOptions("Claude", true)[2].description).toContain("Claude");
    expect(
      accessOptions("OpenAI", false).map((option) => option.short),
    ).toEqual(["Read", "Work"]);
  });

  it("labels a conversation from what it saved and its connection's default", () => {
    expect(accessLabel({}, "codex", "ChatGPT")).toBe("Ask before changes");
    expect(accessLabel({}, "claude", "Claude")).toBe("Work freely");
    expect(accessLabel({ mode: "inspect" }, "claude", "Claude")).toBe(
      "Read only",
    );
    expect(savedAccessMode({ mode: "other" })).toBeNull();
  });
});
