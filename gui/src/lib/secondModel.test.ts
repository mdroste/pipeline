import { expect, it } from "vitest";
import {
  OPINION_REQUEST,
  parseAddress,
  passageRequest,
  savedSecondModel,
  secondKind,
  secondModel,
  secondModelSetting,
  secondModelChoices,
  secondSubmissionId,
  assistantLabel,
  answerModel,
} from "./secondModel";
import { roleFor, shownMessages } from "./workspaceTranscript";
import type {
  ConversationTurn,
  TranscriptItem,
} from "./workbench/sessionTypes";

it("reads the second model only when it differs from the conversation’s own", () => {
  expect(secondModel({ secondModel: { runtime: "claude" } })).toBe("claude");
  expect(
    secondModel({ runtime: "claude", secondModel: { runtime: "codex" } }),
  ).toBe("codex");
  expect(
    secondModel({ runtime: "claude", secondModel: { runtime: "claude" } }),
  ).toBeNull();
  expect(secondModel({ secondModel: { runtime: "unknown" } })).toBeNull();
  expect(secondModel({ secondModel: null })).toBeNull();
  expect(secondModel(undefined)).toBeNull();
  expect(
    secondModelChoices("claude").map((choice) => choice.value),
  ).not.toContain("claude");
});

it("names the kind of turn in its submission ID", () => {
  for (const kind of ["opinion", "independent", "reply"] as const)
    expect(secondKind(secondSubmissionId(kind))).toBe(kind);
  expect(secondKind("submission-1")).toBeNull();
  expect(secondKind("second-model-1")).toBeNull();
  expect(secondKind(null)).toBeNull();
});

it("addresses a message that starts with @", () => {
  const choices = [
    { id: "second", label: "Claude" },
    { id: "both", label: "Both" },
  ];
  expect(parseAddress("@", choices)).toEqual({ partial: "" });
  expect(parseAddress("@cl", choices)).toEqual({ partial: "cl" });
  expect(parseAddress("@claude is this right?", choices)).toEqual({
    done: "second",
    rest: "is this right?",
  });
  expect(parseAddress("@Both compare these", choices)).toEqual({
    done: "both",
    rest: "compare these",
  });
  // A name nobody has, an address later in the text, and an email are text.
  expect(parseAddress("@smith2020 says otherwise", choices)).toBeNull();
  expect(parseAddress("see @claude", choices)).toBeNull();
  expect(parseAddress("@ alone", choices)).toBeNull();
  // Names with a space are typed without it.
  expect(
    parseAddress("@openai check", [{ id: "openai-api", label: "OpenAI API" }]),
  ).toEqual({ done: "openai-api", rest: "check" });
});

const item = (
  id: string,
  kind: string,
  turnId: string | null,
  text: string,
  runtime?: string,
): TranscriptItem => ({
  id,
  turnId,
  providerItemId: id,
  itemKind: kind,
  payload: { text, ...(runtime ? { runtime } : {}) },
  isFinal: true,
  createdAt: id,
  updatedAt: id,
});
const turn = (id: string, submission: string) =>
  ({ id, clientSubmissionId: submission }) as ConversationTurn;

it("shows a second opinion without the request that asked for it", () => {
  const items = [
    item("1", "userMessage", "t1", "Should we cluster by firm?"),
    item("2", "agentMessage", "t1", "Yes."),
    item("3", "userMessage", "t2", OPINION_REQUEST, "claude"),
    item("4", "agentMessage", "t2", "Holds with one correction.", "claude"),
    item("5", "userMessage", "t3", "Why two-way?", "claude"),
    item("6", "agentMessage", "t3", "Because of serial correlation.", "claude"),
    item("7", "userMessage", "t4", "Is it robust?"),
    item("8", "agentMessage", "t4", "Yes, to both."),
    item("9", "userMessage", "t5", "Is it robust?", "claude"),
    item("10", "agentMessage", "t5", "Mostly.", "claude"),
    item("11", "reasoning", "t5", "thinking"),
  ];
  const turns = [
    turn("t1", "submission-1"),
    turn("t2", "second-opinion-1"),
    turn("t3", "second-reply-1"),
    turn("t4", "submission-2"),
    turn("t5", "second-independent-1"),
  ];
  expect(shownMessages(items, turns).map((shown) => shown.id)).toEqual([
    "1",
    "2",
    "4",
    // A message addressed to the second model is the researcher's own.
    "5",
    "6",
    "7",
    "8",
    // An independent answer follows the question it shares.
    "10",
  ]);
  expect(roleFor(items[3])).toBe("Claude");
  expect(roleFor(items[1])).toBe("ChatGPT");
  // An old page arrives without its turns; the request is known by its text.
  expect(shownMessages(items.slice(0, 4), []).map((shown) => shown.id)).toEqual(
    ["1", "2", "4"],
  );
});

it("keeps the second model’s model and thinking only once they are chosen", () => {
  expect(
    secondModelSetting({
      secondModel: { runtime: "claude", model: "opus", effort: "high" },
    }),
  ).toEqual({ runtime: "claude", model: "opus", effort: "high" });
  expect(secondModelSetting({ secondModel: { runtime: "claude" } })).toEqual({
    runtime: "claude",
    model: "",
    effort: "",
  });
  expect(
    savedSecondModel({ runtime: "claude", model: "opus", effort: "high" }),
  ).toEqual({ runtime: "claude", model: "opus", effort: "high" });
  // Thinking belongs to a chosen model; Automatic saves the connection only.
  expect(
    savedSecondModel({ runtime: "claude", model: "", effort: "high" }),
  ).toEqual({ runtime: "claude" });
  expect(savedSecondModel(null)).toBeNull();
});

it("shows a request about a selected passage, quoting what was checked", () => {
  const request = passageRequest("  Cluster by firm.\n\nNot by year.  ");
  expect(request).toBe(
    "Second opinion on this passage:\n\n> Cluster by firm.\n>\n> Not by year.",
  );
  const items = [
    item("1", "agentMessage", "t1", "Cluster by firm. Not by year."),
    item("2", "userMessage", "t2", request, "claude"),
    item("3", "agentMessage", "t2", "Holds.", "claude"),
  ];
  const turns = [turn("t1", "submission-1"), turn("t2", "second-opinion-1")];
  expect(shownMessages(items, turns).map((shown) => shown.id)).toEqual([
    "1",
    "2",
    "3",
  ]);
});

it("names every answer by its model family, as the native history does", () => {
  expect(
    ["codex", "claude", "claude-code-api", "anthropic-api", "openai-api"].map(
      assistantLabel,
    ),
  ).toEqual(["ChatGPT", "Claude", "Claude", "Claude", "OpenAI"]);
  expect(assistantLabel("google-api")).toBe("Gemini");
  expect(assistantLabel("local")).toBe("Local model");
  expect(assistantLabel(undefined)).toBe("ChatGPT");
  // Connections stay apart where they are choices.
  expect(secondModelChoices("codex").map((choice) => choice.label)).toContain(
    "Claude Code with Console billing",
  );
  expect(answerModel({ model: " opus " })).toBe("opus");
  expect(answerModel({ runtime: "codex" })).toBe("");
});
