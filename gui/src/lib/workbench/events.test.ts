import { expect, it } from "vitest";
import { decodeConversationEvent } from "./events";

it("preserves extensions and malformed known payloads without inventing identity", () => {
  const extended = {
    kind: "futureEvent",
    epoch: 4,
    extra: { untouched: true },
  };
  expect(decodeConversationEvent(extended)).toEqual({
    known: false,
    event: extended,
  });
  expect(
    decodeConversationEvent({ kind: "turnCompleted", epoch: 4 }).known,
  ).toBe(false);
  const event = {
    kind: "turnCompleted",
    epoch: 4,
    threadId: "t",
    turnId: "u",
    status: "completed",
    extra: true,
  };
  const decoded = decodeConversationEvent(event);
  expect(decoded).toEqual({ known: true, event });
  if (decoded.known && decoded.event.kind === "turnCompleted")
    expect(decoded.event.status.toUpperCase()).toBe("COMPLETED");
});
