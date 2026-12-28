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
    expect(accessLevel("edit", "auto", true)).toBe("review");
    expect(accessLevel("edit", "sandbox", true)).toBe("free");
    // Approvals alone don't say whether the assistant may edit at all.
    expect(accessLevel(null, "sandbox", true)).toBeNull();
    // A connection with no reviewer asks where one was chosen.
    expect(accessLevel("edit", "ask", false)).toBe("ask");
    expect(accessLevel("edit", "auto", false)).toBe("ask");
    expect(accessLevel("edit", "sandbox", false)).toBe("free");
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
    // Only commands are reviewed; a Pipeline tool's edits are not.
    expect(accessOptions("Claude", true)[2].description).toBe(
      "Edits files without asking. Claude reviews requests to run commands and allows the ones it judges safe.",
    );
    expect(
      accessOptions("OpenAI", false).map((option) => option.label),
    ).toEqual(["Read only", "Ask before changes", "Work freely"]);
  });

  it("labels a conversation from what it saved or inherits, never a guess", () => {
    // A new conversation inherits read-only access on every connection.
    for (const runtime of ["codex", "claude", "openai-api"] as const)
      expect(accessLabel({}, runtime, "Assistant", "inspect")).toBe(
        "Read only",
      );
    expect(accessLabel({}, "codex", "ChatGPT", "edit")).toBe(
      "Ask before changes",
    );
    expect(accessLabel({}, "claude", "Claude", "edit")).toBe("Work freely");
    expect(accessLabel({}, "local", "Assistant", "edit")).toBe("Work freely");
    expect(
      accessLabel({ approvalMode: "ask" }, "local", "Assistant", "edit"),
    ).toBe("Ask before changes");
    // Its own choice wins over the inherited one.
    expect(accessLabel({ mode: "inspect" }, "claude", "Claude", "edit")).toBe(
      "Read only",
    );
    expect(accessLabel({}, "claude", "Claude")).toBeUndefined();
    expect(savedAccessMode({ mode: "other" })).toBeNull();
  });
});
