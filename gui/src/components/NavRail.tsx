import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import useConversationIndex from "../hooks/useConversationIndex";
import { router, type AppPage } from "../lib/router";
import Badge from "../ui/Badge";
import EmptyState from "../ui/EmptyState";
import IconButton from "../ui/IconButton";
import Skeleton from "../ui/Skeleton";
import Tooltip from "../ui/Tooltip";
import { Icon } from "../ui/icons";
import { withShortcut } from "./app/shortcuts";
import ActivityTray, { type ActivityTrayProps } from "./nav-rail/ActivityTray";
import NavFlyout from "./nav-rail/NavFlyout";
import { NavChild, NavGroup, NavIcon, NavRow } from "./nav-rail/NavRows";
import NewMenu from "./nav-rail/NewMenu";
import { useNavRailSlot } from "./nav-rail/navRailSlot";
import useNavSections, { type NavSection } from "./nav-rail/useNavSections";
import "./nav-rail/NavRail.css";
import ResizeHandle from "./ResizeHandle";
import ProjectShortcuts from "./nav-rail/ProjectShortcuts";
import ProjectMenuItems, { projectRouteActions } from "./ProjectMenuItems";

export const NAV_RAIL_WIDTH = { default: 216, min: 208, max: 320 };

export type { AppPage };

export interface RecentProject {
  id: string;
  name: string;
  root: string | null;
  missingRootAt: string | null;
  updatedAt: string;
}

interface Props extends Partial<
  Omit<ActivityTrayProps, "current" | "activeRunKey">
> {
  activePage: AppPage;
  /** A tutorial can show its current location without changing saved nav choices. */
  transientNavigation?: boolean;
  /** A walkthrough can supply the production project navigation with sample records. */
  transientProjectNavigation?: ReactNode;
  /** A batch of reviews is running, so Reviews lists Batch reviews. */
  batchActive?: boolean;
  /** The review on screen. */
  activeRunKey?: string | null;
  /** New review's setup is the page on screen. */
  newReviewOpen?: boolean;
  dependenciesReady: boolean | null;
  dependenciesLoading: boolean;
  dependenciesError?: string | null;
  width: number;
  onResize: (width: number) => void;
  /** Folded to icons. */
  collapsed?: boolean;
  onNewRun: () => void;
  onNewConversation?: () => void;
  onNewProject?: () => void;
  onNewAutomation?: () => void;
  onSearch?: () => void;
  onNavigate: (page: AppPage) => void;
  recentProjects?: RecentProject[];
  recentProjectsLoading?: boolean;
  onOpenProject?: (projectId: string) => void;
  onDependencies: () => void;
}

const NO_RUNS: NonNullable<Props["runs"]> = [];
const NONE_UNSEEN: ReadonlySet<string> = new Set();

/** Sections whose rows open and close; Automations is a single row. */
type GroupSection = Exclude<NavSection, "automations">;

const pageSection = (page: AppPage): GroupSection | null => {
  if (page === "workspace" || page === "project-index") return "projects";
  if (
    ["main", "history", "batch", "pipeline", "gallery", "projects"].includes(
      page,
    )
  )
    return "reviews";
  return null;
};

export default function NavRail({
  activePage,
  transientNavigation = false,
  transientProjectNavigation,
  batchActive = false,
  runs = NO_RUNS,
  runLimit = 1,
  activeRunKey = null,
  newReviewOpen = false,
  unseenRuns = NONE_UNSEEN,
  onOpenRun,
  onCancelRun,
  onDismissRuns,
  onConfigureRuns,
  workspaceActive = false,
  workspaceTurns,
  workspaceAttention = false,
  tasksAttention = false,
  dependenciesReady,
  dependenciesLoading,
  dependenciesError,
  width,
  onResize,
  collapsed = false,
  onNewRun,
  onNewConversation,
  onNewProject,
  onNewAutomation,
  onSearch,
  onNavigate,
  recentProjects = [],
  recentProjectsLoading = false,
  onOpenProject,
  onDependencies,
  onOpenConversations,
  onOpenConversation,
  onOpenAutomations,
  onActivity,
}: Props) {
  const asideRef = useRef<HTMLElement>(null);
  const previousLayout = useRef({ collapsed, width });
  const motion = useRef<Animation | null>(null);
  useLayoutEffect(() => {
    const previous = previousLayout.current;
    previousLayout.current = { collapsed, width };
    const aside = asideRef.current;
    // Continue from the visible width when a second toggle interrupts the first.
    const from =
      motion.current?.playState === "running"
        ? aside?.getBoundingClientRect().width
        : previous.collapsed
          ? 56
          : previous.width;
    motion.current?.cancel();
    motion.current = null;
    if (
      !aside?.animate ||
      previous.collapsed === collapsed ||
      window.matchMedia?.("(prefers-reduced-motion: reduce)").matches
    )
      return;
    motion.current = aside.animate(
      [
        { width: `${from}px`, opacity: 0.7, clipPath: "inset(0 -4px 0 0)" },
        {
          width: `${collapsed ? 56 : width}px`,
          opacity: 1,
          clipPath: "inset(0 -4px 0 0)",
        },
      ],
      { duration: 180, easing: "cubic-bezier(0.2, 0, 0, 1)" },
    );
  }, [collapsed, width]);
  useEffect(() => () => motion.current?.cancel(), []);

  const rail = useNavRailSlot();
  const workspace = activePage === "workspace" ? rail?.workspace : null;
  const section = pageSection(activePage);
  const { isOpen, toggle } = useNavSections(section, transientNavigation);
  const [flyout, setFlyout] = useState<GroupSection | null>(null);
  const flyoutAnchors = {
    projects: useRef<HTMLButtonElement>(null),
    reviews: useRef<HTMLButtonElement>(null),
  };
  const dismissRef = rail?.dismissRef;
  useEffect(() => {
    if (!dismissRef) return;
    dismissRef.current = () => setFlyout(null);
    return () => {
      dismissRef.current = null;
    };
  }, [dismissRef]);
  useEffect(() => {
    if (!collapsed) setFlyout(null);
  }, [collapsed]);

  const reviewsRunning = runs.filter((run) => run.status === "running").length;
  const projectStatus =
    workspaceAttention || workspaceActive ? (
      <Badge
        kind={workspaceAttention ? "attention" : "running"}
        label={workspaceAttention ? "needs attention" : "running"}
      />
    ) : undefined;
  const reviewStatus = reviewsRunning > 0 && (
    <span className="nav-count" aria-label={`${reviewsRunning} running`}>
      <span aria-hidden="true" className="nav-spinner" />
    </span>
  );
  const automationStatus = tasksAttention ? (
    <Badge kind="attention" label="Automation update" />
  ) : undefined;
  const slot = <div ref={rail?.setSlot} className="nav-slot" />;

  const projectMenu = useContextMenu<RecentProject>();
  const menuProject = projectMenu.target;
  // Read when the menu renders, so Pin shows the current pins.
  const menuRoute = menuProject && projectRouteActions(menuProject.id);
  /** Every choice in a section leaves the icon rail's flyout. */
  const pick = (action?: () => void) => () => {
    setFlyout(null);
    action?.();
  };
  const recentProjectChildren =
    recentProjectsLoading && !recentProjects.length ? (
      <Skeleton
        label="Loading recent projects"
        lines={2}
        className="px-2 py-1.5"
      />
    ) : recentProjects.length ? (
      <>
        {recentProjects.slice(0, 3).map((project) => (
          <div
            key={project.id}
            onContextMenu={projectMenu.onContextMenu(project)}
          >
            <NavChild
              label={project.name}
              onClick={pick(() => onOpenProject?.(project.id))}
              suffix={
                project.missingRootAt ? (
                  <Badge kind="attention" label="Folder unavailable" />
                ) : undefined
              }
            />
          </div>
        ))}
        {menuProject && (
          <ContextMenu
            menu={projectMenu}
            label={`Actions for ${menuProject.name}`}
          >
            <ProjectMenuItems
              actions={{
                open:
                  onOpenProject && pick(() => onOpenProject(menuProject.id)),
                goTo: (destination) => {
                  setFlyout(null);
                  menuRoute?.goTo(destination);
                },
                pin: menuRoute?.pin,
                rename: menuRoute && pick(menuRoute.rename),
                settings: menuRoute && pick(menuRoute.settings),
                root: menuProject.root,
              }}
            />
          </ContextMenu>
        )}
      </>
    ) : (
      <div className="px-1">
        <EmptyState compact title="No projects yet." />
      </div>
    );
  // Conversations with no project have their own place under Projects, unless
  // one is open and the sidebar already lists them. Whether there are any is
  // asked only while Projects is open, and never during a tutorial.
  const route = useSyncExternalStore(
    router.subscribe,
    router.getSnapshot,
  ).route;
  const unfiledOpen =
    activePage === "project-index" &&
    route.page === "project-index" &&
    route.conversations === "unfiled";
  const anyUnfiled =
    useConversationIndex({
      enabled:
        !transientNavigation &&
        (collapsed ? flyout === "projects" : isOpen("projects")),
      unfiled: true,
      limit: 1,
    }).conversations.length > 0;
  const showUnfiled =
    anyUnfiled &&
    !transientProjectNavigation &&
    !(workspace && !workspace.projectId);
  const projectChildren = (
    <>
      <NavChild
        label="All projects"
        current={activePage === "project-index" && !unfiledOpen}
        onClick={pick(() => onNavigate("project-index"))}
      />
      {showUnfiled && (
        <NavChild
          label="Unfiled conversations"
          current={unfiledOpen}
          onClick={pick(
            () =>
              void router.navigate({
                page: "project-index",
                conversations: "unfiled",
              }),
          )}
        />
      )}
      {transientProjectNavigation ?? (workspace ? slot : recentProjectChildren)}
    </>
  );
  // Every row is a place, with one exception the researcher asked for: New
  // review leads Reviews, because it opens the setup page and marks it while
  // it is open. Other creation actions, such as New automation, stay in the
  // New menu, Home, and the pages' own main actions.
  const reviewChildren = (
    <>
      <NavChild
        label="New review"
        current={activePage === "main" && newReviewOpen}
        onClick={pick(onNewRun)}
      />
      <NavChild
        label="Review history"
        current={activePage === "history"}
        onClick={pick(() => onNavigate("history"))}
      />
      {(batchActive || activePage === "batch") && (
        <NavChild
          label="Batch reviews"
          current={activePage === "batch"}
          onClick={pick(() => onNavigate("batch"))}
        />
      )}
      <NavChild
        label="Collections"
        current={activePage === "projects"}
        onClick={pick(() => onNavigate("projects"))}
      />
      <NavChild
        label="Designer"
        current={activePage === "pipeline" || activePage === "gallery"}
        onClick={pick(() => onNavigate("pipeline"))}
      />
    </>
  );
  const newAutomation = onNewAutomation ?? (() => onNavigate("tasks"));
  const sections: Record<
    GroupSection,
    {
      label: string;
      icon: "assistant" | "project" | "review" | "tasks";
      suffix?: ReactNode;
      children: ReactNode;
    }
  > = {
    projects: {
      label: "Projects",
      icon: "project",
      suffix: projectStatus,
      children: projectChildren,
    },
    // The same name in every context: a project's own Reviews sits under the
    // project switcher, so this one needs no other label.
    reviews: {
      label: "Reviews",
      icon: "review",
      suffix: reviewStatus,
      children: reviewChildren,
    },
  };
  const group = (id: GroupSection) => {
    const entry = sections[id];
    return (
      <NavGroup
        icon={entry.icon}
        label={entry.label}
        active={section === id}
        open={isOpen(id)}
        onToggle={() => toggle(id)}
        suffix={entry.suffix}
      >
        {entry.children}
      </NavGroup>
    );
  };
  const groupIcon = (id: GroupSection) => {
    const entry = sections[id];
    return (
      <NavIcon
        ref={flyoutAnchors[id]}
        icon={entry.icon}
        label={entry.label}
        active={section === id}
        aria-expanded={flyout === id}
        onClick={() => setFlyout((open) => (open === id ? null : id))}
      >
        {entry.suffix && (
          <span className="nav-icon-mark">
            {id === "reviews" ? (
              <Badge kind="running" label={`${reviewsRunning} running`} />
            ) : (
              entry.suffix
            )}
          </span>
        )}
      </NavIcon>
    );
  };
  const flyoutEntry = flyout ? sections[flyout] : null;
  const newMenu = (
    <NewMenu
      compact={collapsed}
      projectName={workspace?.projectName}
      onNewConversation={
        workspace?.newConversation ?? (() => onNewConversation?.())
      }
      onNewReview={onNewRun}
      onNewProject={() => onNewProject?.()}
      onNewAutomation={newAutomation}
    />
  );
  const activity = (
    <ActivityTray
      compact={collapsed}
      runs={runs}
      runLimit={runLimit}
      activeRunKey={activePage === "main" ? activeRunKey : null}
      unseenRuns={unseenRuns}
      workspaceActive={workspaceActive}
      workspaceTurns={workspaceTurns}
      workspaceAttention={workspaceAttention}
      tasksAttention={tasksAttention}
      onOpenRun={onOpenRun}
      onCancelRun={onCancelRun}
      onDismissRuns={onDismissRuns}
      onConfigureRuns={onConfigureRuns}
      onOpenConversations={onOpenConversations}
      onOpenConversation={onOpenConversation}
      onOpenAutomations={onOpenAutomations ?? (() => onNavigate("tasks"))}
      onActivity={onActivity}
    />
  );
  const needsSetup =
    !dependenciesLoading && (Boolean(dependenciesError) || !dependenciesReady);
  const systemLabel = dependenciesLoading
    ? "Checking system"
    : dependenciesError
      ? "Check failed"
      : dependenciesReady
        ? "System ready"
        : "Setup needed";
  const systemKind = dependenciesLoading
    ? "idle"
    : dependenciesError
      ? "error"
      : dependenciesReady
        ? "ok"
        : "attention";
  // The expanded footer names the state in words; the icon rail keeps a dot
  // whose name and tooltip say the same.
  const systemPill = (
    <Tooltip label="See what Pipeline needs">
      <button
        type="button"
        className="nav-status-pill"
        data-tone={needsSetup ? systemKind : undefined}
        onClick={onDependencies}
      >
        <Badge kind={systemKind} label="" />
        <span className="truncate">{systemLabel}</span>
      </button>
    </Tooltip>
  );
  const systemDot = (
    <Tooltip label={systemLabel}>
      <button
        type="button"
        className="nav-status"
        aria-label={systemLabel}
        onClick={onDependencies}
      >
        <Badge kind={systemKind} label="" />
      </button>
    </Tooltip>
  );

  if (collapsed)
    return (
      <aside
        ref={asideRef}
        style={{ width: 56 }}
        className="relative flex shrink-0 flex-col items-center border-r border-line bg-sunken px-2 pb-2.5 pt-2 [color-scheme:light] dark:[color-scheme:dark]"
      >
        <nav
          aria-label="Primary"
          className="flex min-h-0 flex-1 flex-col items-center gap-0.5 overflow-y-auto overflow-x-hidden"
        >
          {newMenu}
          {onSearch && (
            <NavIcon
              icon="search"
              label="Search"
              tooltip={withShortcut("Search", "search")}
              onClick={onSearch}
            />
          )}
          <span className="h-1.5" />
          <NavIcon
            icon="home"
            label="Home"
            data-review-tour="sidebar-home"
            current={activePage === "home"}
            onClick={() => onNavigate("home")}
          />
          <NavIcon
            icon="grid"
            label="Dashboard"
            current={activePage === "dashboard"}
            active={activePage === "activity"}
            onClick={() => onNavigate("dashboard")}
          />
          {groupIcon("projects")}
          {workspace?.projectId && <ProjectShortcuts workspace={workspace} />}
          {groupIcon("reviews")}
          <NavIcon
            icon="tasks"
            label="Automations"
            current={activePage === "tasks"}
            onClick={() => onNavigate("tasks")}
          >
            {automationStatus && (
              <span className="nav-icon-mark">{automationStatus}</span>
            )}
          </NavIcon>
        </nav>
        <div className="flex shrink-0 flex-col items-center gap-0.5 border-t border-line pt-2">
          {activity}
          <NavIcon
            icon="settings"
            label="Settings"
            tooltip={withShortcut("Settings", "settings")}
            current={activePage === "settings"}
            onClick={() => onNavigate("settings")}
          />
          <NavIcon
            icon="help"
            label="Help"
            current={activePage === "help"}
            onClick={() => onNavigate("help")}
          />
          {systemDot}
        </div>
        {flyout && flyoutEntry && (
          <NavFlyout
            label={flyoutEntry.label}
            anchorRef={flyoutAnchors[flyout]}
            onClose={() => setFlyout(null)}
          >
            {flyoutEntry.children}
          </NavFlyout>
        )}
      </aside>
    );

  return (
    <aside
      ref={asideRef}
      style={{ width }}
      className="relative flex shrink-0 flex-col border-r border-line bg-sunken px-2.5 pb-2.5 [color-scheme:light] dark:[color-scheme:dark]"
    >
      <div className="mb-3 mt-2.5 flex shrink-0 gap-1.5">
        {newMenu}
        {onSearch && (
          <IconButton
            label="Search"
            tooltip={withShortcut("Search", "search")}
            tooltipSide="bottom"
            className="nav-search"
            onClick={onSearch}
          >
            <Icon name="search" className="h-[17px] w-[17px]" />
          </IconButton>
        )}
      </div>

      <nav
        aria-label="Primary"
        className="-mx-1 min-h-0 flex-1 space-y-0.5 overflow-y-auto px-1 [scrollbar-width:thin]"
      >
        <NavRow
          icon="home"
          label="Home"
          data-review-tour="sidebar-home"
          current={activePage === "home"}
          onClick={() => onNavigate("home")}
        />
        <NavRow
          icon="grid"
          label="Dashboard"
          current={activePage === "dashboard"}
          active={activePage === "activity"}
          onClick={() => onNavigate("dashboard")}
        />
        {group("projects")}
        {group("reviews")}
        <NavRow
          icon="tasks"
          label="Automations"
          current={activePage === "tasks"}
          onClick={() => onNavigate("tasks")}
          suffix={automationStatus}
        />
      </nav>

      <div className="mt-2 shrink-0 space-y-1 border-t border-line pt-2">
        {activity}
        {/* One row: Settings and Help as icon buttons, then the system state
            in words. */}
        <div className="nav-preferences">
          <IconButton
            label="Settings"
            tooltip={withShortcut("Settings", "settings")}
            aria-current={activePage === "settings" ? "page" : undefined}
            className="nav-icon"
            onClick={() => onNavigate("settings")}
          >
            <Icon name="settings" />
          </IconButton>
          <IconButton
            label="Help"
            aria-current={activePage === "help" ? "page" : undefined}
            className="nav-icon"
            onClick={() => onNavigate("help")}
          >
            <Icon name="help" />
          </IconButton>
          {systemPill}
        </div>
      </div>
      <ResizeHandle
        currentWidth={width}
        defaultWidth={NAV_RAIL_WIDTH.default}
        label="Resize primary navigation"
        min={NAV_RAIL_WIDTH.min}
        max={NAV_RAIL_WIDTH.max}
        onResize={onResize}
      />
    </aside>
  );
}
