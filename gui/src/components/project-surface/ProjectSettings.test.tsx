import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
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

it("saves exclusions once they change, and shows a failure beside them", async () => {
  const saveSettings = vi
    .fn()
    .mockImplementationOnce(
      async (_patch: unknown, failed: (cause: unknown) => void) =>
        failed(new Error("The project changed.")),
    )
    .mockResolvedValue(undefined);
  render(
    <ProjectSettings
      {...({
        workspaceId: "workspace",
        data: makeProjectHome(),
        workspace: { root: "/research" },
        act: vi.fn(),
        saveSettings,
        reportError: vi.fn(),
        watch: false,
        setWatch: vi.fn(),
        onImportPaper: vi.fn(),
        onAttachFolder: vi.fn(),
      } as unknown as Parameters<typeof ProjectSettings>[0])}
    />,
  );
  const exclusions = within(
    screen.getByText("Folders and files to leave out").closest("details")!,
  );
  const save = exclusions.getByText("Save");
  expect(save).toBeDisabled();
  fireEvent.change(exclusions.getByLabelText("Paths to leave out"), {
    target: { value: " data/raw \n\n" },
  });
  expect(exclusions.getByText("Unsaved changes")).toBeInTheDocument();
  fireEvent.click(save);
  expect(
    await exclusions.findByText(/The project changed/),
  ).toBeInTheDocument();
  fireEvent.click(exclusions.getByText("Retry"));
  await waitFor(() => expect(saveSettings).toHaveBeenCalledTimes(2));
  expect(saveSettings).toHaveBeenLastCalledWith(
    { ignoredPaths: ["data/raw"] },
    expect.any(Function),
  );
});
