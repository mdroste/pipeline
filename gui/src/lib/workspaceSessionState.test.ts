import { expect, it } from "vitest";
import type { ConversationSnapshot } from "./workbench/sessionTypes";
import { keepNewerSession, listedSessions } from "./workspaceSessionState";

const snapshot = (
  items: string[],
  olderCursor: string | null,
  revision = 1,
  sessionId = "s1",
) =>
  ({
    session: { id: sessionId, revision },
    workspace: { id: "w1" },
    sequence: revision,
    activeBinding: null,
    turns: [],
    items: items.map((id) => ({ id })),
    olderCursor: olderCursor && { createdAt: olderCursor, id: olderCursor },
  }) as unknown as ConversationSnapshot;

const ids = (value: ConversationSnapshot) => value.items.map((item) => item.id);

it("keeps earlier pages the researcher loaded when the newest page is read again", () => {
  const onScreen = snapshot(["a", "b", "c", "d", "e"], "before-a");
  const reread = keepNewerSession(
    onScreen,
    snapshot(["c", "d", "e", "f"], "c"),
  );
  expect(ids(reread)).toEqual(["a", "b", "c", "d", "e", "f"]);
  expect(reread.olderCursor).toEqual(onScreen.olderCursor);
});

it("takes the read as it is when it does not overlap what is on screen", () => {
  const onScreen = snapshot(["a", "b"], "before-a");
  const read = snapshot(["x", "y"], "x");
  expect(ids(keepNewerSession(onScreen, read))).toEqual(["x", "y"]);
  expect(keepNewerSession(onScreen, read).olderCursor).toEqual(
    read.olderCursor,
  );
  const unpaged = snapshot(["c", "d"], "c");
  expect(keepNewerSession(snapshot(["c", "d"], "c"), unpaged).olderCursor).toBe(
    unpaged.olderCursor,
  );
});

it("never mixes transcripts from two conversations", () => {
  const read = snapshot(["b", "c"], "b", 1, "s2");
  expect(keepNewerSession(snapshot(["a", "b", "c"], null), read)).toBe(read);
});

it("keeps newer session fields while merging earlier pages", () => {
  const onScreen = snapshot(["a", "b", "c"], null, 5);
  const merged = keepNewerSession(onScreen, snapshot(["b", "c", "d"], "b", 4));
  expect(merged.session).toBe(onScreen.session);
  expect(ids(merged)).toEqual(["a", "b", "c", "d"]);
  expect(merged.olderCursor).toBeNull();
});

it("lists only conversations that were used, or are known to be in use now", () => {
  const sessions = [
    { id: "unmarked" },
    { id: "used", started: true },
    { id: "opened", started: false },
    { id: "just-sent", started: false },
  ];
  expect(
    listedSessions(sessions, ["just-sent", null, undefined]).map((s) => s.id),
  ).toEqual(["unmarked", "used", "just-sent"]);
});
