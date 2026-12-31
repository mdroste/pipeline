import { renderHook } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import {
  closesProjectViews,
  confirmDiscardUnsavedText,
  hasUnsavedText,
  unsavedText,
  useUnsavedText,
} from "./unsavedText";

const confirmDialog = vi.hoisted(() => vi.fn());
vi.mock("../components/DialogService", () => ({ confirmDialog }));

beforeEach(() => confirmDialog.mockReset());

it("holds a text only while it is unsaved and its view is mounted", () => {
  const note = renderHook(
    ({ dirty }: { dirty: boolean }) => useUnsavedText("note", dirty),
    { initialProps: { dirty: false } },
  );
  expect(hasUnsavedText()).toBe(false);

  note.rerender({ dirty: true });
  expect(unsavedText()).toEqual(["note"]);

  // Saved, or typed back to what was saved.
  note.rerender({ dirty: false });
  expect(hasUnsavedText()).toBe(false);

  note.rerender({ dirty: true });
  note.unmount();
  expect(hasUnsavedText()).toBe(false);
});

it("names each kind of unsaved text once", () => {
  const views = [
    renderHook(() => useUnsavedText("note", true)),
    renderHook(() => useUnsavedText("referee response", true)),
    renderHook(() => useUnsavedText("note", true)),
  ];
  expect(unsavedText()).toEqual(["note", "referee response"]);
  // One of two notes saved: the other is still unsaved.
  views[0].unmount();
  expect(unsavedText()).toEqual(["referee response", "note"]);
  views.forEach((view) => view.unmount());
});

it("asks nothing when no text is unsaved", async () => {
  expect(await confirmDiscardUnsavedText()).toBe(true);
  expect(confirmDialog).not.toHaveBeenCalled();
});

it("names what would be lost and passes the answer on", async () => {
  const response = renderHook(() => useUnsavedText("referee response", true));
  confirmDialog.mockResolvedValueOnce(false);
  expect(await confirmDiscardUnsavedText()).toBe(false);
  expect(confirmDialog).toHaveBeenCalledExactlyOnceWith(
    "Your changes to this referee response haven't been saved and will be lost.",
    {
      title: "Discard unsaved changes?",
      confirmLabel: "Discard changes",
      cancelLabel: "Keep editing",
      destructive: true,
    },
  );

  const note = renderHook(() => useUnsavedText("new note", true));
  const item = renderHook(() => useUnsavedText("new action item", true));
  confirmDialog.mockResolvedValueOnce(true);
  expect(await confirmDiscardUnsavedText()).toBe(true);
  expect(confirmDialog).toHaveBeenLastCalledWith(
    "Your changes to this referee response, this new note and this new action item haven't been saved and will be lost.",
    expect.objectContaining({ confirmLabel: "Discard changes" }),
  );
  [response, note, item].forEach((view) => view.unmount());
});

it("closes the project's views for another page, another project, or a conversation outside the project", () => {
  expect(closesProjectViews({ page: "home" }, "trade")).toBe(true);
  expect(closesProjectViews({ page: "history", runId: "run" }, "trade")).toBe(
    true,
  );
  expect(
    closesProjectViews(
      { page: "workspace", projectId: "wages", surface: "project" },
      "trade",
    ),
  ).toBe(true);
  // The conversation's own project decides, whatever the route names.
  expect(
    closesProjectViews(
      { page: "workspace", projectId: "trade", sessionId: "c" },
      "trade",
      "wages",
    ),
  ).toBe(true);
  expect(
    closesProjectViews({ page: "workspace", sessionId: "c" }, "trade", null),
  ).toBe(true);
  // A conversation that could not be found, and a place with no route yet.
  expect(
    closesProjectViews({ page: "workspace", sessionId: "c" }, "trade"),
  ).toBe(true);
  expect(closesProjectViews(undefined, "trade")).toBe(true);
});

it("keeps the project's views for another section or conversation of the same project", () => {
  expect(
    closesProjectViews(
      { page: "workspace", projectId: "trade", destination: "reviews" },
      "trade",
    ),
  ).toBe(false);
  expect(
    closesProjectViews(
      { page: "workspace", projectId: "trade", sessionId: "c" },
      "trade",
      "trade",
    ),
  ).toBe(false);
  expect(
    closesProjectViews({ page: "workspace", sessionId: "c" }, "trade", "trade"),
  ).toBe(false);
  // A route that names no project stays in the one that is open.
  expect(
    closesProjectViews({ page: "workspace", surface: "project" }, "trade"),
  ).toBe(false);
});
