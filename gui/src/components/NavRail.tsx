import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import useConversationIndex, {
  type IndexedConversation,
} from "../hooks/useConversationIndex";
import { conversationClient } from "../lib/workbench/conversationClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { notify } from "./DialogService";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import {
  AutomationFilesDialog,
  ConversationMenuItems,
} from "./WorkspaceConversationActions";
import type { AppPage, AutomationView } from "../lib/router";
import Badge from "../ui/Badge";
import IconButton from "../ui/IconButton";
import { Icon } from "../ui/icons";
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
  hasCurrentRun: boolean;
  /** The review on screen. */
  activeRunKey?: string | null;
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
  onOpenAutomationView?: (view: AutomationView) => void;
  onSearch?: () => void;
  onNavigate: (page: AppPage) => void;
  recentProjects?: RecentProject[];
  recentProjectsLoading?: boolean;
  onOpenProject?: (projectId: string) => void;
  onOpenConversation?: (sessionId: string) => void;
  onDependencies: () => void;
}

/** The newest conversations, read only while their section is open. */
function RecentConversations({
  onOpen,
  onOpenProject,
}: {
  onOpen?: (sessionId: string) => void;
  onOpenProject?: (projectId: string) => void;
}) {
  const { conversations, loading } = useConversationIndex();
  const menu = useContextMenu<IndexedConversation["session"]>();
  const target = menu.target;
  const [filesFor, setFilesFor] = useState<string | null>(null);
  const projectId = target?.workspaceId;
  if (!conversations.length)
    return (
      <p className="nav-empty">
        {loading ? "Loading conversations…" : "No conversations yet."}
      </p>
    );
  return (
    <>
      {conversations.slice(0, 3).map(({ session, projectName }) => (
        <div key={session.id} onContextMenu={menu.onContextMenu(session)}>
          <NavChild
            label={session.title}
            title={
              projectName ? `${session.title} · ${projectName}` : session.title
            }
            onClick={() => onOpen?.(session.id)}
          />
        </div>
      ))}
      {target && (
        <ContextMenu menu={menu} label={`Actions for ${target.title}`}>
          <ConversationMenuItems
            session={target}
            onOpen={onOpen && (() => onOpen(target.id))}
            onOpenProject={
              projectId && onOpenProject
                ? () => onOpenProject(projectId)
                : undefined
            }
            onShowAutomationFiles={() => setFilesFor(target.id)}
            onRevealFiles={
              projectId
                ? undefined
                : () =>
                    void conversationClient
                      .revealConversationFolder(target.id)
                      .catch((cause) => notify(workbenchErrorMessage(cause)))
            }
          />
        </ContextMenu>
      )}
      {filesFor && (
        <AutomationFilesDialog
          sessionId={filesFor}
          onClose={() => setFilesFor(null)}
        />
      )}
    </>
  );
}

const NO_RUNS: NonNullable<Props["runs"]> = [];
const NONE_UNSEEN: ReadonlySet<string> = new Set();

const pageSection = (page: AppPage): NavSection | null => {
  if (page === "workspace" || page === "project-index") return "projects";
  if (["main", "history", "batch", "pipeline", "gallery"].includes(page))
    return "reviews";
  if (page === "tasks") return "automations";
  return null;
};

export default function NavRail({
  activePage,
  transientNavigation = false,
  transientProjectNavigation,
  hasCurrentRun,
  runs = NO_RUNS,
  runLimit = 1,
  activeRunKey = null,
  unseenRuns = NONE_UNSEEN,
  onOpenRun,
  onCancelRun,
  onDismissRuns,
  onConfigureRuns,
  workspaceActive = false,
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
  onOpenAutomationView,
  onSearch,
  onNavigate,
  recentProjects = [],
  recentProjectsLoading = false,
  onOpenProject,
  onOpenConversation,
  onDependencies,
  onOpenConversations,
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
  const [flyout, setFlyout] = useState<NavSection | null>(null);
  const flyoutAnchors = {
    projects: useRef<HTMLButtonElement>(null),
    reviews: useRef<HTMLButtonElement>(null),
    automations: useRef<HTMLButtonElement>(null),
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
      {reviewsRunning}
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
      <div
        role="status"
        aria-label="Loading recent projects"
        className="space-y-1 px-2 py-1"
      >
        {[0, 1].map((item) => (
          <span
            key={item}
            className="block h-6 animate-pulse rounded-md bg-gray-200/70 dark:bg-neutral-800"
          />
        ))}
      </div>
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
              title={
                project.missingRootAt
                  ? `${project.name} · Folder unavailable`
                  : project.name
              }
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
                settings: menuRoute && pick(menuRoute.settings),
                root: menuProject.root,
              }}
            />
          </ContextMenu>
        )}
      </>
    ) : (
      <p className="nav-empty">Your projects will appear here.</p>
    );
  const projectChildren =
    transientProjectNavigation ??
    (workspace ? (
      slot
    ) : (
      <>
        {recentProjectChildren}
        <div className="nav-label">Recent conversations</div>
        <RecentConversations
          onOpen={(id) => {
            setFlyout(null);
            onOpenConversation?.(id);
          }}
          onOpenProject={
            onOpenProject &&
            ((id) => {
              setFlyout(null);
              onOpenProject(id);
            })
          }
        />
      </>
    ));
  const reviewChildren = (
    <>
      <NavChild
        label="New review"
        current={activePage === "main" && !hasCurrentRun}
        onClick={pick(onNewRun)}
        title={
          runs.some((run) => run.status === "running")
            ? "Set up another review; it runs alongside or after the current ones"
            : "Start a new review"
        }
      />
      <NavChild
        label="History"
        current={activePage === "history" || activePage === "batch"}
        onClick={pick(() => onNavigate("history"))}
        title="Review history"
      />
      <NavChild
        label="Designer"
        current={activePage === "pipeline" || activePage === "gallery"}
        onClick={pick(() => onNavigate("pipeline"))}
        title="Design review steps, prompts, and templates"
      />
    </>
  );
  const newAutomation = onNewAutomation ?? (() => onNavigate("tasks"));
  const openAutomationView =
    onOpenAutomationView ?? (() => onNavigate("tasks"));
  const automationsOpen = activePage === "tasks" ? rail?.automations : null;
  const automationView = (view: AutomationView) =>
    automationsOpen?.creating === false && automationsOpen.view === view;
  const automationChildren = (
    <>
      <NavChild
        label="New automation"
        current={automationsOpen?.creating === true}
        onClick={pick(newAutomation)}
        title="Start a new automation"
      />
      <NavChild
        label="Active"
        current={automationView("active")}
        onClick={pick(() => openAutomationView("active"))}
        title="Automations underway or waiting for you"
      />
      <NavChild
        label="Scheduled"
        current={automationView("scheduled")}
        onClick={pick(() => openAutomationView("scheduled"))}
        title="Recurring schedules"
      />
      <NavChild
        label="History"
        current={automationView("history")}
        onClick={pick(() => openAutomationView("history"))}
        title="Finished automations"
      />
    </>
  );
  const sections: Record<
    NavSection,
    {
      label: string;
      icon: "assistant" | "project" | "review" | "tasks";
      onOpenPage?: () => void;
      current: boolean;
      suffix?: ReactNode;
      children: ReactNode;
    }
  > = {
    projects: {
      label: "Projects",
      icon: "project",
      onOpenPage: () => onNavigate("project-index"),
      current: activePage === "project-index",
      suffix: projectStatus,
      children: projectChildren,
    },
    reviews: {
      label: "Reviews",
      icon: "review",
      current: false,
      suffix: reviewStatus,
      children: reviewChildren,
    },
    automations: {
      label: "Automations",
      icon: "tasks",
      current: false,
      suffix: automationStatus,
      children: automationChildren,
    },
  };
  const group = (id: NavSection) => {
    const entry = sections[id];
    return (
      <NavGroup
        icon={entry.icon}
        label={entry.label}
        current={entry.current}
        active={section === id}
        open={isOpen(id)}
        onToggle={() => toggle(id)}
        onOpenPage={entry.onOpenPage}
        suffix={entry.suffix}
      >
        {entry.children}
      </NavGroup>
    );
  };
  const groupIcon = (id: NavSection) => {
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
      current={activePage === "activity"}
      runs={runs}
      runLimit={runLimit}
      activeRunKey={activePage === "main" ? activeRunKey : null}
      unseenRuns={unseenRuns}
      workspaceActive={workspaceActive}
      workspaceAttention={workspaceAttention}
      tasksAttention={tasksAttention}
      onOpenRun={onOpenRun}
      onCancelRun={onCancelRun}
      onDismissRuns={onDismissRuns}
      onConfigureRuns={onConfigureRuns}
      onOpenConversations={onOpenConversations}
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
  const systemDot = (
    <button
      type="button"
      className="nav-status"
      aria-label={systemLabel}
      title={systemLabel}
      onClick={onDependencies}
    >
      <Badge
        kind={
          dependenciesLoading
            ? "idle"
            : dependenciesError
              ? "error"
              : dependenciesReady
                ? "ok"
                : "attention"
        }
        label=""
      />
    </button>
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
              tooltip="Search (⌘/Ctrl K)"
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
          {groupIcon("projects")}
          {workspace?.projectId && <ProjectShortcuts workspace={workspace} />}
          {groupIcon("reviews")}
          {groupIcon("automations")}
        </nav>
        <div className="flex shrink-0 flex-col items-center gap-0.5 border-t border-line pt-2">
          {activity}
          <NavIcon
            icon="settings"
            label="Settings"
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
            onOpenPage={
              flyoutEntry.onOpenPage ? pick(flyoutEntry.onOpenPage) : undefined
            }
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
      <div className="flex h-9 shrink-0 items-center pl-2 text-sm font-semibold tracking-[-0.01em] text-ink">
        Pipeline
      </div>

      <div className="mb-3 mt-1.5 flex shrink-0 gap-1.5">
        {newMenu}
        {onSearch && (
          <IconButton
            label="Search"
            tooltip="Search (⌘/Ctrl K)"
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
        {group("projects")}
        {group("reviews")}
        {group("automations")}
      </nav>

      <div className="mt-2 shrink-0 space-y-1 border-t border-line pt-2">
        {needsSetup && (
          <button
            type="button"
            className="nav-setup"
            aria-label={systemLabel}
            onClick={onDependencies}
          >
            <Badge kind={dependenciesError ? "error" : "attention"} label="" />
            <span className="min-w-0">
              {systemLabel}
              <small>See what is missing</small>
            </span>
          </button>
        )}
        {activity}
        <div className="nav-preferences">
          <span className="min-w-0 flex-1">
            <NavRow
              icon="settings"
              label="Settings"
              current={activePage === "settings"}
              onClick={() => onNavigate("settings")}
            />
          </span>
          <IconButton
            label="Help"
            aria-current={activePage === "help" ? "page" : undefined}
            onClick={() => onNavigate("help")}
          >
            <Icon name="help" />
          </IconButton>
          {!needsSetup && systemDot}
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
