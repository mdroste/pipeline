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
import { addToDashboard } from "./dashboard/AddToDashboard";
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
import IconButton from "../ui/IconButton";
import Tabs from "../ui/Tabs";
import EmptyState from "../ui/EmptyState";
import Notice from "../ui/Notice";
import Skeleton from "../ui/Skeleton";
import Spinner from "../ui/Spinner";
import SectionHeading from "../ui/SectionHeading";
import { MenuItem } from "../ui/Menu";
import { dateTimeLabel, relativeTime } from "../lib/time";
import { Icon } from "../ui/icons";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import ProjectMenuItems from "./ProjectMenuItems";
import { deleteProject, renameProject } from "./projectActions";
import DeletedProjects from "./DeletedProjects";
import "./project-surface/ProjectHome.css";
import "./ProjectIndexPage.css";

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
  const emptyAction = useRef<HTMLButtonElement>(null);
  const [deletedId, setDeletedId] = useState<string | null>(null);
  const { route, revision } = useSyncExternalStore(
    router.subscribe,
    router.getSnapshot,
  );
  const chatFilter =
    route.page === "project-index" ? route.conversations : undefined;
  const showChats = !!chatFilter;
  const [chatSearch, setChatSearch] = useState("");
  const pageRef = useRef<HTMLDivElement>(null);
  const showConversations = (filter: ChatFilter) =>
    void router.navigate({ page: "project-index", conversations: filter });
  useEffect(() => {
    pageRef.current?.scrollIntoView?.({ block: "start" });
  }, [revision]);
  const empty = !loading && !error && !projects.length;
  useEffect(() => {
    if (!deletedId || projects.some((p) => p.id === deletedId)) return;
    if (!showChats) (empty ? emptyAction : searchRef).current?.focus();
    setDeletedId(null);
  }, [deletedId, projects, empty, showChats]);
  const subject = showChats ? "conversations" : "projects";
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
      setActionError("Couldn’t save the project pin.");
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
  const anyPinned = groups[0][1].length > 0;
  return (
    <div ref={pageRef} className="project-home project-index-page">
      <div className="ui-page">
        <PageHeader
          title="All projects"
          variant="compact"
          action={
            showChats ? (
              <div className="flex flex-wrap items-center gap-2">
                <Button
                  variant="primary"
                  onClick={onNewConversation}
                  disabled={creatingConversation}
                >
                  <Icon name="plus" />
                  New conversation
                </Button>
                <WorkspaceMenu label="More actions">
                  <MenuItem
                    onSelect={() =>
                      void addToDashboard({
                        kind: "chats",
                        scope: chatFilter === "unfiled" ? "unfiled" : "all",
                        archived: chatFilter === "archived",
                        query: chatSearch.trim(),
                      })
                    }
                  >
                    Add this list to Dashboard
                  </MenuItem>
                </WorkspaceMenu>
              </div>
            ) : empty ? undefined : (
              <div className="flex flex-wrap items-center gap-2">
                <Button variant="primary" onClick={() => setCreating(true)}>
                  <Icon name="plus" />
                  New project
                </Button>
                <WorkspaceMenu label="More actions">
                  <MenuItem
                    disabled={pending || folder.pending}
                    onSelect={() => void folder.openFolder()}
                  >
                    Open folder…
                  </MenuItem>
                </WorkspaceMenu>
              </div>
            )
          }
        />
        {folder.dialogs}
        <Tabs
          label="Browse"
          className="mb-4"
          value={showChats ? "conversations" : "projects"}
          activation="manual"
          tabs={[
            { value: "projects", label: "Projects" },
            { value: "conversations", label: "Conversations" },
          ]}
          onChange={(tab) => {
            if (tab === subject) return;
            if (tab === "projects")
              void router.navigate({ page: "project-index" });
            else showConversations("all");
          }}
        >
          {(showChats || !empty) && (
            <div className="project-picker-toolbar">
              <div className="project-picker-search">
                <Icon name="search" />
                <input
                  ref={searchRef}
                  aria-label={`Search ${subject}`}
                  className="ui-input w-full pl-10"
                  type="search"
                  placeholder={`Search ${subject}…`}
                  value={showChats ? chatSearch : search}
                  onChange={(e) =>
                    (showChats ? setChatSearch : setSearch)(e.target.value)
                  }
                />
              </div>
              {showChats && chats.error && (
                <Button onClick={chats.refresh}>Retry</Button>
              )}
            </div>
          )}
          {(error || (!showChats && (actionError || folder.error))) && (
            <Notice
              tone="error"
              role="alert"
              title={
                actionError || folder.error
                  ? undefined
                  : "Couldn’t load projects."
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
            </Notice>
          )}
          {chatFilter ? (
            <ProjectChats
              loadMore={chats.more ? chats.loadMore : undefined}
              loadMoreError={chats.moreError}
              conversations={chats.conversations}
              loading={chats.loading}
              error={chats.error}
              projects={projects}
              search={chatSearch}
              filter={chatFilter}
              onFilter={showConversations}
              onOpen={onResumeConversation}
              onOpenProject={onOpenProject}
            />
          ) : (
            <>
              <section aria-label="Your projects" aria-busy={loading}>
                {loading && !projects.length && (
                  <Skeleton label="Loading projects…" lines={4} />
                )}
                {empty && (
                  <EmptyState
                    icon={<Icon name="folder" />}
                    title="No projects yet."
                    description="A project keeps a paper’s files, notes, reviews and conversations together."
                    action={
                      <div className="flex flex-wrap justify-center gap-2">
                        <Button
                          ref={emptyAction}
                          variant="primary"
                          onClick={() => setCreating(true)}
                        >
                          New project
                        </Button>
                        <Button
                          disabled={pending || folder.pending}
                          onClick={() => void folder.openFolder()}
                        >
                          Open folder…
                        </Button>
                      </div>
                    }
                  />
                )}
                {!!projects.length && !visible.length && (
                  <div role="status">
                    <EmptyState
                      title="No matches."
                      action={
                        <Button onClick={() => setSearch("")}>
                          Clear search
                        </Button>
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
                        {anyPinned && (
                          <SectionHeading level={2} look="label">
                            {label}
                          </SectionHeading>
                        )}
                        {items.map((project) => {
                          const folder = displayPath(project.root);
                          const subtitle = project.missingRootAt
                            ? "Folder unavailable"
                            : project.interruptedEdits
                              ? "Interrupted edit needs recovery"
                              : folder || project.brief?.title;
                          const pinned = pins.includes(project.id);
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
                                      {folder && folder !== subtitle
                                        ? ` · ${folder}`
                                        : ""}
                                    </span>
                                  )}
                                </span>
                                <time
                                  className="project-picker-date"
                                  dateTime={updatedAt}
                                  title={`Last active ${dateTimeLabel(updatedAt)}`}
                                >
                                  {relativeTime(updatedAt)}
                                </time>
                              </button>
                              <IconButton
                                size="sm"
                                className="project-picker-pin"
                                label={`Pin ${project.name}`}
                                tooltip={pinned ? "Unpin" : "Pin"}
                                aria-description={folder || undefined}
                                aria-pressed={pinned}
                                onClick={() => togglePin(project.id)}
                              >
                                <Icon name="pin" size="md" />
                              </IconButton>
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
                        rename: () =>
                          void renameProject(projectMenu.target!.id),
                        // The row goes away: keep focus in the list's controls.
                        delete: () => {
                          const id = projectMenu.target!.id;
                          void deleteProject(id).then(
                            (deleted) => deleted && setDeletedId(id),
                          );
                        },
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
            </>
          )}
        </Tabs>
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
