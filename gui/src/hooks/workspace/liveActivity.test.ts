import { expect, it } from "vitest";
import { createStreamStore } from "./streamStore";
import { liveActivityFor, liveStep, observeLiveActivity } from "./liveActivity";
import type { WorkbenchEvent } from "../../lib/workbench/runtimeTypes";

const here = { record: true, sessionId: "s1", root: "/p" };
const event = (kind: string, extra: Partial<WorkbenchEvent> = {}) =>
  ({
    kind,
    epoch: 1,
    threadId: "thread",
    turnId: "turn",
    ...extra,
  }) as WorkbenchEvent;
const command = event("itemStarted", {
  itemId: "c1",
  itemKind: "commandExecution",
  item: {
    id: "c1",
    command: "stata -b do main.do",
    commandActions: [],
    status: "inProgress",
  },
});
const read = event("itemStarted", {
  itemId: "r1",
  itemKind: "toolCall",
  item: {
    id: "r1",
    tool: "project_read",
    input: '{"path":"/p/analysis/main.do"}',
    status: "inProgress",
  },
});

it("names the newest running step until it ends", () => {
  const stream = createStreamStore();
  const store = liveActivityFor(stream);
  expect(liveActivityFor(stream)).toBe(store);
  observeLiveActivity(stream, event("turnStarted"), here);
  expect(liveStep(store.get(), "s1")).toBeNull();
  observeLiveActivity(stream, command, here);
  expect(liveStep(store.get(), "s1")).toBe("Running a command");
  observeLiveActivity(stream, read, here);
  expect(liveStep(store.get(), "s1")).toBe("Reading analysis/main.do");
  observeLiveActivity(stream, event("itemCompleted", { itemId: "r1" }), {
    ...here,
    record: false,
  });
  expect(liveStep(store.get(), "s1")).toBe("Running a command");
  // Another conversation on screen does not show this response's step.
  expect(liveStep(store.get(), "s2")).toBeNull();
  observeLiveActivity(stream, event("turnCompleted"), here);
  expect(store.get()).toBeNull();
});

it("ignores text, reasoning and responses this page does not stream", () => {
  const stream = createStreamStore();
  const store = liveActivityFor(stream);
  let changes = 0;
  store.subscribe(() => (changes += 1));
  observeLiveActivity(stream, command, { ...here, record: false });
  observeLiveActivity(
    stream,
    event("agentMessageDelta", { itemId: "a", delta: "Hello" }),
    here,
  );
  observeLiveActivity(
    stream,
    event("itemStarted", {
      itemId: "r",
      itemKind: "reasoning",
      item: { id: "r" },
    }),
    here,
  );
  expect(changes).toBe(0);
  observeLiveActivity(stream, command, here);
  observeLiveActivity(stream, event("connectionClosed", { reason: "x" }), here);
  expect(store.get()).toBeNull();
  expect(changes).toBe(2);
});
