import { useState } from "react";
import userEvent from "@testing-library/user-event";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import WorkspaceProjectDialog from "./WorkspaceProjectDialog";
import { documentTypes } from "../lib/documentTypes";
const mocks = vi.hoisted(() => ({
  discoverOutputs: vi.fn(),
  addDiscoveredOutput: vi.fn(),
  createWorkspace: vi.fn(),
  registerWorkspaceRoot: vi.fn(),
  importPaper: vi.fn(),
  open: vi.fn(),
  getWorkspaceConfig: vi.fn(),
  saveWorkspaceConfig: vi.fn(),
}));
vi.mock("../lib/projectRoots", () => ({
  discoverOutputs: mocks.discoverOutputs,
  addDiscoveredOutput: mocks.addDiscoveredOutput,
}));
vi.mock("../lib/workbench/workspaceClient", () => ({ workspaceClient: mocks }));
vi.mock("../lib/workbench/harnessClient", () => ({ harnessClient: mocks }));
vi.mock("../lib/workbench/researchClient", () => ({ researchClient: mocks }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: mocks.open }));
const record = {
  id: "ws",
  name: "Trade",
  root: "/papers/trade",
  rootIdentity: null,
  settingsRevision: 1,
  revision: 1,
  archivedAt: null,
  missingRootAt: null,
  createdAt: "now",
  updatedAt: "now",
};
function mockDiscovery(paths: string[]) {
  mocks.discoverOutputs.mockResolvedValue({
    root: "/papers/trade",
    partial: false,
    rows: paths.map((path) => ({
      path,
      type: "paper",
      title: path,
      suggested: true,
      known: false,
    })),
  });
}
beforeEach(() => {
  vi.clearAllMocks();
  sessionStorage.clear();
  mockDiscovery([]);
  mocks.createWorkspace.mockResolvedValue({ record });
  mocks.registerWorkspaceRoot.mockResolvedValue({
    record: { ...record, root: "/papers/trade", revision: 2 },
  });
  mocks.importPaper.mockResolvedValue({ paper: { id: "p" }, revision: null });
  mocks.getWorkspaceConfig.mockImplementation(async (workspaceId) => ({
    scopeKey: workspaceId ?? "global",
    workspaceId,
    schemaVersion: 1,
    body: workspaceId ? { webSearch: true } : {},
    revision: workspaceId ? 3 : 0,
    updatedAt: "now",
  }));
  mocks.saveWorkspaceConfig.mockImplementation(async (request) => request);
});
afterEach(cleanup);

it("saves the chosen assistant access to the new project and warns about backups before edits", async () => {
  const onCreated = vi.fn().mockResolvedValue(undefined);
  render(
    <WorkspaceProjectDialog
      initialFolder="/papers/trade"
      onClose={vi.fn()}
      onCreated={onCreated}
    />,
  );
  expect(screen.getByRole("radio", { name: /Read only/ })).toBeChecked();
  expect(screen.queryByRole("note")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("radio", { name: /Allow edits/ }));
  expect(screen.getByRole("note")).toHaveTextContent(
    "Back up this folder before allowing edits",
  );
  fireEvent.click(screen.getByRole("button", { name: "Create project" }));
  await waitFor(() => expect(onCreated).toHaveBeenCalledTimes(1));
  expect(mocks.saveWorkspaceConfig).toHaveBeenCalledWith(
    expect.objectContaining({
      workspaceId: "ws",
      expectedRevision: 3,
      body: { webSearch: true, mode: "edit" },
    }),
  );
});

it("starts from the global default access and saves it to the project", async () => {
  mocks.getWorkspaceConfig.mockImplementation(async (workspaceId) => ({
    scopeKey: workspaceId ?? "global",
    workspaceId,
    schemaVersion: 1,
    body: workspaceId ? {} : { mode: "edit" },
    revision: 0,
    updatedAt: "now",
  }));
  const onCreated = vi.fn().mockResolvedValue(undefined);
  render(
    <WorkspaceProjectDialog
      initialFolder="/papers/trade"
      onClose={vi.fn()}
      onCreated={onCreated}
    />,
  );
  await waitFor(() =>
    expect(screen.getByRole("radio", { name: /Allow edits/ })).toBeChecked(),
  );
  fireEvent.click(screen.getByRole("radio", { name: /Read only/ }));
  fireEvent.click(screen.getByRole("button", { name: "Create project" }));
  await waitFor(() => expect(onCreated).toHaveBeenCalledTimes(1));
  expect(mocks.saveWorkspaceConfig).toHaveBeenCalledWith(
    expect.objectContaining({ workspaceId: "ws", body: { mode: "inspect" } }),
  );
});

it("reviews a single detected source and opens it after adding it", async () => {
  const onCreated = vi.fn().mockResolvedValue(undefined);
  mockDiscovery(["paper/main.tex"]);
  render(
    <WorkspaceProjectDialog
      initialFolder="/papers/trade"
      onClose={vi.fn()}
      onCreated={onCreated}
    />,
  );
  expect(screen.getByLabelText("Project name")).toHaveValue("trade");
  fireEvent.click(screen.getByRole("button", { name: "Create project" }));
  fireEvent.click(await screen.findByRole("button", { name: "Add 1 output" }));
  await waitFor(() => expect(onCreated).toHaveBeenCalledTimes(1));
  expect(JSON.parse(sessionStorage.getItem("pipeline.openFile.ws")!)).toEqual({
    path: "paper/main.tex",
  });
  expect(mocks.importPaper).not.toHaveBeenCalled();
});
it("asks which of multiple roots to open and keeps the same created project", async () => {
  mockDiscovery(["paper.tex", "slides.tex"]);
  const onCreated = vi.fn().mockResolvedValue(undefined);
  render(
    <WorkspaceProjectDialog
      initialFolder="/papers/trade"
      onClose={vi.fn()}
      onCreated={onCreated}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Create project" }));
  const choice = await screen.findByLabelText("Include paper.tex");
  expect(onCreated).not.toHaveBeenCalled();
  fireEvent.click(choice);
  fireEvent.click(screen.getByRole("button", { name: "Add 1 output" }));
  await waitFor(() => expect(onCreated).toHaveBeenCalledTimes(1));
  expect(mocks.createWorkspace).toHaveBeenCalledTimes(1);
  expect(JSON.parse(sessionStorage.getItem("pipeline.openFile.ws")!)).toEqual({
    path: "slides.tex",
  });
});

it("creates a project and its required folder atomically, with an optional paper", async () => {
  const onCreated = vi.fn().mockResolvedValue(undefined);
  render(<WorkspaceProjectDialog onClose={vi.fn()} onCreated={onCreated} />);
  mocks.open
    .mockResolvedValueOnce("/papers/trade")
    .mockResolvedValueOnce("/papers/trade/draft.pdf");
  fireEvent.click(screen.getByRole("button", { name: "Choose folder…" }));
  await waitFor(() =>
    expect(screen.getByLabelText("Project name")).toHaveValue("trade"),
  );
  fireEvent.click(screen.getByText("Add a document (optional)"));
  fireEvent.click(screen.getByRole("button", { name: "Choose file…" }));
  await screen.findByText("draft.pdf");
  fireEvent.change(screen.getByLabelText("Project name"), {
    target: { value: "Trade" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create project" }));
  await waitFor(() =>
    expect(onCreated).toHaveBeenCalledWith(
      expect.objectContaining({ id: "ws", root: "/papers/trade" }),
    ),
  );
  expect(mocks.createWorkspace).toHaveBeenCalledWith(
    expect.objectContaining({ name: "Trade", root: "/papers/trade" }),
  );
  expect(mocks.registerWorkspaceRoot).not.toHaveBeenCalled();
  expect(mocks.importPaper).toHaveBeenCalledWith(
    expect.objectContaining({
      workspaceId: "ws",
      title: "draft",
      role: "manuscript",
      path: "/papers/trade/draft.pdf",
    }),
  );
});
it("does not create a second project when a later step fails and is retried", async () => {
  const onCreated = vi.fn().mockResolvedValue(undefined);
  mocks.importPaper.mockRejectedValueOnce(new Error("No readable text"));
  render(
    <WorkspaceProjectDialog
      initialFolder="/papers/trade"
      onClose={vi.fn()}
      onCreated={onCreated}
    />,
  );
  mocks.open.mockResolvedValueOnce("/papers/scan.pdf");
  fireEvent.click(screen.getByText("Add a document (optional)"));
  fireEvent.click(screen.getByRole("button", { name: "Choose file…" }));
  await screen.findByText("scan.pdf");
  fireEvent.click(screen.getByRole("button", { name: "Create project" }));
  await screen.findByRole("alert");
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Couldn't finish setting up “Trade”.",
  );
  expect(screen.getByRole("alert")).toHaveTextContent(
    "The project was created and saved. No readable text",
  );
  expect(onCreated).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await waitFor(() => expect(onCreated).toHaveBeenCalledTimes(1));
  expect(mocks.createWorkspace).toHaveBeenCalledTimes(1);
  expect(mocks.saveWorkspaceConfig).toHaveBeenCalledTimes(1);
  expect(mocks.importPaper).toHaveBeenCalledTimes(2);
});
it("reports a failure to open a partly set-up project and allows another try", async () => {
  const onCreated = vi
    .fn()
    .mockRejectedValueOnce(new Error("Draft could not be saved"))
    .mockResolvedValue(undefined);
  mocks.importPaper.mockRejectedValueOnce(new Error("No readable text"));
  render(
    <WorkspaceProjectDialog
      initialFolder="/papers/trade"
      onClose={vi.fn()}
      onCreated={onCreated}
    />,
  );
  mocks.open.mockResolvedValueOnce("/papers/scan.pdf");
  fireEvent.click(screen.getByText("Add a document (optional)"));
  fireEvent.click(screen.getByRole("button", { name: "Choose file…" }));
  await screen.findByText("scan.pdf");
  fireEvent.click(screen.getByRole("button", { name: "Create project" }));
  const anyway = await screen.findByRole("button", {
    name: "Open project anyway",
  });
  fireEvent.click(anyway);
  expect(anyway).toBeDisabled();
  await waitFor(() =>
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Couldn't open “Trade”.",
    ),
  );
  expect(screen.getByRole("alert")).toHaveTextContent(
    "The project was created. Draft could not be saved",
  );
  expect(anyway).toBeEnabled();
  fireEvent.click(anyway);
  await waitFor(() => expect(onCreated).toHaveBeenCalledTimes(2));
  expect(onCreated).toHaveBeenLastCalledWith(record);
  expect(mocks.createWorkspace).toHaveBeenCalledTimes(1);
});
it("requires a name and closes on Escape", () => {
  const onClose = vi.fn();
  render(<WorkspaceProjectDialog onClose={onClose} onCreated={vi.fn()} />);
  expect(screen.getByRole("button", { name: "Create project" })).toBeDisabled();
  fireEvent.keyDown(document, { key: "Escape" });
  expect(onClose).toHaveBeenCalled();
  expect(mocks.createWorkspace).not.toHaveBeenCalled();
});

it("contains keyboard focus, inerts background content and restores the opener", async () => {
  const user = userEvent.setup();
  function Example() {
    const [open, setOpen] = useState(false);
    return (
      <>
        <button onClick={() => setOpen(true)}>New project opener</button>
        <button>Background action</button>
        {open && (
          <WorkspaceProjectDialog
            onClose={() => setOpen(false)}
            onCreated={vi.fn()}
          />
        )}
      </>
    );
  }
  render(<Example />);
  const opener = screen.getByRole("button", { name: "New project opener" });
  await user.click(opener);
  const name = screen.getByLabelText("Project name");
  await waitFor(() => expect(name).toHaveFocus());
  // The dialog sits on the body, so the opener's branch is the inert part.
  expect(opener.closest("[inert]")).not.toBeNull();
  await user.tab({ shift: true });
  expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
  await user.tab();
  expect(name).toHaveFocus();
  await user.type(name, "Trade");
  mocks.open.mockResolvedValueOnce("/papers/trade");
  await user.click(screen.getByRole("button", { name: "Choose folder…" }));
  await user.click(name);
  await user.tab({ shift: true });
  expect(screen.getByRole("button", { name: "Create project" })).toHaveFocus();
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(opener).toHaveFocus();
  expect(opener.closest("[inert]")).toBeNull();
});

it("keeps the busy dialog open and focusable when all controls are disabled", async () => {
  let finish!: (value: unknown) => void;
  mocks.createWorkspace.mockImplementation(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const onClose = vi.fn();
  render(
    <WorkspaceProjectDialog
      initialFolder="/papers/trade"
      onClose={onClose}
      onCreated={vi.fn()}
    />,
  );
  fireEvent.change(screen.getByLabelText("Project name"), {
    target: { value: "Trade" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create project" }));
  fireEvent.keyDown(document, { key: "Tab" });
  expect(screen.getByRole("dialog")).toHaveFocus();
  fireEvent.keyDown(document, { key: "Escape" });
  fireEvent.pointerDown(screen.getByRole("dialog"));
  expect(onClose).not.toHaveBeenCalled();
  finish({ record });
  await waitFor(() =>
    expect(
      screen.queryByRole("button", { name: "Creating…" }),
    ).not.toBeInTheDocument(),
  );
  expect(onClose).not.toHaveBeenCalled();
});
it("shows the folder and supported document hints without truncation", () => {
  render(<WorkspaceProjectDialog onClose={vi.fn()} onCreated={vi.fn()} />);
  fireEvent.click(screen.getByText("Add a document (optional)"));
  for (const hint of [
    screen.getByText(/Research folder or an existing local Git repository/),
    screen.getByText(/LaTeX or Typst source, or text file/),
  ]) {
    expect(hint).toBeVisible();
    expect(hint).not.toHaveClass("truncate");
  }
});
it.each(["pdf", "pptx"])(
  "imports a %s slide deck with its document type",
  async (extension) => {
    const onCreated = vi.fn().mockResolvedValue(undefined);
    mocks.open.mockResolvedValue(`/research/seminar.${extension}`);
    render(
      <WorkspaceProjectDialog
        initialFolder="/papers/trade"
        onClose={vi.fn()}
        onCreated={onCreated}
      />,
    );
    fireEvent.click(screen.getByText("Add a document (optional)"));
    expect(
      screen.getByText(/Choose a PDF, Word document, PowerPoint deck/),
    ).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Choose file…" }));
    await screen.findByText(`seminar.${extension}`);
    const type = screen.getByRole("combobox", { name: "Document type" });
    if (extension === "pptx")
      expect(type).toHaveAttribute("data-value", "slides");
    else {
      fireEvent.click(type);
      fireEvent.click(
        within(screen.getByRole("listbox")).getByRole("option", {
          name: documentTypes.find((item) => item.id === "slides")!.label,
        }),
      );
    }
    fireEvent.click(screen.getByRole("button", { name: "Create project" }));
    await waitFor(() => expect(onCreated).toHaveBeenCalled());
    expect(mocks.importPaper).toHaveBeenCalledWith(
      expect.objectContaining({ documentType: "slides", role: "other" }),
    );
  },
);

it("requires a folder even with a name and document, including direct form submission", async () => {
  const onCreated = vi.fn();
  render(<WorkspaceProjectDialog onClose={vi.fn()} onCreated={onCreated} />);
  mocks.open.mockResolvedValueOnce("/papers/scan.pdf");
  fireEvent.click(screen.getByText("Add a document (optional)"));
  fireEvent.click(screen.getByRole("button", { name: "Choose file…" }));
  await screen.findByText("scan.pdf");
  const submit = screen.getByRole("button", { name: "Create project" });
  expect(submit).toBeDisabled();
  fireEvent.submit(submit.closest("form")!);
  expect(mocks.createWorkspace).not.toHaveBeenCalled();
  expect(onCreated).not.toHaveBeenCalled();
});

it("leaves creation available after the native service rejects a folder", async () => {
  mocks.createWorkspace.mockRejectedValueOnce(
    new Error("Folder is unavailable"),
  );
  render(
    <WorkspaceProjectDialog
      initialFolder="/papers/trade"
      onClose={vi.fn()}
      onCreated={vi.fn()}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Create project" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Folder is unavailable",
  );
  expect(screen.queryByText("Open project anyway")).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Choose folder…" })).toBeEnabled();
  expect(screen.getByRole("button", { name: "Create project" })).toBeEnabled();
});

it("retries only failed rows and preserves the other documents added in this review", async () => {
  mockDiscovery(["a.tex", "b.tex"]);
  const onCreated = vi.fn();
  mocks.addDiscoveredOutput
    .mockResolvedValueOnce(undefined)
    .mockRejectedValueOnce(new Error("File unavailable"))
    .mockResolvedValueOnce(undefined);
  render(
    <WorkspaceProjectDialog
      initialFolder="/papers/trade"
      onClose={vi.fn()}
      onCreated={onCreated}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Create project" }));
  fireEvent.click(await screen.findByRole("button", { name: "Add 2 outputs" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn't add some outputs",
  );
  expect(onCreated).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Add 1 output" }));
  await waitFor(() => expect(onCreated).toHaveBeenCalledOnce());
  expect(
    mocks.addDiscoveredOutput.mock.calls.map((call) => call[2].path),
  ).toEqual(["a.tex", "b.tex", "b.tex"]);
});
it("continues to the created project without registering any suggested outputs", async () => {
  mockDiscovery(["main.tex", "slides.tex"]);
  const onCreated = vi.fn();
  render(
    <WorkspaceProjectDialog
      initialFolder="/papers/trade"
      onClose={vi.fn()}
      onCreated={onCreated}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Create project" }));
  fireEvent.click(
    await screen.findByRole("button", { name: "Continue to project" }),
  );
  expect(onCreated).toHaveBeenCalledOnce();
  expect(mocks.addDiscoveredOutput).not.toHaveBeenCalled();
});
