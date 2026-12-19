import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { open } from "@tauri-apps/plugin-dialog";
import { expect, it, vi } from "vitest";
import useRecentProjects from "../hooks/useRecentProjects";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import HomePage from "./HomePage";
import type { PickUpEntry } from "../lib/homePickUp";

vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

function renderHome(overrides: Partial<Parameters<typeof HomePage>[0]> = {}) {
  const props: Parameters<typeof HomePage>[0] = {
    projects: [],
    projectsLoading: false,
    onNewProject: vi.fn(),
    onOpenProject: vi.fn(),
    onNewReview: vi.fn(),
    onNavigate: vi.fn(),
    ...overrides,
  };
  render(<HomePage {...props} />);
  return props;
}

const running: PickUpEntry = {
  id: "run:a",
  title: "Minimum wage draft v7",
  detail: "Reviewing",
  live: "running",
  at: null,
  warning: false,
  target: { kind: "run", key: "a" },
};
const conversation: PickUpEntry = {
  id: "conversation:c",
  title: "Interpreting the county-pair estimates",
  detail: "Minimum wage revision",
  live: null,
  at: new Date(Date.now() - 2 * 3_600_000).toISOString(),
  warning: false,
  target: { kind: "conversation", sessionId: "c" },
};

it("starts a conversation, a review, a project, or an automation from four parallel cards", async () => {
  const user = userEvent.setup();
  const onNewConversation = vi.fn();
  const onNewAutomation = vi.fn();
  const props = renderHome({ onNewConversation, onNewAutomation });

  expect(screen.getByRole("heading", { level: 1, name: "Home" })).toBeVisible();
  const start = screen.getByRole("region", {
    name: "What would you like to do?",
  });
  expect(
    within(start)
      .getAllByRole("button")
      .map((card) => card.querySelector(".home-action-title")?.textContent),
  ).toEqual([
    "Start a conversation",
    "Review a document",
    "Open a project",
    "Automate work",
  ]);
  await user.click(
    screen.getByRole("button", { name: /^Start a conversation/ }),
  );
  await user.click(screen.getByRole("button", { name: /^Review a document/ }));
  await user.click(screen.getByRole("button", { name: /^Open a project/ }));
  await user.click(screen.getByRole("button", { name: /^Automate work/ }));

  expect(onNewConversation).toHaveBeenCalledOnce();
  expect(props.onNewReview).toHaveBeenCalledOnce();
  expect(props.onNavigate).toHaveBeenCalledWith("project-index");
  expect(onNewAutomation).toHaveBeenCalledOnce();
  expect(
    screen.queryByText("workbench", { exact: false }),
  ).not.toBeInTheDocument();
});

it("opens Automations from Automate work when no starting points are offered", async () => {
  const props = renderHome();
  await userEvent.click(screen.getByRole("button", { name: /^Automate work/ }));
  expect(props.onNavigate).toHaveBeenCalledWith("tasks");
});

it("leads with Pick up for a returning researcher and folds the cards to one row", () => {
  renderHome({ pickUp: [conversation], onSetUp: vi.fn() });
  const regions = screen
    .getAllByRole("region")
    .map((region) => region.getAttribute("aria-labelledby"));
  expect(regions.slice(0, 2)).toEqual(["pick-up-heading", "start-heading"]);
  expect(
    screen
      .getByRole("button", { name: /^Review a document/ })
      .closest(".home-actions"),
  ).toHaveClass("home-actions--compact");
  // A returning researcher does not see first-visit onboarding.
  expect(screen.queryByText("New to Pipeline?")).toBeNull();
});

it("promotes setup to the top while tools are missing", async () => {
  const onSetUp = vi.fn();
  renderHome({ setupNeeded: true, onSetUp, onExampleReview: vi.fn() });
  expect(screen.getByText("Finish setting up Pipeline.")).toBeVisible();
  const setUp = screen.getAllByRole("button", { name: "Set up Pipeline" });
  expect(setUp).toHaveLength(1);
  await userEvent.click(setUp[0]);
  expect(onSetUp).toHaveBeenCalledOnce();
  expect(screen.getByText("New to Pipeline?")).toBeVisible();
});

it("keeps onboarding away once projects or saved reviews exist", () => {
  renderHome({ onSetUp: vi.fn(), hasSavedReviews: true });
  expect(screen.queryByText("New to Pipeline?")).toBeNull();
});

it("shows recent projects and opens project creation", async () => {
  const user = userEvent.setup();
  const props = renderHome({
    projects: [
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

  const recent = screen.getByRole("region", { name: "Recent projects" });
  await user.click(
    within(recent).getByRole("button", { name: /Monetary policy/ }),
  );
  await user.click(screen.getByRole("button", { name: "New project" }));

  expect(props.onOpenProject).toHaveBeenCalledWith("monetary");
  expect(props.onNewProject).toHaveBeenCalledOnce();
  // Home names projects only; their folders are listed on Projects.
  expect(within(recent).queryByText("monetary")).not.toBeInTheDocument();
  expect(within(recent).getByText("Folder unavailable")).toBeVisible();
});

it("explains projects when there are none yet", () => {
  renderHome();
  expect(screen.getByText(/No projects yet\. A project keeps/)).toBeVisible();
  renderHome({ projectsLoading: true });
  expect(
    screen.getByRole("status", { name: "Loading projects…" }),
  ).toBeVisible();
});

it("lists live work first under Pick up where you left off and opens it", async () => {
  const user = userEvent.setup();
  const onPickUp = vi.fn();
  renderHome({ pickUp: [running, conversation], onPickUp });

  const section = screen.getByRole("region", {
    name: "Pick up where you left off",
  });
  const rows = within(section).getAllByRole("button");
  expect(rows.map((row) => row.textContent)).toEqual([
    "Minimum wage draft v7 Reviewing Running",
    "Interpreting the county-pair estimates Minimum wage revision 2h ago",
  ]);
  expect(rows[0]).toHaveAttribute("data-review-tour", "resume-review");
  expect(rows[1]).not.toHaveAttribute("data-review-tour");

  await user.click(rows[1]);
  expect(onPickUp).toHaveBeenCalledWith(conversation);
});

it("hides Pick up where you left off when there is nothing to resume", () => {
  renderHome();
  expect(
    screen.queryByRole("region", { name: "Pick up where you left off" }),
  ).not.toBeInTheDocument();
});

it("offers setup and examples on one quiet line", async () => {
  const user = userEvent.setup();
  const onSetUp = vi.fn();
  const onExampleReview = vi.fn();
  const onExampleProject = vi.fn();
  renderHome({ onSetUp, onExampleReview, onExampleProject });

  expect(screen.getByText("New to Pipeline?")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Set up Pipeline" }));
  await user.click(
    screen.getByRole("button", { name: "See an example review" }),
  );
  await user.click(
    screen.getByRole("button", { name: "Explore an example project" }),
  );
  expect(onSetUp).toHaveBeenCalledOnce();
  expect(onExampleReview).toHaveBeenCalledOnce();
  expect(onExampleProject).toHaveBeenCalledOnce();
});

it("loads an existing project on retry without first showing empty onboarding", async () => {
  const project = {
    id: "trade",
    name: "Trade estimates",
    updatedAt: "2026-12-10",
    archivedAt: null,
    createdAt: "2026-12-01",
    revision: 1,
    settingsRevision: 0,
    missingRootAt: null,
    root: null,
    rootIdentity: null,
  };
  const list = vi
    .spyOn(workspaceClient, "listWorkspaces")
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValue({ sequence: 1, workspaces: [project] });
  function Home() {
    const { recentProjects, ...status } = useRecentProjects("home");
    return (
      <HomePage
        projects={recentProjects}
        {...status}
        onNewProject={vi.fn()}
        onOpenProject={vi.fn()}
        onNewReview={vi.fn()}
        onNavigate={vi.fn()}
      />
    );
  }
  try {
    render(<Home />);
    expect(
      await screen.findByText(/Couldn’t load recent projects/),
    ).toBeVisible();
    expect(screen.queryByText(/No projects yet/)).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText("Trade estimates")).toBeVisible();
    expect(screen.queryByText(/Couldn’t load recent projects/)).toBeNull();
    expect(list).toHaveBeenCalledTimes(2);
  } finally {
    list.mockRestore();
  }
});

it("groups Open folder with New project and shows its error below the row", async () => {
  vi.mocked(open).mockRejectedValueOnce(new Error("The folder picker closed"));
  renderHome({ onOpenFolder: vi.fn() });
  const heading = screen.getByRole("heading", { name: "Recent projects" });
  const row = heading.parentElement!;
  const openFolder = screen.getByRole("button", { name: "Open folder" });
  const newProject = screen.getByRole("button", { name: "New project" });
  expect(openFolder.parentElement).toBe(newProject.parentElement);
  expect(openFolder.parentElement).toHaveClass("home-label-actions");
  expect(openFolder.parentElement!.parentElement).toBe(row);
  for (const action of [openFolder, newProject])
    expect(action).toHaveClass("ui-button", "ui-button--sm", "home-button");

  await userEvent.click(openFolder);
  const error = await screen.findByRole("alert");
  expect(error).toHaveTextContent("The folder picker closed");
  expect(row).not.toContainElement(error);
});
