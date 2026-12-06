import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import ProjectSettings from "./ProjectSettings";
import { makeProjectHome } from "../../test/projectSurfaceFixtures";

it("refreshes saved exclusions across retained settings views without replacing a local draft", () => {
  const data = makeProjectHome();
  const props = {
    workspaceId: "workspace",
    data,
    workspace: { root: "/research" },
    act: vi.fn(),
    saveSettings: vi.fn(),
    reportError: vi.fn(),
    watch: false,
    setWatch: vi.fn(),
    onImportPaper: vi.fn(),
    onAttachFolder: vi.fn(),
  } as unknown as Parameters<typeof ProjectSettings>[0];
  const savedElsewhere = (ignoredPaths: string[]) => ({
    ...data,
    settings: {
      ...data.settings,
      body: { ...data.settings.body, ignoredPaths },
    },
  });
  const view = render(<ProjectSettings {...props} />);
  view.rerender(
    <ProjectSettings {...props} data={savedElsewhere(["saved-elsewhere"])} />,
  );
  expect(screen.getByLabelText("Paths to leave out")).toHaveValue(
    "saved-elsewhere",
  );
  fireEvent.change(screen.getByLabelText("Paths to leave out"), {
    target: { value: "unsaved-folder" },
  });
  view.rerender(
    <ProjectSettings {...props} data={savedElsewhere(["saved-again"])} />,
  );
  expect(screen.getByLabelText("Paths to leave out")).toHaveValue(
    "unsaved-folder",
  );
});
