import { act, renderHook } from "@testing-library/react";
import { expect, it } from "vitest";
import { useWorkspaceChrome } from "./useWorkspaceChrome";
import { DRAFT_FLUSH_EVENT } from "../../lib/flushDrafts";
it("keeps draft retention failure inline and retries navigation only after a successful flush", () => {
  const { result } = renderHook(() =>
    useWorkspaceChrome("project", "project", { current: false }),
  );
  const initial = result.current.destination;
  const block = (event: Event) => event.preventDefault();
  window.addEventListener(DRAFT_FLUSH_EVENT, block);
  try {
    act(() => result.current.navigateProject("files"));
    expect(result.current.destination).toBe(initial);
    expect(result.current.navigationError).toContain(
      "Drafts could not be retained",
    );
  } finally {
    window.removeEventListener(DRAFT_FLUSH_EVENT, block);
  }
  act(() => result.current.navigateProject("files"));
  expect(result.current.destination).toBe("files");
  expect(result.current.navigationError).toBeNull();
});
