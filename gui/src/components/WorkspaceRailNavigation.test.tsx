import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ComponentProps } from "react";
import { expect, it, vi } from "vitest";
import WorkspaceRailNavigation from "./WorkspaceRailNavigation";
import type {
  WorkbenchSession,
  Workspace,
} from "../lib/workbench/sessionTypes";

const project = (id: string, name: string, extra: Partial<Workspace> = {}) =>
  ({
    id,
    name,
    root: `/papers/${id}`,
    archivedAt: null,
    ...extra,
  }) as Workspace;
const session = (id: string) =>
  ({ id, title: `Conversation ${id}`, archivedAt: null }) as WorkbenchSession;

function renderNavigation(
  overrides: Partial<ComponentProps<typeof WorkspaceRailNavigation>> = {},
) {
  const trade = project("trade", "Trade paper");
  const props: ComponentProps<typeof WorkspaceRailNavigation> = {
    project: trade,
    projects: [
      trade,
      project("wages", "Minimum wages"),
      project("old", "Old paper", { archivedAt: "2026-01-01" }),
    ],
    destination: "reviews",
    sessions: ["1", "2", "3", "4", "5"].map(session),
    sessionId: "1",
    chatOpen: false,
    background: null,
    disabled: false,
    onNavigate: vi.fn(),
    onSelectSession: vi.fn(),
    onCreateSession: vi.fn(),
    onSelectProject: vi.fn(),
    onNewProject: vi.fn(),
    onRenameProject: vi.fn(),
    onAllProjects: vi.fn(),
    conversationActions: () => ({
      onRename: vi.fn(),
      onGenerateTitle: vi.fn(),
      onMove: vi.fn(),
      onArchive: vi.fn(),
      onDelete: vi.fn(),
    }),
    ...overrides,
  };
  render(<WorkspaceRailNavigation {...props} />);
  return props;
}

it("shows the project's sections and opens the overview", async () => {
  const user = userEvent.setup();
  const props = renderNavigation();

  const sections = within(
    screen.getByRole("navigation", { name: "Project sections" }),
  );
  expect(
    sections.getByRole("button", { name: "Reviews · Trade paper" }),
  ).toHaveAttribute("aria-current", "page");
  await user.click(sections.getByRole("button", { name: "Overview" }));
  expect(props.onNavigate).toHaveBeenCalledWith("overview");
});

it("lists a project's recent conversations below its six sections", async () => {
  const user = userEvent.setup();
  const props = renderNavigation({ sessionId: "5" });
  const sections = within(
    screen.getByRole("navigation", { name: "Project sections" }),
  );
  expect(
    sections.getAllByRole("button").map((button) => button.textContent),
  ).toEqual(["Overview", "Documents", "Files", "Reviews", "Changes", "Notes"]);

  const list = within(
    screen.getByRole("navigation", { name: "Conversations" }),
  );
  // The three most recent, plus the open one beside the project view.
  expect(
    list
      .getAllByRole("button", { name: /^Conversation \d$/ })
      .map((button) => button.textContent),
  ).toEqual([
    "Conversation 1",
    "Conversation 2",
    "Conversation 3",
    "Conversation 5",
  ]);
  expect(list.getByRole("button", { name: "Conversation 5" })).toHaveAttribute(
    "aria-current",
    "true",
  );
  expect(
    sections.getByRole("button", { name: "Reviews · Trade paper" }),
  ).toHaveAttribute("aria-current", "page");

  await user.click(list.getByRole("button", { name: "Conversation 2" }));
  expect(props.onSelectSession).toHaveBeenCalledWith("2");
  await user.click(list.getByRole("button", { name: "All conversations · 5" }));
  expect(props.onNavigate).toHaveBeenCalledWith("conversations");
  await user.click(screen.getByRole("button", { name: "New conversation" }));
  expect(props.onCreateSession).toHaveBeenCalledOnce();
});

it("marks the conversation as the current page when it fills the page", () => {
  renderNavigation({ sessionId: "2", chatOpen: true });
  expect(
    screen.getByRole("button", { name: "Conversation 2" }),
  ).toHaveAttribute("aria-current", "page");
  for (const button of within(
    screen.getByRole("navigation", { name: "Project sections" }),
  ).getAllByRole("button"))
    expect(button).not.toHaveAttribute("aria-current");
});

it("marks Show all while the project's conversation list is open", () => {
  renderNavigation({ destination: "conversations", sessions: [session("1")] });
  expect(
    screen.getByRole("button", { name: "All conversations · 1" }),
  ).toHaveAttribute("aria-current", "page");
});

it("lists a few unfiled conversations, keeps the open one, and shows the rest on request", async () => {
  const user = userEvent.setup();
  const props = renderNavigation({
    project: null,
    sessionId: "5",
    chatOpen: true,
  });
  const list = within(
    screen.getByRole("navigation", { name: "Conversations" }),
  );

  expect(list.getByRole("button", { name: "Conversation 5" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  expect(list.queryByRole("button", { name: "Conversation 4" })).toBeNull();

  await user.click(list.getByRole("button", { name: "Show more · 5" }));
  await user.click(list.getByRole("button", { name: "Conversation 4" }));
  expect(props.onSelectSession).toHaveBeenCalledWith("4");
  await user.click(screen.getByRole("button", { name: "New conversation" }));
  expect(props.onCreateSession).toHaveBeenCalledOnce();
});

it("marks a conversation running elsewhere or waiting for approval", () => {
  renderNavigation({
    background: [
      { sessionId: "2", waiting: 1 },
      { sessionId: "5", waiting: 0 },
    ],
  });
  expect(
    within(
      screen.getByRole("button", { name: /^Conversation 2/ }),
    ).getByLabelText("Needs your approval"),
  ).toBeVisible();
  // One past the short list shows on Show all.
  expect(
    within(
      screen.getByRole("button", { name: /^All conversations/ }),
    ).getByLabelText("Responding"),
  ).toBeVisible();
});

it("switches between active projects and reaches every project", async () => {
  const user = userEvent.setup();
  const props = renderNavigation();
  const open = () =>
    user.click(
      screen.getByRole("button", { name: "Switch project: Trade paper" }),
    );

  await open();
  expect(screen.queryByRole("menuitemradio", { name: "Old paper" })).toBeNull();
  await user.click(
    screen.getByRole("menuitemradio", { name: "Minimum wages" }),
  );
  expect(props.onSelectProject).toHaveBeenCalledWith("wages");

  await open();
  await user.click(screen.getByRole("menuitem", { name: "Rename project…" }));
  expect(props.onRenameProject).toHaveBeenCalledWith("trade");

  await open();
  await user.click(screen.getByRole("menuitem", { name: "Project settings" }));
  expect(props.onNavigate).toHaveBeenCalledWith("project-settings");

  await open();
  await user.click(screen.getByRole("menuitem", { name: "All projects" }));
  expect(props.onAllProjects).toHaveBeenCalledOnce();

  await open();
  await user.click(screen.getByRole("menuitem", { name: "New project…" }));
  expect(props.onNewProject).toHaveBeenCalledOnce();
});

it("lists unfiled conversations without project controls", () => {
  renderNavigation({ project: null, sessions: [] });
  expect(screen.getByText("Unfiled conversations")).toBeVisible();
  expect(screen.getByText("No conversations yet.")).toBeVisible();
  expect(
    screen.queryByRole("navigation", { name: "Project sections" }),
  ).toBeNull();
  expect(screen.queryByRole("button", { name: /^Switch project/ })).toBeNull();
});

it("holds every control while an editor is busy", () => {
  renderNavigation({ disabled: true });
  for (const name of ["Switch project: Trade paper", "Reviews · Trade paper"])
    expect(screen.getByRole("button", { name })).toBeDisabled();
});

it("offers older conversations past the end of a long list", async () => {
  const user = userEvent.setup();
  const onLoadOlderSessions = vi.fn();
  renderNavigation({
    project: null,
    hasOlderSessions: true,
    onLoadOlderSessions,
  });

  expect(
    screen.queryByRole("button", { name: "Show older conversations" }),
  ).toBeNull();
  await user.click(screen.getByRole("button", { name: "Show more · 5+" }));
  await user.click(
    screen.getByRole("button", { name: "Show older conversations" }),
  );
  expect(onLoadOlderSessions).toHaveBeenCalledOnce();
});

it("hands the project switcher to the desk when the sidebar row scrolls away", () => {
  let change: (visible: number) => void;
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      constructor(
        callback: (entries: { intersectionRatio: number }[]) => void,
      ) {
        change = (intersectionRatio) => callback([{ intersectionRatio }]);
      }
      observe() {}
      disconnect() {}
    },
  );
  try {
    const onSwitcherVisible = vi.fn();
    renderNavigation({ onSwitcherVisible });
    const trigger = screen.getByRole("button", { name: /Switch project/ });
    expect(onSwitcherVisible).toHaveBeenLastCalledWith(true);
    act(() => change(0));
    expect(onSwitcherVisible).toHaveBeenLastCalledWith(false);
    expect(trigger.closest("[inert]")).toBeTruthy();
    act(() => change(1));
    expect(onSwitcherVisible).toHaveBeenLastCalledWith(true);
    expect(trigger.closest("[inert]")).toBeNull();
  } finally {
    vi.unstubAllGlobals();
  }
});
it("disambiguates same-name projects and searches folders with the keyboard", async () => {
  const user = userEvent.setup();
  const projects = [
    project("trade", "Trade paper"),
    project("unavailable", "Trade paper", { missingRootAt: "2026-01-01" }),
    ...Array.from({ length: 7 }, (_, i) => project(String(i), "Other " + i)),
  ];
  const props = renderNavigation({ projects });
  await user.click(screen.getByRole("button", { name: /Switch project/ }));
  expect(screen.getByText("/papers/trade")).toBeVisible();
  expect(screen.getByText(/Folder not found.*unavailable/)).toBeVisible();
  await user.type(
    screen.getByRole("searchbox", { name: "Search projects" }),
    "unavailable{ArrowDown}{Enter}",
  );
  expect(props.onSelectProject).toHaveBeenCalledWith("unavailable");
});
