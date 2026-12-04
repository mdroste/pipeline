import { act, render, screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import { EditorView } from "@codemirror/view";
import { currentCompletions, startCompletion } from "@codemirror/autocomplete";
import SourceEditor from "./SourceEditor";

beforeAll(() => {
  Range.prototype.getClientRects = () => [] as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = () => new DOMRect(0, 0, 10, 10);
});

it("keeps one citation source while other drafts change, and reads their latest keys", async () => {
  const value = "See \\cite{";
  const { rerender } = render(
    <SourceEditor
      path="main.tex"
      value={value}
      completionTexts={["@article{old2019, title={Old}}"]}
    />,
  );
  const view = EditorView.findFromDOM(
    screen.getByRole("textbox", { name: "Source editor" }),
  )!;
  const dispatch = vi.spyOn(view, "dispatch");
  for (const key of ["new2024", "newer2025"])
    rerender(
      <SourceEditor
        path="main.tex"
        value={value}
        completionTexts={[`@article{${key}, title={New}}`]}
      />,
    );
  expect(dispatch).not.toHaveBeenCalled();
  dispatch.mockRestore();

  act(() => {
    view.dispatch({ selection: { anchor: value.length } });
    startCompletion(view);
  });
  await waitFor(() =>
    expect(currentCompletions(view.state).map((c) => c.label)).toContain(
      "newer2025",
    ),
  );
  expect(currentCompletions(view.state).map((c) => c.label)).not.toContain(
    "old2019",
  );
});
