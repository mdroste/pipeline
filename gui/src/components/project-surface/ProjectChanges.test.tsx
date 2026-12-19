import { useEffect, useState } from "react";
import { fireEvent, render, screen, within } from "@testing-library/react";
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

const tab = (name: string | RegExp) => screen.getByRole("button", { name });

it("retains assistant and commit drafts across one Changes navigation", async () => {
  render(<Changes />);
  // Changes draws the same tabs as every section, in plain words.
  expect(
    within(screen.getByRole("navigation", { name: "Changes views" }))
      .getAllByRole("button")
      .map((button) => button.textContent),
  ).toEqual(["Assistant edits", "Your changes", "History"]);
  fireEvent.change(screen.getByRole("textbox", { name: "Assistant draft" }), {
    target: { value: "Fix the analysis" },
  });
  fireEvent.click(tab("Your changes"));
  const message = await screen.findByRole("textbox", {
    name: "Commit message",
  });
  fireEvent.change(message, { target: { value: "Clarify sample" } });
  fireEvent.click(tab("History"));
  expect(screen.getByLabelText("Git view")).toHaveTextContent("history:true");
  expect(screen.getByRole("textbox", { name: "Commit message" })).toHaveValue(
    "Clarify sample",
  );
  fireEvent.click(tab("Assistant edits"));
  expect(screen.getByRole("textbox", { name: "Assistant draft" })).toHaveValue(
    "Fix the analysis",
  );
  expect(screen.getByLabelText("Git view")).toHaveTextContent("history:false");
  fireEvent.click(tab("History"));
  fireEvent.click(screen.getByRole("button", { name: "Undo commit" }));
  expect(tab("Your changes")).toHaveAttribute("aria-current", "page");
});

it("opens existing version-control links on Your changes", async () => {
  render(<Changes initial="version-control" />);
  expect(tab("Your changes")).toHaveAttribute("aria-current", "page");
  expect(await screen.findByLabelText("Git view")).toHaveTextContent(
    "changes:true",
  );
  expect(
    screen.queryByRole("textbox", { name: "Assistant draft" }),
  ).not.toBeInTheDocument();
});

it("counts the folder's changes on the tab once they are known", async () => {
  const { usePageSession } = await import("../version-control/pageSession");
  function Seed() {
    const [, update] = usePageSession("ws");
    useEffect(() => {
      update({
        state: { state: "ready", files: [{}, {}, {}] } as never,
      });
    }, [update]);
    return null;
  }
  render(
    <>
      <Seed />
      <Changes />
    </>,
  );
  expect(
    await screen.findByRole("button", { name: "Your changes (3)" }),
  ).toBeVisible();
});
