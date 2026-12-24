// Project selection stays compact; conversation browsing loads only on request.
// Projects → Unfiled conversations opens that list on conversations with no
// project and brings it into view.
import {
  lazy,
  Suspense,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import useConversationIndex from "../hooks/useConversationIndex";
import ProjectChats, { type ChatFilter } from "./ProjectChats";
import useProjectIndex from "../hooks/useProjectIndex";
import {
  loadProjectPins,
  saveProjectPins,
  type ProjectIndexItem,
} from "../lib/projectIndex";
import { appEvents } from "../lib/appEvents";
import type { WorkspaceDestination } from "../lib/workspaceNavigation";
import { router } from "../lib/router";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { displayPath } from "../lib/displayPath";
import { useOpenFolder } from "./ProjectFolderAction";
import WorkspaceMenu from "./WorkspaceMenu";
import PageHeader from "../ui/PageHeader";
import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import Notice from "../ui/Notice";
import Skeleton from "../ui/Skeleton";
import Spinner from "../ui/Spinner";
import { MenuItem } from "../ui/Menu";
import { dateLabel, dateTimeLabel } from "../lib/time";
import { Icon } from "../ui/icons";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import ProjectMenuItems from "./ProjectMenuItems";
import { deleteProject, renameProject } from "./projectActions";
import DeletedProjects from "./DeletedProjects";
import "./project-surface/ProjectHome.css";
import "./ProjectIndexPage.css";
import ReportIssueLink from "./ReportIssueLink";

const ProjectDialog = lazy(() => import("./WorkspaceProjectDialog"));

export default function ProjectIndexPage({
  onOpenProject,
  onResumeConversation,
  onNewConversation,
  creatingConversation = false,
}: {
  onOpenProject: (
    id: string,
    destination?: WorkspaceDestination,
  ) => Promise<void>;
  onResumeConversation: (id: string) => Promise<unknown>;
  onNewConversation: () => void;
  creatingConversation?: boolean;
}) {
  const { projects, loading, error, refresh } = useProjectIndex();

  const [search, setSearch] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  const { route, revision } = useSyncExternalStore(
    router.subscribe,
    router.getSnapshot,
  );
  const unfiledRoute =
    route.page === "project-index" && route.conversations === "unfiled";
  const [showChats, setShowChats] = useState(unfiledRoute);
  const [chatSearch, setChatSearch] = useState("");
  const [chatFilter, setChatFilter] = useState<ChatFilter>(
    unfiledRoute ? "unfiled" : "all",
  );
  const pageRef = useRef<HTMLDivElement>(null);
  const chatsRef = useRef<HTMLDivElement>(null);
  // Each visit, including choosing the same place again, starts where it says.
  useEffect(() => {
    if (unfiledRoute) {
      setShowChats(true);
      setChatFilter("unfiled");
      chatsRef.current?.scrollIntoView?.({ block: "start" });
    } else pageRef.current?.scrollIntoView?.({ block: "start" });
  }, [revision, unfiledRoute]);
  const chats = useConversationIndex({
    enabled: showChats,
    archived: chatFilter === "archived",
    query: chatSearch,
    unfiled: chatFilter === "unfiled",
  });
  const [pins, setPins] = useState(loadProjectPins);
  // The sidebar pins projects too.
  useEffect(
    () =>
      appEvents.on("project-pins-changed", () => setPins(loadProjectPins())),
    [],
  );
  const projectMenu = useContextMenu<ProjectIndexItem>();
  const [creating, setCreating] = useState(false);
  const [pending, setPending] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const folder = useOpenFolder({ onOpenProject });
  const openProject = async (
    id: string,
    destination: WorkspaceDestination = "overview",
  ) => {
    if (pending) return;
    setPending(true);
    setActionError(null);
    try {
      await onOpenProject(id, destination);
    } catch (cause) {
      setActionError(workbenchErrorMessage(cause));
    } finally {
      setPending(false);
    }
  };
  const togglePin = (id: string) => {
    const saved = loadProjectPins();
    try {
      saveProjectPins(
        pins.includes(id)
          ? saved.filter((pin) => pin !== id)
          : [...new Set([...saved, id])],
      );
    } catch {
      setActionError("Couldn't save the project pin.");
    }
  };
  const visible = projects.filter((p) =>
    `${p.name} ${p.brief?.title ?? ""} ${p.root ?? ""}`
      .toLocaleLowerCase()
      .includes(search.trim().toLocaleLowerCase()),
  );
  const groups: Array<[string, ProjectIndexItem[]]> = [
    ["Pinned", visible.filter((p) => pins.includes(p.id))],
    ["Recently active", visible.filter((p) => !pins.includes(p.id))],
  ];
  return (
    <div ref={pageRef} className="project-home project-index-page">
      <div className="ui-page ui-page--index">
        <PageHeader
          title="Projects"
          action={
            <div className="flex flex-wrap items-center gap-2">
              <Button variant="primary" onClick={() => setCreating(true)}>
                <Icon name="plus" />
                New project
              </Button>
              <WorkspaceMenu label="More project actions">
                <MenuItem
                  disabled={pending || folder.pending}
                  onSelect={() => void folder.openFolder()}
                >
                  Open folder…
                </MenuItem>
              </WorkspaceMenu>
            </div>
          }
        />
        {folder.dialogs}
        <div className="project-picker-toolbar">
          <div className="project-picker-search">
            <Icon name="search" />
            <input
              ref={searchRef}
              aria-label="Search projects"
              className="ui-input"
              type="search"
              placeholder="Search projects…"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
          </div>
        </div>
        {(error || actionError || folder.error) && (
          <Notice
            tone="error"
            role="alert"
            title={
              actionError || folder.error
                ? undefined
                : "Couldn't load projects."
            }
            action={
              error && !actionError && !folder.error ? (
                <Button
                  size="sm"
                  disabled={loading}
                  onClick={() => void refresh()}
                >
                  Retry
                </Button>
              ) : undefined
            }
          >
            {actionError ?? folder.error ?? error}
            <ReportIssueLink />
          </Notice>
        )}
        <section aria-label="Your projects" aria-busy={loading}>
          {loading && !projects.length && (
            <Skeleton label="Loading projects…" lines={4} />
          )}
          {!loading && !error && !projects.length && (
            <EmptyState
              icon={<Icon name="folder" />}
              title="No projects yet."
              description="A project keeps a paper's folder, documents, notes, reviews and conversations together."
              action={
                <Button onClick={() => setCreating(true)}>New project</Button>
              }
            />
          )}
          {!!projects.length && !visible.length && (
            <div role="status">
              <EmptyState
                title="No matches."
                action={
                  <Button onClick={() => setSearch("")}>Clear search</Button>
                }
              />
            </div>
          )}
          {groups.map(
            ([label, items]) =>
              items.length > 0 && (
                <section
                  className="project-picker-group"
                  key={label}
                  aria-label={label}
                >
                  <h2 className="ui-page-label">{label}</h2>
                  {items.map((project) => {
                    const folder = displayPath(project.root);
                    const subtitle = project.missingRootAt
                      ? "Folder unavailable"
                      : project.interruptedEdits
                        ? "Interrupted edit needs recovery"
                        : folder || project.brief?.title;
                    const updatedAt =
                      project.activity?.updatedAt ?? project.updatedAt;
                    return (
                      <article
                        className="project-picker-row"
                        key={project.id}
                        onContextMenu={projectMenu.onContextMenu(project)}
                        onKeyDown={(event) =>
                          projectMenu.onMenuKey(project, event)
                        }
                      >
                        <button
                          type="button"
                          className="project-picker-open"
                          aria-label={project.name}
                          aria-description={[
                            subtitle,
                            folder !== subtitle && folder,
                          ]
                            .filter(Boolean)
                            .join(" · ")}
                          title={project.root || undefined}
                          disabled={pending}
                          onClick={() => void openProject(project.id)}
                        >
                          <span className="project-picker-folder">
                            <Icon name="folder" />
                          </span>
                          <span className="project-picker-info">
                            <span className="project-picker-name">
                              {project.name}
                            </span>
                            {subtitle && (
                              <span
                                className={
                                  "project-picker-subtitle" +
                                  (project.missingRootAt ||
                                  project.interruptedEdits
                                    ? " project-picker-attention"
                                    : "")
                                }
                              >
                                {subtitle}
                              </span>
                            )}
                          </span>
                          <time
                            className="project-picker-date"
                            dateTime={updatedAt}
                            title={`Last active ${dateTimeLabel(updatedAt)}`}
                          >
                            {`Active ${dateLabel(updatedAt)}`}
                          </time>
                          <Icon
                            name="chevron-right"
                            className="project-picker-chevron"
                          />
                        </button>
                        <button
                          type="button"
                          className="project-picker-pin"
                          aria-label={`${pins.includes(project.id) ? "Unpin" : "Pin"} ${project.name}`}
                          aria-pressed={pins.includes(project.id)}
                          onClick={() => togglePin(project.id)}
                        >
                          {pins.includes(project.id) ? "Unpin" : "Pin"}
                        </button>
                      </article>
                    );
                  })}
                </section>
              ),
          )}
          <ContextMenu
            menu={projectMenu}
            label={`Actions for ${projectMenu.target?.name ?? "project"}`}
          >
            {projectMenu.target && (
              <ProjectMenuItems
                actions={{
                  open: () => void openProject(projectMenu.target!.id),
                  goTo: (destination) =>
                    void openProject(projectMenu.target!.id, destination),
                  root: projectMenu.target.root,
                  rename: () => void renameProject(projectMenu.target!.id),
                  // The row goes away: keep focus in the list's controls.
                  delete: () =>
                    void deleteProject(projectMenu.target!.id).then(
                      (deleted) => deleted && searchRef.current?.focus(),
                    ),
                  pin: {
                    pinned: pins.includes(projectMenu.target.id),
                    toggle: () => togglePin(projectMenu.target!.id),
                  },
                  settings: () =>
                    void openProject(
                      projectMenu.target!.id,
                      "project-settings",
                    ),
                }}
              />
            )}
          </ContextMenu>
        </section>
        <DeletedProjects />
        <div ref={chatsRef} className="project-picker-chats">
          <button
            type="button"
            className="project-picker-chat-toggle"
            aria-expanded={showChats}
            aria-controls="project-picker-chats"
            onClick={() => setShowChats(!showChats)}
          >
            <Icon name={showChats ? "chevron-down" : "chevron-right"} />
            Browse conversations
          </button>
          <div id="project-picker-chats" hidden={!showChats}>
            {showChats && (
              <>
                <div className="project-picker-toolbar">
                  <input
                    aria-label="Search conversations"
                    className="ui-input"
                    type="search"
                    placeholder="Search conversations…"
                    value={chatSearch}
                    onChange={(e) => setChatSearch(e.target.value)}
                  />
                  <Button
                    onClick={onNewConversation}
                    disabled={creatingConversation}
                  >
                    <Icon name="plus" />
                    New conversation
                  </Button>
                  {chats.error && (
                    <Button onClick={chats.refresh}>Retry</Button>
                  )}
                </div>
                <ProjectChats
                  loadMore={chats.more ? chats.loadMore : undefined}
                  loadMoreError={chats.moreError}
                  conversations={chats.conversations}
                  loading={chats.loading}
                  error={chats.error}
                  projects={projects}
                  search={chatSearch}
                  filter={chatFilter}
                  onFilter={setChatFilter}
                  onOpen={onResumeConversation}
                  onOpenProject={onOpenProject}
                />
              </>
            )}
          </div>
        </div>
      </div>
      {creating && (
        <Suspense fallback={<Spinner label="Opening new project…" />}>
          <ProjectDialog
            onClose={() => setCreating(false)}
            onCreated={async (project) => {
              await onOpenProject(project.id, undefined);
              setCreating(false);
            }}
          />
        </Suspense>
      )}
    </div>
  );
}
