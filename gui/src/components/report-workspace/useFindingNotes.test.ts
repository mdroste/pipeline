import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { flushDrafts } from "../../lib/flushDrafts";
import { forgetReportDraft, reportDraft } from "../../lib/reportDraftRecovery";
import { readNotes } from "./findingNotes";
import useFindingNotes from "./useFindingNotes";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const id = "draft-run";
const key = `pipeline.reportDraft.${id}`;
const baseline = JSON.stringify({ a: { status: "reject", note: "Before" } });
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  forgetReportDraft(id);
});

it("retains edits from two mounted report tabs in one revision", async () => {
  invoke.mockReset().mockResolvedValue(baseline);
  const findings = renderHook(() => useFindingNotes(id));
  const edits = renderHook(() => useFindingNotes(id));
  await act(async () => undefined);
  act(() => findings.result.current.setNote("a", "Check the date"));
  act(() => edits.result.current.setChoice("b", { status: "accept" }));
  act(flushDrafts);
  expect(JSON.parse(localStorage.getItem(key)!).value).toEqual({
    a: { status: "reject", note: "Check the date" },
    b: { status: "accept", note: "" },
  });
  await act(async () => {
    findings.unmount();
    edits.unmount();
  });
  expect(
    invoke.mock.calls.filter(([cmd]) => cmd === "save_annotations"),
  ).toHaveLength(1);
});

it("retains the newest decision during a previous save and advances its baseline", async () => {
  vi.useFakeTimers();
  let release!: () => void;
  const saving = new Promise<void>((resolve) => (release = resolve));
  invoke
    .mockReset()
    .mockResolvedValueOnce(baseline)
    .mockReturnValueOnce(saving);
  const { result } = renderHook(() => useFindingNotes(id));
  await act(async () => undefined);
  act(() => result.current.setNote("a", "New note"));
  await act(async () => vi.advanceTimersByTimeAsync(600));
  act(() => result.current.setChoice("a", { status: "accept", text: "Mine." }));
  const current = { a: { status: "accept", note: "New note", text: "Mine." } };
  expect(JSON.parse((await readNotes(id)).text)).toEqual(current);
  act(flushDrafts);
  expect(JSON.parse(localStorage.getItem(key)!)).toEqual({
    value: current,
    base: { text: baseline },
  });
  await act(async () => release());
  expect(reportDraft(id)?.value).toEqual(current);
  const firstSave = invoke.mock.calls[1][1].content;
  expect(JSON.parse(localStorage.getItem(key)!).base.text).toBe(firstSave);
  await act(async () => vi.advanceTimersByTimeAsync(600));
  expect(invoke).toHaveBeenLastCalledWith("save_annotations", {
    runId: id,
    baseline: firstSave,
    content: JSON.stringify({
      a: { status: "accept", text: "Mine.", note: "New note" },
    }),
  });
  expect(localStorage.getItem(key)).toBeNull();
});

it("recovers a failed write after navigation and retries against its original baseline", async () => {
  invoke
    .mockReset()
    .mockResolvedValueOnce(baseline)
    .mockRejectedValueOnce(new Error("Full"));
  const first = renderHook(() => useFindingNotes(id));
  await act(async () => undefined);
  act(() => first.result.current.setNote("a", "Recheck"));
  await act(async () => first.unmount());
  flushDrafts();
  const copy = localStorage.getItem(key)!;
  expect(copy).toContain("Recheck");
  // A new webview has the recovery copy but no in-memory draft.
  forgetReportDraft(id);
  localStorage.setItem(key, copy);
  const second = renderHook(() => useFindingNotes(id));
  await act(async () => undefined);
  expect(second.result.current.annotations.a.note).toBe("Recheck");
  expect(second.result.current.error?.operation).toBe("save");
  invoke.mockRejectedValueOnce(
    new Error("Another window changed this finding."),
  );
  await act(async () => second.result.current.retry());
  expect(invoke).toHaveBeenLastCalledWith(
    "save_annotations",
    expect.objectContaining({ baseline }),
  );
  expect(second.result.current.error?.message).toContain("Another window");
  expect(localStorage.getItem(key)).toContain("Recheck");
  invoke.mockResolvedValueOnce(undefined);
  await act(async () => second.result.current.retry());
  expect(localStorage.getItem(key)).toBeNull();
});

it("reports a retention failure to both close guards before the debounce", async () => {
  invoke.mockReset().mockResolvedValueOnce(baseline);
  const { result } = renderHook(() => useFindingNotes(id));
  await act(async () => undefined);
  act(() => result.current.setNote("a", "Pending"));
  vi.spyOn(localStorage, "setItem").mockImplementationOnce(() => {
    throw new Error("Storage full");
  });
  expect(flushDrafts).toThrow("Drafts could not be retained");
  expect(reportDraft(id)?.value).toMatchObject({ a: { note: "Pending" } });
});

it("opens beside a reader about to save without calling its notes recovered", async () => {
  vi.useFakeTimers();
  invoke.mockReset().mockResolvedValue(baseline);
  const first = renderHook(() => useFindingNotes(id));
  await act(async () => undefined);
  act(() => first.result.current.setNote("a", "Just typed"));
  const second = renderHook(() => useFindingNotes(id));
  await act(async () => undefined);
  expect(second.result.current.annotations.a.note).toBe("Just typed");
  expect(second.result.current.error).toBeNull();
  await act(async () => vi.advanceTimersByTimeAsync(600));
  const saves = invoke.mock.calls.filter(([cmd]) => cmd === "save_annotations");
  expect(saves).toHaveLength(1);
  expect(reportDraft(id)).toBeUndefined();
});

it("calls notes recovered while the last write of them has failed", async () => {
  invoke
    .mockReset()
    .mockResolvedValueOnce(baseline)
    .mockRejectedValueOnce(new Error("Full"));
  const first = renderHook(() => useFindingNotes(id));
  await act(async () => undefined);
  act(() => first.result.current.setNote("a", "Recheck"));
  await act(async () => first.unmount());
  // Each later reader is told, until one of them saves.
  for (let reading = 0; reading < 2; reading++) {
    const next = renderHook(() => useFindingNotes(id));
    await act(async () => undefined);
    expect(next.result.current.annotations.a.note).toBe("Recheck");
    expect(next.result.current.error?.operation).toBe("save");
    next.unmount();
  }
});

it("keeps calling notes from an earlier window recovered on each reading", async () => {
  invoke.mockReset();
  localStorage.setItem(
    key,
    JSON.stringify({ value: { a: { note: "Kept" } }, base: { text: "{}" } }),
  );
  expect((await readNotes(id)).recovered).toBe(true);
  expect((await readNotes(id)).recovered).toBe(true);
});
