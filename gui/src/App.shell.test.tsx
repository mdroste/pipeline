import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import App from "./App";
import { appClient } from "./lib/appClient";
import { setSessionFold } from "./lib/navRailPreferences";
import { router } from "./lib/router";
import { THEME_STORAGE_KEY } from "./lib/theme";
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
  cancelRun: vi.fn(),
  onCloseRequested: vi.fn(),
  setWindowTheme: vi.fn(),
  listen: vi.fn(),
  confirmDialog: vi.fn(),
  notify: vi.fn(),
  workflowInputMode: { value: "document" },
}));
const { invoke, enqueue, enqueueBatch, setWindowTheme } = mocks;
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
    isMaximized: () => Promise.resolve(false),
    onResized: () => Promise.resolve(vi.fn()),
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
    cancel: mocks.cancelRun,
    dismiss: vi.fn(),
  }),
}));
const platform = vi.hoisted(() => ({ isMac: false, isWindows: false }));
vi.mock("./lib/platform", () => platform);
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

describe("App shell", () => {
  beforeEach(() => {
    reset();
    // A sidebar fold made with the toggle lasts for the session only.
    setSessionFold(null);
    platform.isMac = false;
    platform.isWindows = false;
  });

  it.each(["expanded", "collapsed"])(
    "keeps the %s sidebar policy while entering and leaving Settings",
    async (mode) => {
      localStorage.setItem("pipeline.ui.navRailMode", mode);
      const user = userEvent.setup();
      render(<App />);
      await user.click(screen.getByRole("button", { name: "Settings" }));
      await screen.findByText("Settings workspace");
      expect(
        screen.getByRole("button", {
          name: mode === "expanded" ? "Collapse sidebar" : "Expand sidebar",
        }),
      ).toHaveAttribute("aria-expanded", String(mode === "expanded"));
      expect(
        screen.getByRole("navigation", { name: "Primary" }).closest("aside"),
      ).toHaveStyle({ width: mode === "expanded" ? "216px" : "56px" });

      await act(async () => {
        await router.navigate({ page: "settings", section: "providers" });
      });
      expect(
        screen.getByRole("button", {
          name: mode === "expanded" ? "Collapse sidebar" : "Expand sidebar",
        }),
      ).toBeVisible();
      await user.click(screen.getByRole("button", { name: "Home" }));
      expect(
        screen.getByRole("button", {
          name: mode === "expanded" ? "Collapse sidebar" : "Expand sidebar",
        }),
      ).toBeVisible();
      expect(localStorage.getItem("pipeline.ui.navRailMode")).toBe(mode);
    },
  );

  it.each([
    { name: "macOS (14pt)", center: 14, isWindows: false },
    { name: "macOS (16pt)", center: 16, isWindows: false },
    { name: "Windows", center: null, isWindows: true },
    { name: "Linux", center: null, isWindows: false },
  ])(
    "keeps the $name title bar steady in both sidebar states",
    async ({ center, isWindows }) => {
      const isMac = center !== null;
      const measure = vi
        .spyOn(appClient, "trafficLightCenter")
        .mockResolvedValue(center);
      platform.isMac = isMac;
      platform.isWindows = isWindows;
      const user = userEvent.setup();
      render(<App />);
      const bar = screen.getByTestId("window-title-bar");
      const toggle = screen.getByRole("button", { name: "Collapse sidebar" });
      expect(bar).toHaveClass("shrink-0", "border-b");
      const checkAlignment = () => {
        if (center !== null) {
          expect(bar).toHaveStyle({ height: `${center * 2}px` });
          expect(toggle).toHaveStyle({ top: `${center}px` });
          expect(toggle).toHaveClass("-translate-y-1/2");
        } else {
          expect(measure).not.toHaveBeenCalled();
          expect(bar).toHaveClass("h-8");
        }
      };
      await waitFor(checkAlignment);
      expect(bar.parentElement).toHaveClass("flex-col");
      expect(bar.contains(toggle)).toBe(true);
      if (isMac || isWindows) {
        expect(bar).toHaveAttribute("data-tauri-drag-region", "deep");
      } else {
        expect(bar).not.toHaveAttribute("data-tauri-drag-region");
      }
      expect(screen.queryByTestId("window-drag-strip")).not.toBeInTheDocument();
      if (isWindows)
        expect(
          screen.getByRole("group", { name: "Window controls" }),
        ).toBeVisible();

      await user.click(toggle);
      expect(screen.getByTestId("window-title-bar")).toBe(bar);
      checkAlignment();
      expect(screen.getByRole("button", { name: "Expand sidebar" })).toBe(
        toggle,
      );
      expect(toggle).toHaveFocus();
      expect(toggle).toHaveAttribute("aria-expanded", "false");

      await user.click(toggle);
      expect(screen.getByTestId("window-title-bar")).toBe(bar);
      checkAlignment();
      expect(toggle).toHaveAttribute("aria-expanded", "true");
      expect(toggle).toHaveFocus();
      measure.mockRestore();
    },
  );

  it("keeps Mac pointer clicks from forcing focus and describes the next sidebar action on hover", async () => {
    platform.isMac = true;
    const user = userEvent.setup();
    render(<App />);
    const toggle = screen.getByRole("button", { name: "Collapse sidebar" });
    expect(toggle).toHaveClass("!h-[24px]", "focus-visible:!-outline-offset-1");
    await user.hover(toggle);
    expect(await screen.findByRole("tooltip")).toHaveTextContent(
      "Collapse sidebar (⌃⌘S)",
    );

    // WebKit dispatches a mouse click without focusing the button.
    fireEvent.pointerDown(toggle);
    fireEvent.click(toggle);
    expect(toggle).not.toHaveFocus();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    await user.unhover(toggle);
    await user.hover(toggle);
    expect(await screen.findByRole("tooltip")).toHaveTextContent(
      "Expand sidebar (⌃⌘S)",
    );

    await user.unhover(toggle);
    act(() => toggle.focus());
    await user.keyboard("{Enter}");
    expect(toggle).toHaveFocus();
    expect(toggle).toHaveAttribute("aria-expanded", "true");
  });

  it("supports light, dark, and live system appearance preferences", async () => {
    appearance.systemIsDark = true;
    const user = userEvent.setup();
    render(<App />);

    await waitFor(() => {
      expect(document.documentElement).toHaveClass("dark");
      expect(document.documentElement).not.toHaveClass("theme-switching");
      expect(setWindowTheme).toHaveBeenCalledWith(null);
    });

    await user.click(await screen.findByRole("button", { name: "Settings" }));
    await user.click(
      await screen.findByRole("button", { name: "Use light theme" }),
    );
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe("light");
    expect(document.documentElement).not.toHaveClass("dark");
    expect(setWindowTheme).toHaveBeenLastCalledWith("light");

    act(() =>
      appearance.systemThemeListener?.({
        matches: true,
      } as MediaQueryListEvent),
    );
    expect(document.documentElement).not.toHaveClass("dark");

    await user.click(
      await screen.findByRole("button", { name: "Use system theme" }),
    );
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe("system");
    expect(setWindowTheme).toHaveBeenLastCalledWith(null);
    expect(document.documentElement).toHaveClass("dark");

    act(() =>
      appearance.systemThemeListener?.({
        matches: false,
      } as MediaQueryListEvent),
    );
    expect(document.documentElement).not.toHaveClass("dark");
  });

  it("estimates a chosen document in the summary bar and starts it from there", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(
      await screen.findByRole("button", { name: "Choose test paper" }),
    );
    const bar = screen.getByRole("region", { name: "This review" });
    await waitFor(() => expect(bar).not.toHaveTextContent("Estimating use…"), {
      timeout: 3000,
    });
    const plans = invoke.mock.calls.filter(
      ([command, args]) => command === "get_execution_plan" && args?.paperPath,
    ).length;
    expect(plans).toBeGreaterThan(0);
    await user.click(within(bar).getByRole("button", { name: "Start review" }));
    await waitFor(() => expect(enqueue).toHaveBeenCalled());
    // The estimate's plan starts as prepared: no second plan, no dialog.
    expect(
      invoke.mock.calls.filter(
        ([command, args]) =>
          command === "get_execution_plan" && args?.paperPath,
      ),
    ).toHaveLength(plans);
    expect(screen.queryByRole("dialog", { name: "Review details" })).toBeNull();
  });

  it("launches several selected documents as a batch from New review", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(
      await screen.findByRole("button", { name: "Choose two papers" }),
    );
    await user.click(
      screen.getByRole("button", { name: "Add 2 reviews to queue" }),
    );
    const details = await screen.findByRole("dialog", {
      name: "Review details",
    });
    expect(within(details).getByText("2 documents")).toBeVisible();
    expect(
      invoke.mock.calls
        .filter(
          ([command, args]) =>
            command === "get_execution_plan" && args?.paperPath,
        )
        .map(([, args]) => args.paperPath),
    ).toEqual(["/tmp/a.pdf", "/tmp/b.pdf"]);
    await user.click(
      within(details).getByRole("button", { name: "Add 2 reviews to queue" }),
    );

    await waitFor(() =>
      expect(enqueueBatch).toHaveBeenCalledWith({
        authorNote: null,
        matchWriting: false,
        expectedProfileSnapshotId: "snapshot-test",
        paths: ["/tmp/a.pdf", "/tmp/b.pdf"],
        variables: null,
        extraInputs: null,
        expectedProfileConfigSnapshotId: "config-test",
        runParallelOverrides: {
          review: { provider: "claude", model: "", effort: "" },
          agents: [],
          model_overrides: {},
          effort_overrides: {},
          clear_settings_exceptions: true,
          override_workflow_pins: true,
        },
      }),
    );
    // Each document is its own queued review in Activity; the Batch page
    // shows their progress together.
    expect(await screen.findByText(/^Batch workspace/)).toBeVisible();
    await user.click(screen.getByRole("button", { name: /^Activity/ }));
    expect(screen.getByRole("button", { name: /^b\.pdf/ })).toBeVisible();
    await user.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: "New" })).toBeEnabled();
    expect(invoke).not.toHaveBeenCalledWith("start_batch", expect.anything());

    await openTools(user);
    await user.click(
      within(screen.getByRole("navigation", { name: "Primary" })).getByRole(
        "button",
        { name: "Review history" },
      ),
    );
    expect(await screen.findByText("History workspace")).toBeVisible();
    // Away from the Batch page, Reviews still leads back to it.
    expect(
      within(screen.getByRole("navigation", { name: "Primary" })).getByRole(
        "button",
        { name: "Batch reviews" },
      ),
    ).toBeVisible();
    expect(enqueue).not.toHaveBeenCalled();
  });

  it("keeps revision reconciliation out of the main run controls", async () => {
    const user = userEvent.setup();
    render(<App />);

    expect(
      screen.queryByRole("checkbox", { name: /compare with previous run/i }),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Choose test paper" }));
    await user.click(screen.getByRole("button", { name: "Start review" }));
    expect(
      await screen.findByRole("dialog", { name: "Review details" }),
    ).toBeVisible();
    expect(enqueue).not.toHaveBeenCalled();
    await user.click(
      within(screen.getByRole("dialog", { name: "Review details" })).getByRole(
        "button",
        { name: "Start review" },
      ),
    );
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith("get_execution_plan", {
        authorNote: null,
        matchWriting: false,
        variables: null,
        extraInputs: null,
        expectedProfileConfigSnapshotId: "config-test",
        runParallelOverrides: {
          review: { provider: "claude", model: "", effort: "" },
          agents: [],
          model_overrides: {},
          effort_overrides: {},
          clear_settings_exceptions: true,
          override_workflow_pins: true,
        },
        diff: false,
        paperPath: "/tmp/test-paper.pdf",
        inputInterpretation: "document",
      });
      expect(enqueue).toHaveBeenLastCalledWith({
        authorNote: null,
        matchWriting: false,
        paperPath: "/tmp/test-paper.pdf",
        inputInterpretation: "document",
        diff: false,
        variables: null,
        extraInputs: null,
        expectedProfileSnapshotId: "snapshot-test",
        runParallelOverrides: {
          review: { provider: "claude", model: "", effort: "" },
          agents: [],
          model_overrides: {},
          effort_overrides: {},
          clear_settings_exceptions: true,
          override_workflow_pins: true,
        },
      });
      expect(enqueue).toHaveBeenCalledTimes(1);
    });
    expect(
      await screen.findByRole("heading", { name: "test-paper.pdf" }),
    ).toBeVisible();
    expect(router.route).toEqual({ page: "main", runKey: "test-paper" });
    await user.click(screen.getByRole("button", { name: /^Activity/ }));
    expect(
      screen.getByRole("button", { name: /^test-paper\.pdf/ }),
    ).toHaveAttribute("aria-current", "page");
    await user.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: "New" })).toBeEnabled();
  });

  it("confirms before discarding a paused parse and cancels only that review", async () => {
    const user = userEvent.setup();
    mocks.cancelRun.mockReset().mockResolvedValue(undefined);
    mocks.confirmDialog
      .mockResolvedValueOnce(false)
      .mockResolvedValueOnce(true);
    mocks.runQueue.runs = [
      queuedRun("other", "running"),
      queuedRun("draft", "running", {
        stage: "extracting",
        paddlePaused: true,
      }),
    ];
    render(<App />);
    await act(async () => {
      await router.navigate({ page: "main", runKey: "draft" });
    });
    const cancel = await screen.findByRole("button", { name: "Stop review" });
    await user.click(cancel);
    expect(mocks.confirmDialog).toHaveBeenCalledWith(
      expect.stringContaining("unfinished parse"),
      expect.objectContaining({ cancelLabel: "Keep paused" }),
    );
    expect(mocks.cancelRun).not.toHaveBeenCalled();
    await user.click(cancel);
    expect(mocks.cancelRun).toHaveBeenCalledExactlyOnceWith("draft");
  });

  it("keeps batch selection in New run instead of the left navigation", async () => {
    render(<App />);

    await screen.findByRole("button", { name: "Start review" });
    expect(
      screen.queryByRole("button", { name: "Batch" }),
    ).not.toBeInTheDocument();
  });

  it("opens Gallery from Designer instead of the primary navigation", async () => {
    const user = userEvent.setup();
    render(<App />);

    await screen.findByRole("button", { name: "Start review" });
    expect(
      screen.queryByRole("button", { name: "Gallery" }),
    ).not.toBeInTheDocument();

    await openTools(user);
    await user.click(screen.getByRole("button", { name: "Designer" }));
    await user.click(await screen.findByRole("button", { name: "Gallery" }));

    expect(await screen.findByText("Gallery workspace")).toBeVisible();
    expect(screen.getByRole("button", { name: "Designer" })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  it("shows run setup only in the new-review workspace", async () => {
    const user = userEvent.setup();
    render(<App />);

    expect(screen.getByTestId("run-setup-panel")).toBeVisible();
    await openTools(user);
    // New review leads the Reviews section and shows as current while open.
    expect(
      screen.getByRole("button", { name: /^Reviews/, expanded: true }),
    ).toHaveAttribute("data-active", "true");
    expect(screen.getByRole("button", { name: "New review" })).toHaveAttribute(
      "aria-current",
      "page",
    );

    await openTools(user);
    await user.click(screen.getByRole("button", { name: "Review history" }));
    expect(await screen.findByText("History workspace")).toBeVisible();
    expect(screen.queryByTestId("run-setup-panel")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Review history" }),
    ).toHaveAttribute("aria-current", "page");

    expect(
      screen.getByRole("button", { name: "New review" }),
    ).not.toHaveAttribute("aria-current");

    await user.click(screen.getByRole("button", { name: "New review" }));
    expect(await screen.findByTestId("run-setup-panel")).toBeVisible();
    expect(screen.getByRole("button", { name: "New review" })).toHaveAttribute(
      "aria-current",
      "page",
    );

    await user.click(screen.getByRole("button", { name: "Review history" }));
    await user.click(screen.getByRole("button", { name: "New" }));
    await user.click(screen.getByRole("menuitem", { name: /^New review/ }));
    expect(await screen.findByTestId("run-setup-panel")).toBeVisible();
  });

  it("folds the sidebar to icons, keeps focus on the toggle, and remembers the choice", async () => {
    const user = userEvent.setup();
    const { unmount } = render(<App />);

    expect(screen.getByTestId("window-title-bar")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Collapse sidebar" }));
    expect(
      screen.getByRole("button", { name: "Expand sidebar" }),
    ).toHaveFocus();
    expect(screen.getByRole("button", { name: "Home" })).toBeVisible();
    expect(screen.getByTestId("run-setup-panel")).toBeVisible();

    unmount();
    render(<App />);
    const expand = screen.getByRole("button", { name: "Expand sidebar" });
    expect(expand).not.toHaveFocus();

    await user.click(expand);
    expect(
      screen.getByRole("button", { name: "Collapse sidebar" }),
    ).toHaveFocus();
    expect(screen.getByTestId("window-title-bar")).toBeVisible();
  });
});
