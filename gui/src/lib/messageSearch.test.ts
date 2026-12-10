import { expect, it } from "vitest";
import { messageSearchEntries } from "./messageSearch";
import type { MessageSearchHit } from "./workbench/messageSearchClient";
import { assistantLabel } from "./secondModel";

const hit = (overrides: Partial<MessageSearchHit>): MessageSearchHit => ({
  sessionId: "talk",
  sessionTitle: "Standard errors",
  workspaceId: "trade",
  projectName: "Trade paper",
  itemId: "answer",
  speaker: "assistant",
  runtime: "claude",
  createdAt: "2026-03-01T09:00:05Z",
  excerpt: "Use clustered errors by firm",
  ...overrides,
});

it("names the conversation, who wrote the message, its project, and its date", () => {
  const day = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
  const [answer, prompt, unreadable] = messageSearchEntries(
    [
      hit({}),
      hit({
        itemId: "prompt",
        speaker: "you",
        runtime: null,
        workspaceId: null,
        projectName: null,
      }),
      hit({ itemId: "old", runtime: "codex", createdAt: "not a date" }),
    ],
    "Clustered Errors",
  );
  expect(answer).toMatchObject({
    id: "message:answer",
    group: "Messages",
    label: "Standard errors",
    text: "Use clustered errors by firm",
    matchedQuery: "clustered errors",
    projectId: "trade",
    sessionId: "talk",
    messageId: "answer",
    order: 1,
  });
  expect(answer.hint).toBe(
    `Claude · Trade paper · ${day.format(new Date("2026-03-01T09:00:05Z"))}`,
  );
  expect(prompt.hint).toMatch(/^You · No project · /);
  expect(prompt.projectId).toBeNull();
  expect(prompt.order).toBe(2);
  // A date that cannot be read is left out rather than shown wrong.
  expect(unreadable.hint).toBe(`${assistantLabel("codex")} · Trade paper`);
});
