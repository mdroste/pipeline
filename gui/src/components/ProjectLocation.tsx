import {
  lazy,
  Suspense,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { displayPath } from "../lib/displayPath";
import type { WorkspaceDestination } from "../lib/workspaceNavigation";
import Badge from "../ui/Badge";
import Button from "../ui/Button";
import { NavChild, NavMark } from "./nav-rail/NavRows";
import { renameProject } from "./projectActions";
import { router } from "../lib/router";
import { loadProjectPins } from "../lib/projectIndex";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import type { Workspace } from "../lib/workbench/sessionTypes";
import { Icon } from "../ui/icons";
import { Menu, MenuItem, MenuLabel, MenuSeparator } from "../ui/Menu";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import ProjectMenuItems, { projectRouteActions } from "./ProjectMenuItems";

const ProjectDialog = lazy(() => import("./WorkspaceProjectDialog"));

/** How many recent projects the switcher lists, and the count above which it
 * offers a search field. */
const RECENT_PROJECTS = 8;

/**
 * The switcher's lists: pinned projects first, in pin order, then the most
 * recently active of the rest. The open project always appears. A search
 * looks through every project instead.
 */
export function switcherProjects(
  projects: Workspace[],
  pins: string[],
  currentId: string,
  query: string,
): { pinned: Workspace[]; recent: Workspace[] } {
  const live = projects.filter((project) => !project.archivedAt);
  const needle = query.trim().toLocaleLowerCase();
  if (needle)
    return {
      pinned: [],
      recent: live.filter(
        (project) =>
          project.name.toLocaleLowerCase().includes(needle) ||
          displayPath(project.root)?.toLocaleLowerCase().includes(needle),
      ),
    };
  const byId = new Map(live.map((project) => [project.id, project]));
  const pinned = pins.flatMap((id) => byId.get(id) ?? []);
  const rest = live
    .filter((project) => !pins.includes(project.id))
    .sort((a, b) => (b.updatedAt ?? "").localeCompare(a.updatedAt ?? ""));
  const recent = rest.slice(0, RECENT_PROJECTS);
  const current = rest.find((project) => project.id === currentId);
  if (current && !recent.includes(current)) recent.push(current);
  return { pinned, recent };
}

const openOverview = (projectId: string) =>
  void router.navigate({
    page: "workspace",
    projectId,
    surface: "project",
    destination: "overview",
  });

/** The sidebar already has the live list and the page's navigation actions.
 * The desk fallback can also run on its own, fetching the list on demand. */
interface RailSwitcher {
  project: Workspace;
  projects: Workspace[];
  onSelectProject: (id: string) => void;
  onNewProject: () => void;
  onRenameProject?: (id: string) => void;
  onAllProjects?: () => void;
  onNavigate: (view: WorkspaceDestination) => void;
}

export default function ProjectLocation({
  projectId,
  name,
  disabled,
  rail,
  iconOnly = false,
  onNewProject,
}: {
  projectId: string;
  name: string;
  disabled: boolean;
  rail?: RailSwitcher;
  /** The title strip already displays the project name. */
  iconOnly?: boolean;
  onNewProject?: () => void;
}) {
  const anchor = useRef<HTMLButtonElement>(null);
  const menuId = useId();
  const [open, setOpen] = useState(false);
  const [loaded, setProjects] = useState<Workspace[]>([]);
  const projects = rail?.projects ?? loaded;
  const [loadStatus, setStatus] = useState("Loading projects…");
  const status = rail ? "" : loadStatus;
  const [attempt, setAttempt] = useState(0);
  const [query, setQuery] = useState("");
  const [creating, setCreating] = useState(false);
  // Right-click on the title opens this project's menu. The project list
  // loads for it too, since the list carries the project folder.
  const projectMenu = useContextMenu<string>();
  const menuOpen = projectMenu.target !== undefined;
  useEffect(() => {
    if (rail || (!open && !menuOpen)) return;
    let live = true;
    setStatus("Loading projects…");
    void workspaceClient
      .listWorkspaces(false)
      .then(({ workspaces }) => {
        if (!live) return;
        setProjects(workspaces);
        setStatus("");
      })
      .catch(() => {
        if (live) setStatus("Couldn’t load projects.");
      });
    return () => {
      live = false;
    };
  }, [open, menuOpen, attempt, rail]);
  useEffect(() => {
    if (disabled) setOpen(false);
    if (!open) setQuery("");
  }, [open, disabled]);
  useLayoutEffect(() => {
    // A successful retry removes its focused menu item. Keep Escape and arrow
    // navigation inside the menu when the asynchronous list replaces it.
    if (open && document.activeElement === document.body)
      document
        .getElementById(menuId)
        ?.querySelector<HTMLElement>(
          '[data-autofocus], [role^="menuitem"]:not(:disabled)',
        )
        ?.focus();
  }, [open, status, menuId]);
  // Pins are set on the All projects page; read them each time the menu opens.
  const pins = open ? loadProjectPins() : [];
  const searchable =
    projects.filter((project) => !project.archivedAt).length > RECENT_PROJECTS;
  const { pinned, recent } = switcherProjects(
    projects,
    pins,
    projectId,
    searchable ? query : "",
  );
  const current = rail?.project ?? projects.find((p) => p.id === projectId);
  const repeatedNames = new Set<string>();
  const names = new Set<string>();
  if (open)
    for (const p of projects) {
      if (p.archivedAt) continue;
      if (names.has(p.name)) repeatedNames.add(p.name);
      names.add(p.name);
    }
  const describe = (p: Workspace) =>
    [
      p.missingRootAt && "Folder unavailable",
      (p.id === projectId || p.missingRootAt || repeatedNames.has(p.name)) &&
        displayPath(p.root),
    ]
      .filter(Boolean)
      .join(" · ");
  const item = (project: Workspace) => (
    <MenuItem
      key={project.id}
      checked={project.id === projectId}
      description={describe(project)}
      onSelect={() => (rail?.onSelectProject ?? openOverview)(project.id)}
    >
      {project.name}
    </MenuItem>
  );
  return (
    <>
      {rail ? (
        <NavChild
          ref={anchor}
          strong
          label={name}
          leading={<NavMark icon="project" />}
          ariaLabel={`Switch project: ${name}`}
          title={[name, describe(rail.project)].filter(Boolean).join(" · ")}
          disabled={disabled}
          aria-haspopup="menu"
          aria-expanded={open && !disabled}
          onClick={() => setOpen(!open)}
          onContextMenu={
            disabled ? undefined : projectMenu.onContextMenu(projectId)
          }
          onKeyDown={(event) => projectMenu.onMenuKey(projectId, event)}
          suffix={
            current?.missingRootAt ? (
              <Badge kind="attention" label="Folder unavailable" />
            ) : (
              <Icon name="chevron-down" className="nav-switch-mark" />
            )
          }
        />
      ) : (
        <Button
          ref={anchor}
          variant="quiet"
          size={iconOnly ? "xs" : "sm"}
          className="workspace-desk-title"
          aria-label={`Switch project: ${name}`}
          title={[
            iconOnly ? `Switch project: ${name}` : name,
            current && describe(current),
          ]
            .filter(Boolean)
            .join(" · ")}
          onKeyDown={(event) => projectMenu.onMenuKey(projectId, event)}
          aria-haspopup="menu"
          aria-expanded={open}
          disabled={disabled}
          onClick={() => setOpen(!open)}
          onContextMenu={
            disabled ? undefined : projectMenu.onContextMenu(projectId)
          }
        >
          <Icon size="md" name="project" className="shrink-0" />
          {!iconOnly && <span className="truncate">{name}</span>}
          <Icon size="sm" name="chevron-down" className="shrink-0" />
        </Button>
      )}
      <Menu
        id={menuId}
        open={open && !disabled}
        onClose={() => setOpen(false)}
        anchorRef={anchor}
        label="Switch project"
        align="start"
        side={rail ? "right" : "bottom"}
        width={304}
      >
        {status && (
          <div role="status" className="px-3 py-2 text-ui-meta text-ink-muted">
            {status}
          </div>
        )}
        {status.startsWith("Couldn") && (
          <MenuItem keepOpen onSelect={() => setAttempt((n) => n + 1)}>
            Retry
          </MenuItem>
        )}
        {!status && searchable && (
          <div className="px-1.5 pb-1.5 pt-0.5">
            <input
              data-autofocus
              type="search"
              aria-label="Search projects"
              placeholder="Search projects…"
              className="ui-input w-full"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              onKeyDown={(event) => {
                // Down from the field moves into the list, as from any item.
                if (event.key !== "ArrowDown") return;
                event.preventDefault();
                document
                  .getElementById(menuId)
                  ?.querySelector<HTMLElement>(
                    '[role^="menuitem"]:not(:disabled)',
                  )
                  ?.focus();
              }}
            />
          </div>
        )}
        {pinned.length > 0 && (
          <>
            <MenuLabel>Pinned</MenuLabel>
            {pinned.map(item)}
          </>
        )}
        {recent.length > 0 && (
          <>
            {pinned.length > 0 && <MenuLabel>Recent</MenuLabel>}
            {recent.map(item)}
          </>
        )}
        {!status && query.trim() && !recent.length && (
          <p role="status" className="px-3 py-2 text-ui-meta text-ink-muted">
            No matches.
          </p>
        )}
        <MenuSeparator />
        <MenuItem
          onSelect={
            rail?.onAllProjects ??
            (() => void router.navigate({ page: "project-index" }))
          }
        >
          All projects
        </MenuItem>
        <MenuItem
          onSelect={
            rail?.onNewProject ?? onNewProject ?? (() => setCreating(true))
          }
        >
          New project
        </MenuItem>
        <MenuItem
          onSelect={() => (rail?.onRenameProject ?? renameProject)(projectId)}
        >
          Rename project…
        </MenuItem>
        <MenuItem
          onSelect={() =>
            rail
              ? rail.onNavigate("project-settings")
              : projectRouteActions(projectId).settings()
          }
        >
          Project settings
        </MenuItem>
      </Menu>
      <ContextMenu menu={projectMenu} label={`Actions for ${name}`}>
        {menuOpen && (
          <ProjectMenuItems
            actions={{
              ...projectRouteActions(projectId),
              root: current?.root,
              ...(rail && {
                goTo: rail.onNavigate,
                settings: () => rail.onNavigate("project-settings"),
              }),
            }}
          />
        )}
      </ContextMenu>
      {creating && (
        <Suspense
          fallback={
            <p role="status" className="sr-only">
              Opening new project…
            </p>
          }
        >
          <ProjectDialog
            onClose={() => setCreating(false)}
            onCreated={async (project) => {
              setCreating(false);
              openOverview(project.id);
            }}
          />
        </Suspense>
      )}
    </>
  );
}
