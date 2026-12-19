import {
  lazy,
  Suspense,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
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
export const RECENT_PROJECTS = 8;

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
      recent: live.filter((project) =>
        project.name.toLocaleLowerCase().includes(needle),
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

/** The desk keeps its project switcher even when the global rail is collapsed. */
export default function ProjectLocation({
  projectId,
  name,
  disabled,
}: {
  projectId: string;
  name: string;
  disabled: boolean;
}) {
  const anchor = useRef<HTMLButtonElement>(null);
  const menuId = useId();
  const [open, setOpen] = useState(false);
  const [projects, setProjects] = useState<Workspace[]>([]);
  const [status, setStatus] = useState("Loading projects…");
  const [attempt, setAttempt] = useState(0);
  const [query, setQuery] = useState("");
  const [creating, setCreating] = useState(false);
  // Right-click on the title opens this project's menu. The project list
  // loads for it too, since the list carries the project folder.
  const projectMenu = useContextMenu<string>();
  const menuOpen = projectMenu.target !== undefined;
  useEffect(() => {
    if (!open && !menuOpen) return;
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
  }, [open, menuOpen, attempt]);
  useEffect(() => {
    if (!open) setQuery("");
  }, [open]);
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
  const item = (project: Workspace) => (
    <MenuItem
      key={project.id}
      checked={project.id === projectId}
      onSelect={() => openOverview(project.id)}
    >
      {project.name}
    </MenuItem>
  );
  return (
    <>
      <button
        ref={anchor}
        type="button"
        className="workspace-desk-button workspace-desk-title"
        aria-label={`Switch project: ${name}`}
        title={name}
        aria-haspopup="menu"
        aria-expanded={open}
        disabled={disabled}
        onClick={() => setOpen(!open)}
        onContextMenu={
          disabled ? undefined : projectMenu.onContextMenu(projectId)
        }
      >
        <Icon name="project" className="h-4 w-4 shrink-0" />
        <span className="truncate">{name}</span>
        <Icon name="chevron-down" className="h-3.5 w-3.5 shrink-0" />
      </button>
      <Menu
        id={menuId}
        open={open && !disabled}
        onClose={() => setOpen(false)}
        anchorRef={anchor}
        label="Switch project"
        align="start"
        width={280}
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
          onSelect={() => void router.navigate({ page: "project-index" })}
        >
          All projects
        </MenuItem>
        <MenuItem onSelect={() => setCreating(true)}>New project…</MenuItem>
        <MenuItem
          onSelect={() =>
            void router.navigate({
              page: "workspace",
              projectId,
              surface: "project",
              destination: "project-settings",
            })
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
              root: projects.find((project) => project.id === projectId)?.root,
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
