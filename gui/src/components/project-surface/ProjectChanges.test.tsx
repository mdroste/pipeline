import { useState } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import ProjectChanges from "./ProjectChanges";
import type { SurfaceApi, ProjectTab } from "./shared";

vi.mock("./ProjectEdits", () => ({
  default: () => <textarea aria-label="Assistant draft" />,
}));
vi.mock("../version-control/VersionControl", () => ({
  default: ({
    view,
    onViewChange,
    active,
  }: {
    view: string;
    onViewChange: (value: string) => void;
    active: boolean;
  }) => (
    <div>
      <output aria-label="Git view">
        {view}:{String(active)}
      </output>
      <textarea aria-label="Commit message" />
      <button onClick={() => onViewChange("changes")}>Undo commit</button>
    </div>
  ),
}));

function Changes({ initial = "edits" }: { initial?: ProjectTab }) {
  const [tab, setTab] = useState(initial);
  return (
    <ProjectChanges
      api={{ workspaceId: "ws", setTab } as SurfaceApi}
      tab={tab}
      active
      onConversation={vi.fn()}
      onAttachFolder={vi.fn()}
      onFilesChanged={vi.fn()}
    />
  );
}

it("retains assistant and commit drafts across one Changes navigation", async () => {
  render(<Changes />);
  fireEvent.change(screen.getByRole("textbox", { name: "Assistant draft" }), {
    target: { value: "Fix the analysis" },
  });
  fireEvent.click(screen.getByRole("radio", { name: "Working tree" }));
  const message = await screen.findByRole("textbox", {
    name: "Commit message",
  });
  fireEvent.change(message, { target: { value: "Clarify sample" } });
  fireEvent.click(screen.getByRole("radio", { name: "History" }));
  expect(screen.getByLabelText("Git view")).toHaveTextContent("history:true");
  expect(screen.getByRole("textbox", { name: "Commit message" })).toHaveValue(
    "Clarify sample",
  );
  fireEvent.click(screen.getByRole("radio", { name: "Assistant edits" }));
  expect(screen.getByRole("textbox", { name: "Assistant draft" })).toHaveValue(
    "Fix the analysis",
  );
  expect(screen.getByLabelText("Git view")).toHaveTextContent("history:false");
  fireEvent.click(screen.getByRole("radio", { name: "History" }));
  fireEvent.click(screen.getByRole("button", { name: "Undo commit" }));
  expect(screen.getByRole("radio", { name: "Working tree" })).toHaveAttribute(
    "aria-checked",
    "true",
  );
});

it("opens existing version-control links in the working tree", async () => {
  render(<Changes initial="version-control" />);
  expect(screen.getByRole("radio", { name: "Working tree" })).toHaveAttribute(
    "aria-checked",
    "true",
  );
  expect(await screen.findByLabelText("Git view")).toHaveTextContent(
    "changes:true",
  );
  expect(
    screen.queryByRole("textbox", { name: "Assistant draft" }),
  ).not.toBeInTheDocument();
});
