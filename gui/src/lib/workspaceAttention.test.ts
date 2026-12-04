import { expect, it } from "vitest";
import { pendingRequestSessions } from "./workspaceAttention";
const key = (epoch: number, requestId: string | number) =>
  JSON.stringify([epoch, requestId]);
it("retains attention until each pending request resolves and distinguishes numeric and string IDs", () => {
  let ids = pendingRequestSessions(new Map(), {
    epoch: 1,
    kind: "serverRequest",
    requestId: 1,
  });
  ids = pendingRequestSessions(ids, {
    epoch: 1,
    kind: "serverRequest",
    requestId: "1",
    sessionId: "conversation-a",
  });
  ids = pendingRequestSessions(ids, {
    epoch: 1,
    kind: "serverRequestResolved",
    requestId: 1,
  });
  expect([...ids]).toEqual([[key(1, "1"), "conversation-a"]]);
  ids = pendingRequestSessions(ids, {
    epoch: 1,
    kind: "serverRequestResolved",
    requestId: 1,
  });
  expect(ids.size).toBe(1);
  expect(
    pendingRequestSessions(ids, { epoch: 1, kind: "connectionClosed" }).size,
  ).toBe(0);
});

it("clears only the requests of the runtime connection that closed", () => {
  // Codex and Claude run side by side with disjoint epochs and may reuse ids.
  const codex = 1;
  const claude = 2 ** 40;
  let ids = pendingRequestSessions(new Map(), {
    epoch: codex,
    kind: "serverRequest",
    requestId: 0,
    sessionId: "codex-chat",
  });
  ids = pendingRequestSessions(ids, {
    epoch: claude,
    kind: "serverRequest",
    requestId: 0,
    sessionId: "claude-chat",
  });
  expect(ids.size).toBe(2);
  const resolved = pendingRequestSessions(ids, {
    epoch: codex,
    kind: "serverRequestResolved",
    requestId: 0,
  });
  expect([...resolved.values()]).toEqual(["claude-chat"]);
  const closed = pendingRequestSessions(ids, {
    epoch: codex,
    kind: "connectionClosed",
  });
  expect([...closed.values()]).toEqual(["claude-chat"]);
  const other = pendingRequestSessions(ids, {
    epoch: 7,
    kind: "connectionClosed",
  });
  expect(other).toBe(ids);
});

it("returns the same map for an event that changes nothing", () => {
  const ids = new Map([[key(1, "1"), "conversation-a"]]);
  for (const event of [
    { kind: "agentMessageDelta", delta: "word", itemId: "item" },
    { kind: "turnStarted", requestId: 9 },
    { kind: "serverRequestResolved", requestId: "unknown" },
    { kind: "serverRequest", requestId: "1", sessionId: "conversation-a" },
  ])
    expect(pendingRequestSessions(ids, { epoch: 1, ...event })).toBe(ids);
  const none = new Map();
  expect(
    pendingRequestSessions(none, { epoch: 1, kind: "connectionClosed" }),
  ).toBe(none);
});

it("leaves the map it was given unchanged", () => {
  const ids = new Map([[key(1, "1"), null]]);
  pendingRequestSessions(ids, {
    epoch: 1,
    kind: "serverRequest",
    requestId: 2,
  });
  pendingRequestSessions(ids, {
    epoch: 1,
    kind: "serverRequestResolved",
    requestId: "1",
  });
  pendingRequestSessions(ids, { epoch: 1, kind: "connectionClosed" });
  expect([...ids]).toEqual([[key(1, "1"), null]]);
});

it("records a later conversation for a request it already holds", () => {
  const ids = pendingRequestSessions(new Map([[key(1, 1), null]]), {
    epoch: 1,
    kind: "serverRequest",
    requestId: 1,
    sessionId: "conversation-a",
  });
  expect([...ids]).toEqual([[key(1, 1), "conversation-a"]]);
});
