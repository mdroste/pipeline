import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useLayoutEffect, type ComponentProps } from "react";
import { createPortal } from "react-dom";
import NavRail, { NAV_RAIL_WIDTH } from "./NavRail";
import { NavRailSlotProvider, useNavRailSlot } from "./nav-rail/navRailSlot";
import { queuedRun } from "../test/queuedRunFixture";
import type { QueuedRun } from "../lib/reviewTypes";
import type { AutomationSummary } from "../lib/automationClient";
import { router } from "../lib/router";
import type { AutomationsRailReport } from "./nav-rail/navRailSlot";

const index = vi.hoisted(() =>
  vi.fn(async () => ({ items: [] as unknown[], nextCursor: null })),
);
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: { index },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));
const automationList = vi.hoisted(() =>
  vi.fn(async (_view: string): Promise<AutomationSummary[]> => []),
);
vi.mock("../lib/automationClient", () => ({
  automationClient: { list: automationList },
}));
function automation(
  kind: AutomationSummary["kind"],
  id: string,
  name: string,
  state: string,
  updatedAt: number,
): AutomationSummary {
  return { kind, id, name, state, reason: null, updatedAt, dueAt: null };
}
const unfiledRow = {
  session: {
    id: "loose",
    workspaceId: null,
    title: "Loose idea",
    archivedAt: null,
    updatedAt: "2026-12-01T10:00:00Z",
  },
  projectName: null,
};

// Times relative to now so the rail's relative labels are stable.
function run(
  key: string,
  status: QueuedRun["status"],
  extra: Partial<QueuedRun> = {},
): QueuedRun {
  const now = Date.now();
  const finished = status !== "running" && status !== "queued";
  return queuedRun(key, status, {
    stage: status === "running" ? "dispatching" : null,
    startedAt: status === "queued" ? null : now - 125_000,
    finishedAt: finished ? now - 30_000 : null,
    ...extra,
  });
}

function railProps(
  overrides: Partial<ComponentProps<typeof NavRail>> = {},
): ComponentProps<typeof NavRail> {
  return {
    activePage: "home",
    dependenciesReady: true,
    dependenciesLoading: false,
    width: NAV_RAIL_WIDTH.default,
    onResize: vi.fn(),
    onNewRun: vi.fn(),
    onNavigate: vi.fn(),
    onDependencies: vi.fn(),
    ...overrides,
  };
}

function renderRail(overrides: Partial<ComponentProps<typeof NavRail>> = {}) {
  const props = railProps(overrides);
  render(<NavRail {...props} />);
  return props;
}

const expand = (user: ReturnType<typeof userEvent.setup>, section: string) =>
  user.click(screen.getByRole("button", { name: section, expanded: false }));

describe("NavRail", () => {
  beforeEach(() => {
    localStorage.clear();
    automationList.mockReset();
    automationList.mockResolvedValue([]);
  });

  it("animates toggles from the visible width without animating manual resizing", () => {
    const cancel = vi.fn();
    const animate = vi.fn(
      (_frames: Keyframe[], _options: KeyframeAnimationOptions) => ({
        cancel,
        playState: "running",
      }),
    );
    const props = railProps({ width: 280 });
    const { container, rerender, unmount } = render(<NavRail {...props} />);
    const aside = container.querySelector("aside")!;
    Object.defineProperty(aside, "animate", { value: animate });
    vi.spyOn(aside, "getBoundingClientRect").mockReturnValue({
      width: 150,
    } as DOMRect);

    rerender(<NavRail {...props} collapsed />);
    expect(container.querySelector("aside")).toBe(aside);
    expect(animate.mock.calls[0]).toEqual([
      [
        expect.objectContaining({ width: "280px" }),
        expect.objectContaining({ width: "56px" }),
      ],
      expect.objectContaining({ duration: 180 }),
    ]);

    rerender(<NavRail {...props} />);
    expect(cancel).toHaveBeenCalledOnce();
    expect(animate.mock.calls[1][0][0]).toEqual(
      expect.objectContaining({ width: "150px" }),
    );
    rerender(<NavRail {...props} width={300} />);
    expect(animate).toHaveBeenCalledTimes(2);
    unmount();
  });

  it("skips sidebar motion when reduced motion is requested", () => {
    vi.stubGlobal(
      "matchMedia",
      vi.fn(() => ({ matches: true })),
    );
    const props = railProps();
    const { container, rerender } = render(<NavRail {...props} />);
    const animate = vi.fn();
    Object.defineProperty(container.querySelector("aside"), "animate", {
      value: animate,
    });
    rerender(<NavRail {...props} collapsed />);
    expect(animate).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });

  it.each(["Projects", "Reviews"])(
    "toggles %s without leaving the current page",
    async (name) => {
      const user = userEvent.setup();
      const props = renderRail();
      const toggle = screen.getByRole("button", { name, expanded: false });

      await user.click(toggle);
      expect(toggle).toHaveAttribute("aria-expanded", "true");
      expect(screen.getByRole("group", { name })).toBeVisible();

      await user.click(toggle);
      expect(toggle).toHaveAttribute("aria-expanded", "false");
      expect(screen.queryByRole("group", { name })).toBeNull();
      expect(props.onNavigate).not.toHaveBeenCalled();
      expect(props.onNewRun).not.toHaveBeenCalled();
    },
  );

  it.each([true, false])(
    "opens Dashboard directly with collapsed=%s",
    async (collapsed) => {
      const props = renderRail({ collapsed, activePage: "dashboard" });
      const dashboard = screen.getByRole("button", { name: "Dashboard" });
      expect(dashboard).toHaveAttribute("aria-current", "page");
      await userEvent.click(dashboard);
      expect(props.onNavigate).toHaveBeenCalledWith("dashboard");
    },
  );

  it("opens the project index and review pages from their sections", async () => {
    const user = userEvent.setup();
    const props = renderRail();

    expect(screen.getByRole("button", { name: "Home" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(screen.queryByRole("button", { name: "History" })).toBeNull();
    expect(screen.getByRole("button", { name: "Tools ready" })).toBeVisible();

    expect(screen.queryByRole("button", { name: "Conversations" })).toBeNull();
    await expand(user, "Projects");
    await user.click(screen.getByRole("button", { name: "All projects" }));
    expect(props.onNavigate).toHaveBeenCalledWith("project-index");

    await expand(user, "Reviews");
    const reviews = within(screen.getByRole("group", { name: "Reviews" }));
    // Only places: New review lives in the New menu, and Collections opens
    // from Review history.
    expect(
      reviews.getAllByRole("button").map((button) => button.textContent),
    ).toEqual(["Review history", "Workflow designer"]);
    await user.click(reviews.getByRole("button", { name: "Review history" }));
    expect(props.onNavigate).toHaveBeenLastCalledWith("history");
    await user.click(
      reviews.getByRole("button", { name: "Workflow designer" }),
    );
    expect(props.onNavigate).toHaveBeenLastCalledWith("pipeline");
    expect(props.onNewRun).not.toHaveBeenCalled();
  });

  it("marks no Reviews row while New review's setup is open", () => {
    render(<NavRail {...railProps({ activePage: "main" })} />);
    const reviews = within(screen.getByRole("group", { name: "Reviews" }));
    for (const row of reviews.getAllByRole("button"))
      expect(row).not.toHaveAttribute("aria-current");
  });

  it("lists Automations' pages, then what needs you or is running", async () => {
    const user = userEvent.setup();
    const navigate = vi.spyOn(router, "navigate").mockResolvedValue(true);
    onTestFinished(() => navigate.mockRestore());
    const onNewAutomation = vi.fn();
    automationList.mockResolvedValueOnce([
      automation("task", "t1", "Weekly check", "queued", 50),
      automation("discovery", "d1", "Housing discovery", "running", 40),
      automation("task", "t2", "Revise chapter 2", "attention", 10),
      automation("research", "r1", "Wage mechanism", "starting", 30),
      automation("task", "t3", "Older run", "running", 20),
    ]);
    const props = renderRail({ onNewAutomation, tasksAttention: true });

    expect(screen.getByLabelText("Automation update")).toBeVisible();
    // Nothing is read while the section is closed.
    expect(automationList).not.toHaveBeenCalled();
    // The header's name includes its update badge.
    await user.click(
      screen.getByRole("button", { name: /^Automations/, expanded: false }),
    );
    expect(automationList).toHaveBeenCalledWith("active");
    const section = within(screen.getByRole("group", { name: "Automations" }));
    const underway = within(
      await section.findByRole("group", { name: "Underway" }),
    );
    // Needs you first, then running ones newest first, at most three. Waiting
    // work stays on the page. Each row names its status for screen readers
    // and in its tooltip; on screen a status dot leads it.
    const rows = underway.getAllByRole("button");
    expect(rows.map((row) => row.textContent)).toEqual([
      "Revise chapter 2, Needs you",
      "Housing discovery, Running",
      "Wage mechanism, Running",
    ]);
    expect(rows[0]).toHaveAccessibleName("Revise chapter 2, Needs you");
    expect(rows[0]).toHaveAttribute("title", "Revise chapter 2 · Needs you");
    expect(
      section.getAllByRole("button").map((button) => button.textContent),
    ).toEqual(expect.arrayContaining(["All automations", "Schedules"]));
    expect(section.queryByRole("button", { name: "New automation" })).toBe(
      null,
    );

    await user.click(section.getByRole("button", { name: "All automations" }));
    expect(props.onNavigate).toHaveBeenLastCalledWith("tasks");
    await user.click(section.getByRole("button", { name: "Schedules" }));
    expect(navigate).toHaveBeenLastCalledWith({
      page: "tasks",
      view: "scheduled",
    });
    await user.click(underway.getByRole("button", { name: /Housing/ }));
    expect(navigate).toHaveBeenLastCalledWith({
      page: "tasks",
      discoveryId: "d1",
    });
    await user.click(underway.getByRole("button", { name: /Wage/ }));
    expect(navigate).toHaveBeenLastCalledWith({
      page: "tasks",
      investigationId: "r1",
    });
    await user.click(underway.getByRole("button", { name: /Revise/ }));
    expect(navigate).toHaveBeenLastCalledWith({ page: "tasks", taskId: "t2" });

    await user.click(screen.getByRole("button", { name: "New" }));
    await user.click(screen.getByRole("menuitem", { name: /^New automation/ }));
    expect(onNewAutomation).toHaveBeenCalledOnce();
  });

  it("leaves Underway out while nothing needs you or runs", async () => {
    const user = userEvent.setup();
    automationList.mockResolvedValueOnce([
      automation("task", "t1", "Weekly check", "queued", 50),
    ]);
    renderRail();
    await expand(user, "Automations");
    await waitFor(() => expect(automationList).toHaveBeenCalled());
    const section = within(screen.getByRole("group", { name: "Automations" }));
    expect(
      section.getAllByRole("button").map((button) => button.textContent),
    ).toEqual(["All automations", "Schedules"]);
    expect(section.queryByRole("group", { name: "Underway" })).toBeNull();
  });

  it("marks the Automations page on screen and the automation open beside it", async () => {
    automationList.mockResolvedValue([
      automation("discovery", "d1", "Housing discovery", "running", 40),
    ]);
    const { rerender } = render(
      <NavRailSlotProvider>
        <NavRail {...railProps({ activePage: "tasks" })} />
        <AutomationsReporter
          report={{
            view: "history",
            creating: false,
            open: { kind: "discovery", id: "d1" },
          }}
        />
      </NavRailSlotProvider>,
    );
    // The section holding the page opens by itself.
    const section = within(screen.getByRole("group", { name: "Automations" }));
    expect(
      section.getByRole("button", { name: "All automations" }),
    ).toHaveAttribute("aria-current", "page");
    expect(
      await section.findByRole("button", { name: /Housing discovery/ }),
    ).toHaveAttribute("aria-current", "true");

    const show = (report: AutomationsRailReport) =>
      rerender(
        <NavRailSlotProvider>
          <NavRail {...railProps({ activePage: "tasks" })} />
          <AutomationsReporter report={report} />
        </NavRailSlotProvider>,
      );
    show({ view: "scheduled", creating: false, open: null });
    expect(section.getByRole("button", { name: "Schedules" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(
      section.getByRole("button", { name: "All automations" }),
    ).not.toHaveAttribute("aria-current");

    // The builder is no row's page.
    show({ view: "active", creating: true, open: null });
    for (const row of section.getAllByRole("button"))
      expect(row).not.toHaveAttribute("aria-current");
  });

  it("keeps the name Reviews inside a project", () => {
    render(
      <NavRailSlotProvider>
        <NavRail {...railProps({ activePage: "workspace" })} />
        <ProjectReporter />
      </NavRailSlotProvider>,
    );
    expect(
      screen.getByRole("button", { name: /^Reviews/, expanded: false }),
    ).toBeVisible();
    expect(screen.queryByRole("button", { name: /All reviews/ })).toBeNull();
  });

  it("lists Batch reviews under Reviews while a batch runs", async () => {
    const user = userEvent.setup();
    const props = renderRail({ batchActive: true });
    await expand(user, "Reviews");
    const reviews = within(screen.getByRole("group", { name: "Reviews" }));
    await user.click(reviews.getByRole("button", { name: "Batch reviews" }));
    expect(props.onNavigate).toHaveBeenCalledWith("batch");
  });

  it("marks Activity, and nothing else, while its page is open", () => {
    for (const collapsed of [false, true]) {
      renderRail({
        activePage: "activity",
        collapsed,
        // Work in progress never makes the row look like the open page.
        runs: [run("active", "running")],
      });
      expect(
        screen
          .getAllByRole("button")
          .filter((button) => button.getAttribute("aria-current") === "page")
          .map((button) => button.getAttribute("aria-label")),
      ).toEqual(["Activity: 1 running"]);
      expect(
        screen.getByRole("button", { name: "Dashboard" }),
      ).not.toHaveAttribute("data-active");
      cleanup();
    }
  });

  it("shows each shortcut in its tooltip", async () => {
    const user = userEvent.setup();
    renderRail({ onSearch: vi.fn() });
    await user.hover(screen.getByRole("button", { name: "Search" }));
    expect(await screen.findByRole("tooltip")).toHaveTextContent(
      "Search (Ctrl+K)",
    );
    await user.unhover(screen.getByRole("button", { name: "Search" }));
    await user.click(screen.getByRole("button", { name: "New" }));
    expect(
      screen.getByRole("menuitem", { name: /^New conversation/ }),
    ).toHaveTextContent("Ctrl+N");
  });

  it("starts each kind of work from one menu", async () => {
    const user = userEvent.setup();
    const onNewConversation = vi.fn();
    const onNewProject = vi.fn();
    const props = renderRail({ onNewConversation, onNewProject });

    const choose = async (name: RegExp) => {
      await user.click(screen.getByRole("button", { name: "New" }));
      await user.click(screen.getByRole("menuitem", { name }));
    };
    await choose(/^New conversation/);
    expect(onNewConversation).toHaveBeenCalledOnce();
    await choose(/^New review/);
    expect(props.onNewRun).toHaveBeenCalledOnce();
    await choose(/^New project/);
    expect(onNewProject).toHaveBeenCalledOnce();
    await choose(/^New automation/);
    expect(props.onNavigate).toHaveBeenCalledWith("tasks");
  });

  it("opens the section holding the page and remembers a section left open", async () => {
    const user = userEvent.setup();
    const { rerender } = render(
      <NavRail {...railProps({ activePage: "pipeline" })} />,
    );
    expect(
      screen.getByRole("button", { name: "Workflow designer" }),
    ).toHaveAttribute("aria-current", "page");

    rerender(<NavRail {...railProps({ activePage: "home" })} />);
    expect(
      screen.queryByRole("button", { name: "Workflow designer" }),
    ).toBeNull();

    const reviews = screen.getByRole("button", {
      name: "Reviews",
      expanded: false,
    });
    await user.click(reviews);
    rerender(<NavRail {...railProps({ activePage: "tasks" })} />);
    expect(
      screen.getByRole("button", { name: "Workflow designer" }),
    ).toBeVisible();

    // Closing a section by hand does not stop a later visit from opening it.
    await user.click(reviews);
    expect(
      screen.queryByRole("button", { name: "Workflow designer" }),
    ).toBeNull();
    rerender(<NavRail {...railProps({ activePage: "history" })} />);
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Review history" }),
      ).toBeVisible(),
    );
  });

  it("temporarily follows the tutorial without changing saved section preferences", () => {
    const key = "pipeline.ui.navRailSections";
    localStorage.setItem(key, JSON.stringify({ reviews: false }));
    const props = railProps();
    const { rerender } = render(<NavRail {...props} />);
    expect(
      screen.queryByRole("button", { name: "Workflow designer" }),
    ).toBeNull();
    rerender(<NavRail {...props} activePage="main" transientNavigation />);
    expect(
      screen.getByRole("button", { name: "Workflow designer" }),
    ).toBeVisible();
    expect(JSON.parse(localStorage.getItem(key)!)).toEqual({ reviews: false });
    rerender(<NavRail {...props} />);
    expect(
      screen.queryByRole("button", { name: "Workflow designer" }),
    ).toBeNull();
    expect(JSON.parse(localStorage.getItem(key)!)).toEqual({ reviews: false });
  });

  it("opens recent projects directly and identifies unavailable folders", async () => {
    const user = userEvent.setup();
    const onOpenProject = vi.fn();
    renderRail({
      onOpenProject,
      recentProjects: [
        {
          id: "monetary",
          name: "Monetary policy",
          root: "/papers/monetary",
          missingRootAt: null,
          updatedAt: "2026-09-08",
        },
        {
          id: "trade",
          name: "Trade paper",
          root: "/papers/trade",
          missingRootAt: "2026-09-08",
          updatedAt: "2026-09-07",
        },
      ],
    });

    await expand(user, "Projects");
    // Pages first, then the projects themselves under their own caption.
    const projects = within(screen.getByRole("group", { name: "Projects" }));
    const recent = within(projects.getByRole("group", { name: "Recent" }));
    expect(
      recent.getAllByRole("button").map((button) => button.textContent),
    ).toEqual(["Monetary policy", "Trade paper"]);
    expect(recent.queryByRole("button", { name: "All projects" })).toBeNull();
    await user.click(recent.getByRole("button", { name: "Monetary policy" }));
    expect(onOpenProject).toHaveBeenCalledWith("monetary");
    // The badge names the problem; the row repeats nothing in a tooltip.
    expect(
      screen.getByRole("button", { name: /Trade paper/ }),
    ).not.toHaveAttribute("title");
    expect(screen.getByLabelText("Folder unavailable")).toBeVisible();
  });

  it("shows project activity and attention on the Projects row", () => {
    renderRail({ activePage: "project-index", workspaceActive: true });
    const projects = screen.getByRole("button", { name: /^Projects/ });
    expect(projects).toHaveAttribute("data-active", "true");
    expect(projects).not.toHaveAttribute("aria-current");
    expect(
      screen.getByRole("button", { name: "All projects" }),
    ).toHaveAttribute("aria-current", "page");
    expect(screen.getByLabelText("running")).toBeVisible();

    renderRail({ workspaceAttention: true });
    expect(screen.getByLabelText("needs attention")).toBeVisible();
  });

  it("marks the row each review page belongs to", () => {
    for (const [page, row] of [
      ["gallery", "Workflow designer"],
      ["pipeline", "Workflow designer"],
      ["batch", "Batch reviews"],
      ["projects", "Review history"],
      ["history", "Review history"],
    ] as const) {
      const { unmount } = render(
        <NavRail {...railProps({ activePage: page })} />,
      );
      const reviews = within(screen.getByRole("group", { name: "Reviews" }));
      expect(
        reviews
          .getAllByRole("button")
          .filter((button) => button.getAttribute("aria-current") === "page")
          .map((button) => button.textContent),
      ).toEqual([row]);
      unmount();
    }
  });

  it("lists every queued, running, and finished review in Activity", async () => {
    const user = userEvent.setup();
    const onOpenRun = vi.fn();
    const onCancelRun = vi.fn();
    const onDismissRuns = vi.fn();
    const finishedAt = Date.now() - 30_000;
    const runs = [
      run("finished", "done", { finishedAt }),
      run("waiting", "queued"),
      run("active", "running"),
      run("broken", "failed", { error: "provider exploded", finishedAt }),
    ];
    renderRail({
      activePage: "main",
      runs,
      runLimit: 1,
      activeRunKey: "active",
      unseenRuns: new Set(["finished"]),
      onOpenRun,
      onCancelRun,
      onDismissRuns,
    });

    const activity = screen.getByRole("button", { name: /^Activity/ });
    // The row names the most pressing state; its name lists them all.
    expect(activity).toHaveTextContent(/^Activity1 running$/);
    expect(activity).toHaveAccessibleName(
      "Activity: 1 running · 1 queued · 1 update",
    );
    expect(activity).not.toHaveAttribute("aria-current");
    await user.click(activity);
    expect(screen.getByRole("status")).toHaveTextContent(
      "1 of 1 running · 1 queued",
    );
    const list = within(
      screen.getByRole("list", {
        name: "Reviews in progress and recently finished",
      }),
    );
    const rows = list.getAllByRole("listitem");
    // Running first, then queued, then finished.
    expect(rows.map((row) => row.textContent)).toEqual([
      expect.stringMatching(
        /^active\.pdfRunning · Independent reviewers · 2:0\d/,
      ),
      "waiting.pdfQueued · next",
      expect.stringMatching(
        /^finished\.pdfFinished · just now · not opened yet/,
      ),
      "broken.pdfFailed",
    ]);
    expect(list.getByRole("button", { name: /^active\.pdf/ })).toHaveAttribute(
      "aria-current",
      "page",
    );

    await user.click(
      list.getByRole("button", { name: "Stop review of active.pdf" }),
    );
    expect(onCancelRun).toHaveBeenCalledWith(runs[2]);
    await user.click(
      list.getByRole("button", { name: "Remove waiting.pdf from the queue" }),
    );
    expect(onCancelRun).toHaveBeenCalledWith(runs[1]);
    await user.click(list.getByRole("button", { name: "Dismiss broken.pdf" }));
    expect(onDismissRuns).toHaveBeenCalledWith("broken");
    await user.click(
      screen.getByRole("button", { name: "Clear finished (2)" }),
    );
    expect(onDismissRuns).toHaveBeenLastCalledWith(undefined);

    await user.click(list.getByRole("button", { name: /^finished\.pdf/ }));
    expect(onOpenRun).toHaveBeenCalledWith("finished");
    expect(screen.queryByRole("dialog", { name: "Activity" })).toBeNull();
  });

  it("collects conversation and automation attention in Activity", async () => {
    const user = userEvent.setup();
    const onOpenConversations = vi.fn();
    const onOpenAutomations = vi.fn();
    const onActivity = vi.fn();
    renderRail({
      workspaceAttention: true,
      tasksAttention: true,
      onOpenConversations,
      onOpenAutomations,
      onActivity,
    });
    const open = () =>
      user.click(screen.getByRole("button", { name: /^Activity/ }));

    await open();
    await user.click(
      screen.getByRole("button", { name: /conversation needs your approval/ }),
    );
    expect(onOpenConversations).toHaveBeenCalledOnce();
    await open();
    await user.click(
      screen.getByRole("button", { name: /automation has an update/ }),
    );
    expect(onOpenAutomations).toHaveBeenCalledOnce();
    await open();
    await user.click(screen.getByRole("button", { name: "All activity" }));
    expect(onActivity).toHaveBeenCalledOnce();
  });

  it("says so when nothing is running", async () => {
    const user = userEvent.setup();
    renderRail({ onOpenRun: vi.fn() });
    await user.click(screen.getByRole("button", { name: "Activity" }));
    expect(screen.getByText("Nothing is running.")).toBeVisible();
    expect(
      screen.queryByRole("list", { name: /Reviews in progress/ }),
    ).toBeNull();
  });

  it.each([
    { dependenciesLoading: true, expected: "Checking tools" },
    { dependenciesError: "Offline", expected: "Check failed" },
  ])(
    "doesn't claim tools are ready during $expected",
    ({ expected, ...props }) => {
      renderRail({ collapsed: true, dependenciesReady: true, ...props });
      expect(screen.getByRole("button", { name: expected })).toBeVisible();
      expect(screen.queryByRole("button", { name: "Tools ready" })).toBeNull();
    },
  );

  it("names the tool check state in words in the footer row", async () => {
    const user = userEvent.setup();
    const props = renderRail({ dependenciesReady: false });

    const pill = screen.getByRole("button", { name: "Setup needed" });
    expect(pill).toHaveTextContent("Setup needed");
    expect(pill).toHaveAttribute("data-tone", "attention");
    await user.click(pill);
    expect(props.onDependencies).toHaveBeenCalledOnce();
    // Settings and Help share the row as icon buttons.
    const row = pill.closest(".nav-preferences")!;
    expect(
      within(row as HTMLElement)
        .getAllByRole("button")
        .map(
          (button) => button.getAttribute("aria-label") ?? button.textContent,
        ),
    ).toEqual(["Settings", "Help", "Setup needed"]);
  });

  it("shows a row's full name as a tooltip only when the name is cut off", () => {
    renderRail({ activePage: "history" });
    const row = screen.getByRole("button", { name: "Review history" });
    const label = row.querySelector(".nav-row-label")!;
    fireEvent.pointerEnter(row);
    expect(row).not.toHaveAttribute("title");
    Object.defineProperty(label, "scrollWidth", { value: 200 });
    Object.defineProperty(label, "clientWidth", { value: 100 });
    fireEvent.pointerEnter(row);
    expect(row).toHaveAttribute("title", "Review history");
  });

  it("exposes an adjustable primary-navigation divider", async () => {
    const user = userEvent.setup();
    const props = renderRail();
    const divider = screen.getByRole("separator", {
      name: "Resize primary navigation",
    });

    expect(divider).toHaveAttribute("aria-valuenow", "216");
    await user.click(divider);
    await user.keyboard("{ArrowRight}");
    expect(props.onResize).toHaveBeenCalledWith(224);
  });

  it("keeps every destination as an icon, with sections in a flyout", async () => {
    const user = userEvent.setup();
    const props = renderRail({ collapsed: true, tasksAttention: true });

    await user.click(screen.getByRole("button", { name: "Home" }));
    expect(props.onNavigate).toHaveBeenCalledWith("home");
    expect(screen.getByLabelText("Automation update")).toBeVisible();

    await user.click(screen.getByRole("button", { name: "Reviews" }));
    const flyout = within(screen.getByRole("dialog", { name: "Reviews" }));
    expect(flyout.queryByRole("button", { name: "Open" })).toBeNull();
    expect(
      flyout.getAllByRole("button").map((button) => button.textContent),
    ).toEqual(["Review history", "Workflow designer"]);
    expect(props.onNavigate).toHaveBeenCalledOnce();
    await user.click(flyout.getByRole("button", { name: "Review history" }));
    expect(props.onNavigate).toHaveBeenCalledWith("history");
    expect(screen.queryByRole("dialog", { name: "Reviews" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Reviews" }));
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: "Reviews" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Reviews" }));
    await user.click(document.body);
    expect(screen.queryByRole("dialog", { name: "Reviews" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Automations" }));
    const automations = within(
      screen.getByRole("dialog", { name: "Automations" }),
    );
    expect(automationList).toHaveBeenCalledWith("active");
    expect(
      automations.getAllByRole("button").map((button) => button.textContent),
    ).toEqual(["All automations", "Schedules"]);
    await user.click(
      automations.getByRole("button", { name: "All automations" }),
    );
    expect(props.onNavigate).toHaveBeenLastCalledWith("tasks");
    expect(screen.queryByRole("dialog", { name: "Automations" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Projects" }));
    const projects = within(screen.getByRole("dialog", { name: "Projects" }));
    await user.click(projects.getByRole("button", { name: "All projects" }));
    expect(props.onNavigate).toHaveBeenLastCalledWith("project-index");
    expect(screen.queryByRole("dialog", { name: "Projects" })).toBeNull();

    expect(
      screen.queryByRole("separator", { name: "Resize primary navigation" }),
    ).toBeNull();
  });
});

function AutomationsReporter({ report }: { report: AutomationsRailReport }) {
  const setAutomations = useNavRailSlot()?.setAutomations;
  useLayoutEffect(() => {
    setAutomations?.(report);
  }, [setAutomations, report]);
  return null;
}

function ProjectReporter() {
  const setWorkspace = useNavRailSlot()?.setWorkspace;
  useLayoutEffect(() => {
    setWorkspace?.({
      projectId: "monetary",
      projectName: "Monetary policy",
      newConversation: vi.fn(),
      openView: vi.fn(),
    });
    return () => setWorkspace?.(null);
  }, [setWorkspace]);
  return null;
}

describe("Workspace navigation in the sidebar", () => {
  function Reporter({ projectId }: { projectId: string | null }) {
    const rail = useNavRailSlot();
    const setWorkspace = rail?.setWorkspace;
    useLayoutEffect(() => {
      setWorkspace?.({
        projectId,
        projectName: projectId ? "Monetary policy" : null,
        newConversation,
        openView: vi.fn(),
      });
      return () => setWorkspace?.(null);
    }, [setWorkspace]);
    return rail?.slot
      ? createPortal(<button type="button">Project tree</button>, rail.slot)
      : null;
  }
  const newConversation = vi.fn();
  const renderWorkspace = (projectId: string | null) =>
    render(
      <NavRailSlotProvider>
        <NavRail {...railProps({ activePage: "workspace" })} />
        <Reporter projectId={projectId} />
      </NavRailSlotProvider>,
    );

  it("places an open project under Projects and starts conversations there", async () => {
    const user = userEvent.setup();
    renderWorkspace("monetary");

    const projects = within(screen.getByRole("group", { name: "Projects" }));
    expect(
      projects.getByRole("button", { name: "All projects" }),
    ).toBeVisible();
    expect(
      await projects.findByRole("button", { name: "Project tree" }),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "New" }));
    await user.click(
      screen.getByRole("menuitem", { name: /In Monetary policy/ }),
    );
    expect(newConversation).toHaveBeenCalledOnce();
  });

  it("places an unfiled conversation under Projects", async () => {
    renderWorkspace(null);
    const conversations = within(
      screen.getByRole("group", { name: "Projects" }),
    );
    expect(
      await conversations.findByRole("button", { name: "Project tree" }),
    ).toBeVisible();
    expect(screen.queryByRole("group", { name: "Conversations" })).toBeNull();
  });
});

describe("Unfiled conversations in the sidebar", () => {
  beforeEach(() => {
    localStorage.clear();
    router.init({ page: "home" });
    router.setGuard(null);
    index.mockResolvedValue({ items: [unfiledRow], nextCursor: null });
  });

  it("appears under Projects only when some conversation has no project", async () => {
    index.mockResolvedValue({ items: [], nextCursor: null });
    const user = userEvent.setup();
    renderRail();
    await expand(user, "Projects");
    await waitFor(() => expect(index).toHaveBeenCalled());
    await act(async () => {
      await index.mock.results.at(-1)?.value;
    });
    expect(
      screen.queryByRole("button", { name: "Unfiled conversations" }),
    ).toBeNull();
  });

  it("opens their list on Projects and marks it there", async () => {
    const user = userEvent.setup();
    const props = railProps();
    const view = render(<NavRail {...props} />);
    await expand(user, "Projects");
    await user.click(
      await screen.findByRole("button", { name: "Unfiled conversations" }),
    );
    expect(router.route).toEqual({
      page: "project-index",
      conversations: "unfiled",
    });

    view.rerender(<NavRail {...props} activePage="project-index" />);
    expect(
      screen.getByRole("button", { name: "Unfiled conversations" }),
    ).toHaveAttribute("aria-current", "page");
    expect(
      screen.getByRole("button", { name: "All projects" }),
    ).not.toHaveAttribute("aria-current");
  });

  it("leaves the place out while the sidebar already lists them", async () => {
    function Report({ projectId }: { projectId: string | null }) {
      const setWorkspace = useNavRailSlot()?.setWorkspace;
      useLayoutEffect(() => {
        setWorkspace?.({
          projectId,
          projectName: projectId ? "Monetary policy" : null,
          newConversation: vi.fn(),
          openView: vi.fn(),
        });
      }, [setWorkspace, projectId]);
      return null;
    }
    const shell = (projectId: string | null) => (
      <NavRailSlotProvider>
        <NavRail {...railProps({ activePage: "workspace" })} />
        <Report projectId={projectId} />
      </NavRailSlotProvider>
    );
    const view = render(shell("monetary"));
    expect(
      await screen.findByRole("button", { name: "Unfiled conversations" }),
    ).toBeVisible();
    // An unfiled conversation is open, so its list is already in the sidebar.
    view.rerender(shell(null));
    expect(
      screen.queryByRole("button", { name: "Unfiled conversations" }),
    ).toBeNull();
  });
});
