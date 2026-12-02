import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import type { ComponentProps } from "react";
import ProjectFileWorkspace from "./ProjectFileWorkspace";
import type WorkspaceResearchPanel from "../WorkspaceResearchPanel";
import type ProjectFiles from "../file-workspace/ProjectFiles";
import type { ResearchExecution } from "../../lib/workbench/executionTypes";

vi.mock("../file-workspace/ProjectFiles", () => ({
  default: ({ onRunFile, onShowRun }: ComponentProps<typeof ProjectFiles>) => (
    <>
      <textarea aria-label="Script editor" />
      <button onClick={() => onRunFile?.("analysis.py")}>Configure</button>
      <button onClick={() => onShowRun?.("analysis.py", "run")}>
        Inspect run
      </button>
    </>
  ),
}));
vi.mock("../WorkspaceResearchPanel", () => ({
  default: ({
    onExecutionStarted,
  }: ComponentProps<typeof WorkspaceResearchPanel>) => (
    <button
      onClick={() => onExecutionStarted?.({ id: "run" } as ResearchExecution)}
    >
      Start configured run
    </button>
  ),
}));
vi.mock("./ProjectRunDock", () => ({
  default: ({ onClose, runId }: { onClose: () => void; runId: string }) => (
    <section aria-label="Run output">
      {runId}
      <button onClick={onClose}>Close output</button>
    </section>
  ),
}));

it("keeps the editor mounted through configuration, execution, and closing output", async () => {
  render(
    <ProjectFileWorkspace
      workspaceId="ws"
      workspace={null}
      snapshot={null}
      paths={[]}
      active
      onError={vi.fn()}
      onChanged={vi.fn()}
    />,
  );
  const editor = await screen.findByRole("textbox", { name: "Script editor" });
  fireEvent.change(editor, { target: { value: "unsaved draft" } });
  fireEvent.click(screen.getByRole("button", { name: "Configure" }));
  expect(
    screen.getByRole("dialog", { name: "Run configuration · analysis.py" }),
  ).toBeVisible();
  fireEvent.click(
    await screen.findByRole("button", { name: "Start configured run" }),
  );
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(screen.getByRole("region", { name: "Run output" })).toHaveTextContent(
    "run",
  );
  expect(screen.getByRole("textbox", { name: "Script editor" })).toBe(editor);
  fireEvent.click(screen.getByRole("button", { name: "Close output" }));
  expect(editor).toHaveValue("unsaved draft");
  fireEvent.click(screen.getByRole("button", { name: "Inspect run" }));
  expect(screen.getByRole("region", { name: "Run output" })).toBeVisible();
});
