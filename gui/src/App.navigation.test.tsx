import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import App from "./App";
import { router } from "./lib/router";
import { useUnsavedText } from "./lib/unsavedText";
import { queuedRun } from "./test/queuedRunFixture";
import {
  createAppTestFixture,
  type AppTestAppearance,
} from "./test/appShellFixtures";
const mocks = vi.hoisted(() => ({
  saveCollection: vi.fn(),
  invoke: vi.fn(),
  runQueue: { limit: 2, runs: [] as ReturnType<typeof queuedRun>[] },
  enqueue: vi.fn(),
  enqueueBatch: vi.fn(),
  onCloseRequested: vi.fn(),
  setWindowTheme: vi.fn(),
  listen: vi.fn(),
  confirmDialog: vi.fn(),
  notify: vi.fn(),
  workflowInputMode: { value: "document" },
}));
const { saveCollection, invoke, onCloseRequested, confirmDialog, runQueue } =
  mocks;
const dashboard = vi.hoisted(() => ({ fail: false }));
vi.mock("./components/dashboard/DashboardPage", () => ({
  default: () => {
    if (dashboard.fail) throw new Error("The dashboard could not be drawn");
    return <div>Dashboard workspace</div>;
  },
}));
const appearance: AppTestAppearance = {
  systemIsDark: false,
  systemThemeListener: undefined,
};
const { reset } = createAppTestFixture(mocks, appearance);
// History and Designer sit inside Reviews, which stays closed until it is
// needed or the current page belongs to it.
async function openTools(user: {
  click: (element: Element) => Promise<unknown>;
}) {
  const expand = screen.queryByRole("button", {
    name: "Reviews",
    expanded: false,
  });
  if (expand) await user.click(expand);
}

vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: mocks.listen }));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    onCloseRequested: mocks.onCloseRequested,
    setTheme: mocks.setWindowTheme,
  }),
}));
vi.mock("@tauri-apps/api/app", () => ({
  getVersion: () => Promise.resolve("test"),
}));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: vi.fn() }));
vi.mock("./components/DialogService", () => ({
  confirmDialog: mocks.confirmDialog,
  notify: mocks.notify,
}));
vi.mock("./hooks/usePipeline", () => ({
  usePipeline: () => ({
    queue: { limit: mocks.runQueue.limit, runs: [...mocks.runQueue.runs] },
    views: {},
    listenersReady: true,
    setupError: null,
    enqueue: mocks.enqueue,
    enqueueBatch: mocks.enqueueBatch,
    enqueueRerun: vi.fn(),
    cancel: vi.fn(),
    dismiss: vi.fn(),
  }),
}));
vi.mock("./lib/platform", () => ({ isMac: false, isWindows: false }));
vi.mock(
  "./components/PaperSelector",
  async () =>
    (await import("./test/appShellFixtures")).createAppComponentMocks(mocks)
      .PaperSelector,
);
vi.mock(
  "./components/WorkflowPanel",
  async () =>
    (await import("./test/appShellFixtures")).createAppComponentMocks(mocks)
      .WorkflowPanel,
);
vi.mock(
  "./components/RunModelChoice",
  async () =>
    (await import("./test/appShellFixtures")).createAppComponentMocks(mocks)
      .RunModelChoice,
);
vi.mock(
  "./components/ProjectsPage",
  async () =>
    (await import("./test/appShellFixtures")).createAppComponentMocks(mocks)
      .ProjectsPage,
);
vi.mock(
  "./components/HistoryPage",
  async () =>
    (await import("./test/appShellFixtures")).createAppComponentMocks(mocks)
      .HistoryPage,
);
vi.mock(
  "./components/BatchPanel",
  async () =>
    (await import("./test/appShellFixtures")).createAppComponentMocks(mocks)
      .BatchPanel,
);
vi.mock(
  "./components/PipelinePage",
  async () =>
    (await import("./test/appShellFixtures")).createAppComponentMocks(mocks)
      .PipelinePage,
);
vi.mock(
  "./components/WorkflowGalleryPage",
  async () =>
    (await import("./test/appShellFixtures")).createAppComponentMocks(mocks)
      .WorkflowGalleryPage,
);
vi.mock(
  "./components/SettingsPage",
  async () =>
    (await import("./test/appShellFixtures")).createAppComponentMocks(mocks)
      .SettingsPage,
);
vi.mock(
  "./components/ResearchActivity",
  async () =>
    (await import("./test/appShellFixtures")).createAppComponentMocks(mocks)
      .ResearchActivity,
);
vi.mock(
  "./components/UpdateBanner",
  async () =>
    (await import("./test/appShellFixtures")).createAppComponentMocks(mocks)
      .UpdateBanner,
);

describe("App navigation", () => {
  beforeEach(reset);

  it("opens on Home and starts a review from its Review button", async () => {
    const user = userEvent.setup();
    localStorage.removeItem("pipeline.ui.page");
    localStorage.removeItem("pipeline.ui.preferences");
    render(<App />);

    expect(
      await screen.findByRole("heading", {
        name: "What would you like to do?",
      }),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "Home" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(screen.getByRole("button", { name: "Reviews" })).toBeVisible();
    // A first launch (no earlier interface state) also opens the Welcome
    // card, and then guided setup.
    await user.click(
      within(
        await screen.findByRole("dialog", { name: "Welcome to Pipeline" }),
      ).getByRole("button", { name: "Get started" }),
    );
    await screen.findByRole("dialog", { name: "Get started with Pipeline" });
    await user.click(screen.getByRole("button", { name: "Skip for now" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    await user.click(
      screen.getByRole("button", {
        name: /^Review a document Structured feedback on a draft$/,
      }),
    );
    expect(await screen.findByTestId("run-setup-panel")).toBeVisible();
  });

  it("keeps the sidebar when a page fails to render and offers Home", async () => {
    const user = userEvent.setup();
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    dashboard.fail = true;
    try {
      localStorage.setItem("pipeline.ui.route", "#/dashboard");
      render(<App />);

      expect(
        await screen.findByText("This view stopped working"),
      ).toBeVisible();
      // The error's own text waits behind Details.
      expect(
        screen.getByText("The dashboard could not be drawn"),
      ).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Home" })).toBeVisible();
      expect(localStorage.getItem("pipeline.ui.failedRoute")).toBe(
        "#/dashboard",
      );

      await user.click(screen.getByRole("button", { name: "Go to Home" }));
      expect(
        await screen.findByRole("heading", {
          name: "What would you like to do?",
        }),
      ).toBeVisible();
      expect(localStorage.getItem("pipeline.ui.failedRoute")).toBeNull();
    } finally {
      dashboard.fail = false;
      errors.mockRestore();
    }
  });

  it("opens Home instead of a page that failed at the last launch", async () => {
    localStorage.setItem("pipeline.ui.route", "#/dashboard");
    localStorage.setItem("pipeline.ui.failedRoute", "#/dashboard");
    render(<App />);

    expect(
      await screen.findByRole("heading", {
        name: "What would you like to do?",
      }),
    ).toBeVisible();
    expect(screen.queryByText("Dashboard workspace")).not.toBeInTheDocument();
  });

  it("says so when a listed conversation can’t be opened", async () => {
    const user = userEvent.setup();
    localStorage.setItem("pipeline.ui.page", "home");
    const unhandled = invoke.getMockImplementation()!;
    invoke.mockImplementation((command: string, args?: unknown) => {
      if (command === "workbench_list_workspaces")
        return Promise.resolve({ workspaces: [] });
      if (command === "workbench_conversation_index")
        return Promise.resolve({
          items: [
            {
              session: { id: "gone", title: "Deleted", updatedAt: "now" },
              projectName: null,
            },
          ],
          nextCursor: null,
        });
      if (command === "workbench_session_snapshot")
        return Promise.reject(new Error("Conversation not found"));
      return unhandled(command, args);
    });
    render(<App />);

    await user.click(await screen.findByRole("button", { name: "Search" }));
    await user.click(await screen.findByRole("option", { name: /Deleted/ }));

    await waitFor(() =>
      expect(mocks.notify).toHaveBeenCalledWith(
        expect.stringContaining("Conversation not found"),
        "error",
      ),
    );
  });

  it.each([
    ["opened", "workbench_session_snapshot"],
    ["started", "workbench_create_session"],
  ])(
    "reads a structured error when a conversation cannot be %s",
    async (word, failing) => {
      const user = userEvent.setup();
      localStorage.setItem("pipeline.ui.page", "home");
      const unhandled = invoke.getMockImplementation()!;
      invoke.mockImplementation((command: string, args?: unknown) => {
        if (command === "workbench_list_workspaces")
          return Promise.resolve({ workspaces: [] });
        if (command === "workbench_conversation_index")
          return Promise.resolve({
            items: [
              {
                session: { id: "gone", title: "Deleted", updatedAt: "now" },
                projectName: null,
              },
            ],
            nextCursor: null,
          });
        if (command === failing)
          return Promise.reject({
            code: "not_found",
            message: "This conversation no longer exists.",
            retryable: false,
            recovery: "Choose another conversation.",
          });
        return unhandled(command, args);
      });
      render(<App />);

      if (word === "opened") {
        await user.click(await screen.findByRole("button", { name: "Search" }));
        await user.click(
          await screen.findByRole("option", { name: /Deleted/ }),
        );
      } else {
        await user.click(await screen.findByRole("button", { name: "New" }));
        await user.click(
          await screen.findByRole("menuitem", { name: /New conversation/ }),
        );
      }

      await waitFor(() =>
        expect(mocks.notify).toHaveBeenCalledWith(
          `Couldn’t ${word === "opened" ? "open" : "start"} the conversation. This conversation no longer exists. Choose another conversation.`,
          "error",
        ),
      );
    },
  );

  it("leaves Search closed behind a confirmation", async () => {
    localStorage.setItem("pipeline.ui.page", "home");
    render(<App />);
    await screen.findByRole("button", { name: "Home" });
    const search = () => screen.queryByRole("dialog", { name: "Search" });
    const confirmation = document.createElement("dialog");
    confirmation.setAttribute("open", "");
    document.body.append(confirmation);
    fireEvent.keyDown(window, { key: "k", metaKey: true });
    await act(async () => {});
    expect(search()).toBeNull();

    confirmation.remove();
    fireEvent.keyDown(window, { key: "k", metaKey: true });
    await waitFor(() => expect(search()).not.toBeNull());
  });

  it("leaves Search to Shift+K and to keys the focused editor handled", async () => {
    localStorage.setItem("pipeline.ui.page", "home");
    render(<App />);
    await screen.findByRole("button", { name: "Home" });
    const search = () => screen.queryByRole("dialog", { name: "Search" });
    fireEvent.keyDown(window, { key: "K", ctrlKey: true, shiftKey: true });
    const editor = document.createElement("div");
    document.body.append(editor);
    editor.addEventListener("keydown", (event) => event.preventDefault());
    fireEvent.keyDown(editor, { key: "k", ctrlKey: true });
    editor.remove();
    await act(async () => {});
    expect(search()).toBeNull();

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    await waitFor(() => expect(search()).not.toBeNull());
  });

  it.each(["home", "project-index"])(
    "starts a chat without a project from %s",
    async (page) => {
      const user = userEvent.setup();
      localStorage.setItem("pipeline.ui.page", page);
      const unhandled = invoke.getMockImplementation()!;
      invoke.mockImplementation((command: string, args?: unknown) => {
        if (command === "workbench_project_index") return Promise.resolve([]);
        if (command === "workbench_create_session")
          return Promise.resolve({ record: { id: "created" } });
        if (command === "workbench_session_snapshot")
          return Promise.resolve({
            session: { id: "created", workspaceId: null },
          });
        return unhandled(command, args);
      });
      render(<App />);

      if (page === "project-index") {
        await user.click(
          await screen.findByRole("tab", { name: "Conversations" }),
        );
        await user.click(
          await screen.findByRole("button", { name: "New conversation" }),
        );
      } else {
        // Home starts conversations from the sidebar's New menu.
        await user.click(await screen.findByRole("button", { name: "New" }));
        await user.click(
          screen.getByRole("menuitem", { name: /^New conversation/ }),
        );
      }

      await waitFor(() =>
        expect(invoke).toHaveBeenCalledWith(
          "workbench_create_session",
          expect.objectContaining({
            request: expect.objectContaining({ workspaceId: null }),
          }),
        ),
      );
      await waitFor(() =>
        expect(router.route).toMatchObject({
          page: "workspace",
          sessionId: "created",
        }),
      );
    },
  );

  it("reopens guided setup and the example Review from Home", async () => {
    const user = userEvent.setup();
    // A first visit: no projects and no saved reviews, so Home offers both.
    const original = invoke.getMockImplementation()!;
    invoke.mockImplementation((command: string, args?: unknown) =>
      command === "workbench_list_workspaces"
        ? Promise.resolve({ sequence: 1, workspaces: [] })
        : command === "list_runs"
          ? Promise.resolve([])
          : original(command, args),
    );
    localStorage.setItem("pipeline.ui.page", "home");
    render(<App />);
    await screen.findByRole("heading", { name: "What would you like to do?" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    await user.click(
      await screen.findByRole("button", { name: "Set up Pipeline" }),
    );
    await screen.findByRole("dialog", { name: "Get started with Pipeline" });
    await user.keyboard("{Escape}");
    await user.click(
      screen.getByRole("button", { name: "See an example review" }),
    );
    expect(
      // This opens the lazily loaded report reader, including Markdown/math.
      await screen.findByRole(
        "dialog",
        {
          name: "Example review",
        },
        { timeout: 5000 },
      ),
    ).toBeVisible();
    expect(invoke).not.toHaveBeenCalledWith(
      "save_annotations",
      expect.anything(),
    );
  });

  it("opens All projects even when a project was previously selected", async () => {
    const original = invoke.getMockImplementation()!;
    invoke.mockImplementation((command: string, args: unknown) =>
      command === "workbench_project_index"
        ? Promise.resolve([])
        : original(command, args),
    );
    localStorage.setItem("pipeline.workspace.workspaceId", "previous-project");
    const user = userEvent.setup();
    render(<App />);
    await user.click(screen.getByRole("button", { name: "Projects" }));
    expect(localStorage.getItem("pipeline.ui.page")).not.toBe("project-index");
    await user.click(screen.getByRole("button", { name: "All projects" }));
    // The sidebar's Projects list says so too; this is the page's.
    expect(
      await within(screen.getByRole("main")).findByText("No projects yet."),
    ).toBeVisible();
    expect(invoke).not.toHaveBeenCalledWith(
      "workbench_project_home",
      expect.anything(),
    );
    expect(localStorage.getItem("pipeline.ui.page")).toBe("project-index");
  });

  it("starts a review without an acknowledgement step", async () => {
    render(<App />);
    await screen.findByRole("button", { name: "Start review" });
    expect(
      screen.queryByRole("button", { name: "Got it" }),
    ).not.toBeInTheDocument();
  });

  it("links Review details to the detailed privacy explanation", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Details" }));
    await user.click(screen.getByRole("button", { name: "Data and privacy" }));
    expect(
      await screen.findByRole("heading", {
        level: 1,
        name: "Data and privacy",
      }),
    ).toBeVisible();
    expect(screen.getByText(/plan and data-use terms/i)).toBeVisible();
  });

  it("opens the PaddleOCR install card from Getting started in Help", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Help" }));
    await user.click(
      await screen.findByRole("button", { name: "Full Parser" }),
    );

    expect(await screen.findByText("Settings workspace")).toBeVisible();
    expect(
      screen.getByText("Initial settings section: extraction"),
    ).toBeVisible();
    expect(
      screen.getByText("Settings target: paddleocr-local-engine"),
    ).toBeVisible();
  });

  it("blocks in-app navigation away from unsaved settings", async () => {
    const user = userEvent.setup();
    confirmDialog.mockResolvedValueOnce(false);
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Settings" }));
    await user.click(
      await screen.findByRole("button", { name: "Make settings dirty" }),
    );
    await openTools(user);
    await user.click(screen.getByRole("button", { name: "Review history" }));

    expect(confirmDialog).toHaveBeenCalledWith(
      expect.any(String),
      expect.objectContaining({ title: "Discard unsaved changes?" }),
    );
    expect(screen.getByText("Settings workspace")).toBeVisible();
    expect(screen.queryByText("History workspace")).not.toBeInTheDocument();
  });

  it("blocks activity destinations without mutating them when settings are dirty", async () => {
    const user = userEvent.setup();
    confirmDialog.mockResolvedValueOnce(false);
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Settings" }));
    await user.click(
      await screen.findByRole("button", { name: "Make settings dirty" }),
    );
    // Activity is a destination now; the leave guard runs before it opens.
    await user.click(screen.getByRole("button", { name: "Activity" }));
    await user.click(screen.getByRole("button", { name: "All activity" }));

    expect(confirmDialog).toHaveBeenCalledWith(
      expect.any(String),
      expect.objectContaining({ title: "Discard unsaved changes?" }),
    );
    expect(screen.getByText("Settings workspace")).toBeVisible();
    expect(localStorage.getItem("pipeline.workspace.workspaceId")).toBeNull();
  });

  it("blocks native window close while workflow changes are unsaved", async () => {
    const user = userEvent.setup();
    confirmDialog.mockResolvedValueOnce(false);
    render(<App />);

    await waitFor(() => expect(onCloseRequested).toHaveBeenCalledTimes(1));
    await openTools(user);
    await user.click(screen.getByRole("button", { name: "Workflow designer" }));
    await user.click(
      await screen.findByRole("button", { name: "Make workflow dirty" }),
    );

    const event = { preventDefault: vi.fn() };
    const closeHandler = onCloseRequested.mock.calls[0][0] as (closeEvent: {
      preventDefault: () => void;
    }) => void;
    await act(async () => closeHandler(event));

    expect(confirmDialog).toHaveBeenCalledWith(
      "Quitting will discard your unsaved changes.",
      expect.anything(),
    );
    expect(event.preventDefault).toHaveBeenCalledTimes(1);
  });

  it("asks before quitting would lose text typed into a project's view", async () => {
    renderHook(() => useUnsavedText("referee response", true));
    confirmDialog.mockResolvedValue(false);
    render(<App />);
    const close = onCloseRequested.mock.calls[0][0] as (event: {
      preventDefault: () => void;
    }) => Promise<void>;
    await act(async () => close({ preventDefault: vi.fn() }));
    expect(confirmDialog).toHaveBeenCalledExactlyOnceWith(
      "Quitting will discard your unsaved changes.",
      expect.objectContaining({ confirmLabel: "Discard and quit" }),
    );
    expect(invoke).not.toHaveBeenCalledWith(
      "complete_app_close",
      expect.anything(),
    );
  });

  it("asks before closing the window would stop a running review", async () => {
    runQueue.runs = [queuedRun("first", "running"), queuedRun("second")];
    confirmDialog.mockResolvedValue(false);
    render(<App />);
    const close = onCloseRequested.mock.calls[0][0] as (event: {
      preventDefault: () => void;
    }) => Promise<void>;
    await act(async () => close({ preventDefault: vi.fn() }));
    expect(confirmDialog).toHaveBeenCalledExactlyOnceWith(
      "Quitting will stop running reviews. 1 review is waiting to run and won’t start.",
      expect.objectContaining({ title: "Quit Pipeline?" }),
    );
    expect(invoke).not.toHaveBeenCalledWith(
      "complete_app_close",
      expect.anything(),
    );
  });

  it("warns when native window-close protection cannot be registered", async () => {
    onCloseRequested.mockRejectedValueOnce(new Error("window API unavailable"));
    render(<App />);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Pipeline cannot warn you about unsaved changes when you quit",
    );
    expect(screen.getByRole("button", { name: "Dismiss" })).toBeVisible();
  });
  it("keeps collection edits on the page when a save fails, then allows a successful retry", async () => {
    const user = userEvent.setup();
    render(<App />);
    // Reached by route here; Review history's ⋯ menu and a project's Reviews
    // view lead to the same page.
    await act(async () => {
      await router.navigate({ page: "projects" });
    });
    await user.click(
      await screen.findByRole("button", { name: "Edit collection" }),
    );
    saveCollection.mockResolvedValue(false);
    await openTools(user);
    await user.click(screen.getByRole("button", { name: "Review history" }));
    expect(
      screen.getByRole("button", { name: "Edit collection" }),
    ).toBeInTheDocument();
    expect(screen.queryByText("History workspace")).not.toBeInTheDocument();
    const event = { preventDefault: vi.fn() };
    await act(async () => onCloseRequested.mock.calls[0][0](event));
    expect(event.preventDefault).toHaveBeenCalled();
    saveCollection.mockResolvedValue(true);
    await openTools(user);
    await user.click(screen.getByRole("button", { name: "Review history" }));
    expect(await screen.findByText("History workspace")).toBeInTheDocument();
  });

  it("honors returning to the collection while navigation is waiting for its save", async () => {
    const user = userEvent.setup();
    render(<App />);
    await act(async () => {
      await router.navigate({ page: "projects" });
    });
    await screen.findByRole("button", { name: "Edit collection" });
    let resolve!: (saved: boolean) => void;
    saveCollection.mockImplementation(
      () =>
        new Promise<boolean>((done) => {
          resolve = done;
        }),
    );
    await openTools(user);
    await user.click(screen.getByRole("button", { name: "Review history" }));
    const returning = router.navigate({ page: "projects" });
    await act(async () => resolve(true));
    await act(async () => {
      await returning;
    });
    expect(
      screen.getByRole("button", { name: "Edit collection" }),
    ).toBeInTheDocument();
    expect(screen.queryByText("History workspace")).not.toBeInTheDocument();
  });
});
