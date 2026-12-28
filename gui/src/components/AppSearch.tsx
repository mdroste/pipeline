import Button from "../ui/Button";
import IconButton from "../ui/IconButton";
import Spinner from "../ui/Spinner";
import { Icon } from "../ui/icons";
import { Fragment, useEffect, useId, useMemo, useState } from "react";
import { createPortal } from "react-dom";
import useConversationIndex from "../hooks/useConversationIndex";
import useModalDialog from "../hooks/useModalDialog";
import useSearchSources from "../hooks/useSearchSources";
import useResearchSearch from "../hooks/useResearchSearch";
import useFullTextSearch from "../hooks/useFullTextSearch";
import useMessageSearch from "../hooks/useMessageSearch";
import { searchExcerpt, type ResearchSearchEntry } from "../lib/researchSearch";
import { indexEntry, rankGroups } from "../lib/searchRanking";
import {
  openDestinations,
  workspaceDestinations,
  workspaceSections,
} from "../lib/workspaceNavigation";
import { useNavRailSlot } from "./nav-rail/navRailSlot";
import {
  GROUP_ICON,
  RECENT_GROUPS,
  SEARCH_CHIPS,
  SEARCH_PAGES,
  chipForKind,
  contentKind,
  contentTarget,
  goTo,
  messageKind,
  type IndexedEntry,
  type SearchChip,
  type SearchEntry,
} from "./app/searchCatalog";
import { useSettingsSearch } from "./app/useSettingsSearch";
import { SECTION_INFO } from "./settings/navigation";
import { MOD, shortcutLabel } from "./app/shortcuts";
import "./WorkspaceNavigation.css";

const GROUP_LIMIT = 6;
/** Items listed under Recent while nothing is typed. */
const RECENT_LIMIT = 8;

const PAGES: SearchEntry[] = SEARCH_PAGES.map(([label, route, text]) => ({
  // Not the route's page: All automations and Schedules are views of one.
  id: `page:${label}`,
  group: "Pages",
  label,
  hint: "Page",
  context: "",
  text: text ?? "",
  run: goTo(route),
}));

// The index and mixed Recent results retain the kind. Grouped rows
// already have a heading, so the second line only needs the context.
function resultHint(kind: string, ...parts: (string | undefined | null)[]) {
  const context = parts.filter(Boolean).join(" · ");
  return { hint: context ? `${kind} · ${context}` : kind, context };
}

const contentEntry = (entry: ResearchSearchEntry): SearchEntry => ({
  ...entry,
  excerpt: true,
  contentRoute: entry.route,
  run: goTo(entry.route),
  projectId:
    entry.route.page === "workspace" || entry.route.page === "history"
      ? entry.route.projectId
      : null,
});

/**
 * Find any project, conversation, message, review, automation, setting, or
 * project view. Type chips narrow the results and "This project" limits them
 * to the open project. With nothing typed it lists recent work and pages.
 */
export default function AppSearch({
  initialKind = "All types",
  onClose,
  onOpenConversation,
  onOpenRun,
}: {
  initialKind?: string;
  onClose: () => void;
  /** Opens a conversation, at one of its messages when a search found it. */
  onOpenConversation: (sessionId: string, messageId?: string) => void;
  onOpenRun: (runId: string) => void;
}) {
  const root = useModalDialog<HTMLDivElement>(onClose, true, true);
  const title = useId();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState<{ id: string; index: number } | null>(
    null,
  );
  const {
    projects,
    runs,
    tasks,
    states,
    retry,
    taskNotices,
    moreTasks,
    loadMoreTasks,
  } = useSearchSources();
  const [expanded, setExpanded] = useState<string[]>([]);
  const workspace = useNavRailSlot()?.workspace;
  const [thisProject, setThisProject] = useState(!!workspace?.projectId);
  const [chip, setChip] = useState<SearchChip>(() => chipForKind(initialKind));
  const [detailsOpen, setDetailsOpen] = useState(false);
  const scopeId = thisProject ? (workspace?.projectId ?? null) : null;
  const chats = useConversationIndex({
    query,
    palette: true,
    workspaceId: scopeId,
  });
  const { conversations } = chats;
  const research = useResearchSearch(projects, runs, scopeId);
  const fullText = useFullTextSearch(
    research.scopedProjects,
    research.documents,
    query,
    contentKind(chip),
    research.contentLoading,
  );
  const messages = useMessageSearch(query, messageKind(chip), scopeId);
  const settingsSearch = useSettingsSearch(
    query,
    chip === "all" || chip === "settings",
  );
  const notices = [
    ...research.notices,
    ...fullText.notices,
    ...taskNotices,
    ...(messages.failed
      ? ["Couldn't search conversation messages. Retry to search them."]
      : []),
  ];
  const contentCount = `${fullText.documents} ${fullText.documents === 1 ? "document" : "documents"} and ${fullText.files} ${fullText.files === 1 ? "file" : "files"}`;
  const hasQuery = Boolean(query.trim());
  // Documents, notes, files and findings, apart from the rest: there can be
  // tens of thousands, and only new content rebuilds them.
  const contents = useMemo<IndexedEntry[]>(
    () => research.entries.map((entry) => indexEntry(contentEntry(entry))),
    [research.entries],
  );
  // Rebuilt when the sources change, not on every key.
  const entries = useMemo<IndexedEntry[]>(() => {
    const current =
      workspace?.projectId && workspace.projectName
        ? { id: workspace.projectId, name: workspace.projectName }
        : null;
    const targets =
      scopeId || !hasQuery
        ? current
          ? [current]
          : []
        : current && !projects.some((project) => project.id === current.id)
          ? [current, ...projects]
          : projects;
    const views = targets.flatMap(({ id: viewProject, name: projectName }) =>
      openDestinations.map((id) => {
        const destination = workspaceDestinations[id];
        const section = workspaceSections.find(
          (s) => s.id === destination.section,
        )!.label;
        return {
          id: `view:${viewProject}:${id}`,
          label: destination.label,
          group: "Project views",
          projectId: viewProject,
          current: workspace?.projectId === viewProject,
          hint: `Project view · ${projectName} · ${section}`,
          context:
            section === destination.label
              ? projectName
              : `${projectName} · ${section}`,
          run:
            workspace?.projectId === viewProject
              ? () => workspace.openView(id)
              : goTo({
                  page: "workspace",
                  projectId: viewProject,
                  surface: "project",
                  destination: id,
                }),
        };
      }),
    );
    const all: SearchEntry[] = [
      ...projects.map((project) => ({
        id: `project:${project.id}`,
        group: "Projects",
        updated: Date.parse(project.updatedAt),
        projectId: project.id,
        current: project.id === workspace?.projectId,
        label: project.name,
        hint: "Project",
        context: project.root ?? "",
        run: goTo({
          page: "workspace",
          projectId: project.id,
          surface: "project",
          destination: "overview",
        }),
      })),
      ...conversations.map(({ session, projectName }) => ({
        id: `conversation:${session.id}`,
        group: "Conversations",
        updated: Date.parse(session.updatedAt),
        projectId: session.workspaceId,
        text: "chat chats conversation conversations",
        current:
          !!workspace?.projectId && session.workspaceId === workspace.projectId,
        label: session.title,
        context: projectName || "Unfiled",
        hint: projectName ? `Conversation · ${projectName}` : "Conversation",
        run: () => onOpenConversation(session.id),
      })),
      ...messages.entries.map((entry) => ({
        ...entry,
        excerpt: true,
        run: () => onOpenConversation(entry.sessionId, entry.messageId),
      })),
      ...PAGES,
      ...views,
      ...fullText.entries.map(contentEntry),
      ...runs.map((run) => ({
        id: `review:${run.run_id}`,
        group: "Reviews",
        updated: Date.parse(run.created),
        projectId: research.runProjects.get(run.run_id)?.id,
        label: run.title || run.input_name,
        ...resultHint(
          "Review",
          research.runProjects.get(run.run_id)?.name,
          run.profile_name,
        ),
        run: research.runProjects.has(run.run_id)
          ? goTo({
              page: "history",
              runId: run.run_id,
              projectId: research.runProjects.get(run.run_id)!.id,
            })
          : () => onOpenRun(run.run_id),
      })),
      ...tasks.map((task) => ({
        id: `automation:${task.id}`,
        group: "Automations",
        projectId: task.projectId,
        label: task.name,
        ...resultHint(
          "Automation",
          projects.find((p) => p.id === task.projectId)?.name,
        ),
        run: goTo({
          page: "tasks",
          taskId: task.id,
          ...(task.projectId ? { projectId: task.projectId } : {}),
        }),
      })),
    ];
    return all.map(indexEntry);
  }, [
    conversations,
    onOpenConversation,
    onOpenRun,
    projects,
    runs,
    tasks,
    scopeId,
    workspace,
    research.runProjects,
    fullText.entries,
    messages.entries,
    hasQuery,
  ]);
  const ranked = useMemo(() => {
    const needle = query.toLocaleLowerCase().trim();
    const kept = SEARCH_CHIPS.find((option) => option.id === chip)?.groups;
    // The settings index has already matched the query its own way.
    const settingRows: IndexedEntry[] = settingsSearch.results.map(
      (setting) => ({
        entry: {
          id: `setting:${setting.section}:${setting.target}`,
          group: "Settings",
          label: setting.label,
          context: SECTION_INFO[setting.section].title,
          hint: `Settings · ${SECTION_INFO[setting.section].title}`,
          matchedQuery: needle,
          run: goTo({
            page: "settings",
            section: setting.section,
            targetId: setting.target,
          }),
        },
        label: setting.label.toLocaleLowerCase(),
        haystack: "",
      }),
    );
    const contentTargets = new Set(
      fullText.entries.map((entry) => contentTarget(entry.route)),
    );
    const found = rankGroups([entries, contents, settingRows], {
      query,
      groupOrder: workspace?.projectId
        ? ["Project views", "Conversations", "Projects", "Pages", "Reviews"]
        : ["Projects", "Conversations", "Pages", "Reviews", "Project views"],
      keep: (entry) =>
        (!scopeId ||
          entry.projectId === scopeId ||
          entry.group === "Pages" ||
          entry.group === "Settings") &&
        (!kept || kept.includes(entry.group)),
      // The passage found inside a file replaces the row for its name.
      hidden: contentTargets.size
        ? (entry) =>
            !!entry.contentRoute &&
            !entry.matchedQuery &&
            contentTargets.has(contentTarget(entry.contentRoute))
        : undefined,
    });
    if (needle || chip !== "all") return found;
    // Nothing typed: the newest work of any kind, the open project's views,
    // then pages.
    const recent = found
      .filter(({ group }) => RECENT_GROUPS.includes(group))
      .flatMap(({ items }) => items)
      .sort((a, b) => (b.updated || 0) - (a.updated || 0))
      .slice(0, RECENT_LIMIT)
      .map((entry) => ({ ...entry, group: "Recent", kind: entry.group }));
    const pick = (group: string) =>
      found.filter((candidate) => candidate.group === group);
    return [
      { group: "Recent", items: recent, total: recent.length },
      ...(workspace?.projectId ? pick("Project views") : []),
      ...pick("Pages"),
    ].filter(({ items }) => items.length > 0);
  }, [
    entries,
    contents,
    fullText.entries,
    query,
    scopeId,
    chip,
    workspace?.projectId,
    settingsSearch.results,
  ]);
  const groups = useMemo(
    () =>
      ranked.map(({ group, items, total }) => ({
        label: group,
        items,
        total,
        visible: expanded.includes(group)
          ? items
          : items.slice(
              0,
              Math.max(
                GROUP_LIMIT,
                active
                  ? items.findIndex((item) => item.id === active.id) + 1
                  : 0,
              ),
            ),
      })),
    [ranked, expanded, active],
  );
  const matches = groups.flatMap((group) => group.visible);
  const loading =
    chats.loading ||
    fullText.loading ||
    messages.loading ||
    research.loading ||
    Object.values(states).includes("loading");
  const failures = [
    ...Object.entries(states)
      .filter(([, state]) => state === "error")
      .map(([name]) => name),
    ...(chats.error ? ["Conversations"] : []),
    ...(settingsSearch.failed ? ["Settings"] : []),
  ];
  const narrowed = chip !== "all" || !!scopeId;
  const narrow = (apply: () => void) => {
    apply();
    setActive(null);
    setExpanded([]);
  };
  const position = active
    ? matches.findIndex((entry) => entry.id === active.id)
    : -1;
  const selected =
    position >= 0 ? position : Math.min(active?.index ?? 0, matches.length - 1);
  const selectedId = matches[selected]?.id;
  useEffect(() => {
    if (active && (active.index !== selected || active.id !== selectedId))
      setActive(selectedId ? { id: selectedId, index: selected } : null);
  }, [active, selected, selectedId]);
  useEffect(() => {
    root.current
      ?.querySelector<HTMLElement>('[data-highlighted="true"]')
      ?.scrollIntoView?.({ block: "nearest" });
  }, [selected, selectedId]);
  const choose = (entry: SearchEntry) => {
    onClose();
    entry.run();
  };
  const coverage = (
    <>
      <p>
        Names, saved notes and findings, conversation messages, current captured
        document versions, text files in project folders, and settings. Contents
        match the phrase you type. Messages are searched in the newest
        conversations first. Archived records, older document versions, binary
        files, and ignored folders are excluded. File names also use the saved
        file list.
        {scopeId && " Pages and settings stay available in This project."}
        {workspace?.projectId &&
          ` In a project, ${shortcutLabel([MOD, "P"])} opens files and ${shortcutLabel([MOD, "J"])} opens Ask.`}
      </p>
      {fullText.enabled &&
        fullText.valid &&
        !fullText.loading &&
        query.trim() && (
          <p role="status">{`Contents searched: ${contentCount}.`}</p>
        )}
      {messages.enabled &&
        messages.valid &&
        !messages.failed &&
        !messages.loading && (
          <p role="status">
            {`Messages searched: ${messages.more ? "newest " : ""}${messages.conversations} ${messages.conversations === 1 ? "conversation" : "conversations"}.`}
          </p>
        )}
    </>
  );
  return createPortal(
    <div
      className="workspace-picker-backdrop"
      onPointerDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={root}
        role="dialog"
        aria-modal="true"
        aria-label="Search"
        className="workspace-tool-picker ui-overlay-frame"
        tabIndex={-1}
      >
        <div className="search-input-row">
          <Icon name="search" className="search-input-icon" />
          <input
            className="search-input"
            data-autofocus
            type="search"
            role="combobox"
            aria-expanded="true"
            aria-autocomplete="list"
            aria-label="Search Pipeline"
            placeholder="Search Pipeline"
            value={query}
            aria-controls={`${title}-results`}
            aria-activedescendant={
              selected >= 0 ? `${title}-result-${selected}` : undefined
            }
            onChange={(event) => {
              setQuery(event.target.value);
              setActive(null);
              setExpanded([]);
            }}
            onKeyDown={(event) => {
              // WebKit reports the Enter that confirms an IME composition with
              // keyCode 229 and isComposing already false.
              if (event.nativeEvent.isComposing || event.keyCode === 229)
                return;
              if (event.key === "ArrowDown" || event.key === "ArrowUp") {
                event.preventDefault();
                const index = Math.max(
                  0,
                  Math.min(
                    matches.length - 1,
                    selected + (event.key === "ArrowDown" ? 1 : -1),
                  ),
                );
                if (matches[index]) setActive({ id: matches[index].id, index });
              }
              if (event.key === "Enter" && matches[selected]) {
                event.preventDefault();
                choose(matches[selected]);
              }
            }}
          />
          <IconButton label="Close search" size="sm" onClick={onClose}>
            <Icon name="close" />
          </IconButton>
        </div>
        <div className="search-chips" role="group" aria-label="Result types">
          {SEARCH_CHIPS.map((option) => (
            <button
              key={option.id}
              type="button"
              className="search-chip"
              aria-pressed={chip === option.id}
              onClick={() => narrow(() => setChip(option.id))}
            >
              {option.label}
            </button>
          ))}
          {workspace?.projectId && (
            <button
              type="button"
              className="search-chip search-chip--scope"
              aria-pressed={thisProject}
              aria-label={`This project · ${workspace.projectName ?? "open project"}`}
              onClick={() => narrow(() => setThisProject((value) => !value))}
            >
              This project
            </button>
          )}
        </div>
        {fullText.enabled && query.trim() && !fullText.valid && (
          <p role="status" className="search-status">
            Enter at least 2 characters to search contents. Shorten very long
            queries.
          </p>
        )}
        {loading && (
          <div className="search-status">
            <Spinner
              inline
              label={
                messages.loading
                  ? "Searching messages…"
                  : fullText.loading
                    ? `Searching contents… ${contentCount} searched.`
                    : "Loading saved work…"
              }
            />
          </div>
        )}
        {failures.length > 0 && (
          <div role="status" className="search-status">
            Couldn't load {failures.join(", ")}. Results may be incomplete.{" "}
            <Button
              variant="link"
              size="sm"
              onClick={() => {
                retry();
                chats.refresh();
                research.retry();
                fullText.retry();
                settingsSearch.retry();
              }}
            >
              Retry search
            </Button>
          </div>
        )}
        {notices.length > 0 && (
          <details className="search-coverage">
            <summary>
              Some sources are unavailable or incomplete ({notices.length})
            </summary>
            <ul>
              {notices.map((notice, i) => (
                <li key={i}>{notice}</li>
              ))}
            </ul>
            <Button
              variant="quiet"
              size="sm"
              onClick={() => {
                research.retry();
                fullText.retry();
                messages.retry();
                retry();
              }}
            >
              Retry content sources
            </Button>
          </details>
        )}
        <div
          id={`${title}-results`}
          role="listbox"
          aria-label="Search results"
          className="workspace-picker-results"
        >
          {matches.map((entry, row) => {
            const preview = entry.excerpt
              ? searchExcerpt(entry.text ?? "", query)
              : undefined;
            const context = entry.kind
              ? entry.hint
              : (entry.context ?? entry.hint);
            return (
              <Fragment key={entry.id}>
                {matches[row - 1]?.group !== entry.group && (
                  <div role="presentation" className="search-group-label">
                    {entry.group}
                  </div>
                )}
                <button
                  type="button"
                  role="option"
                  aria-selected={row === selected}
                  tabIndex={-1}
                  id={`${title}-result-${row}`}
                  key={entry.id}
                  data-highlighted={row === selected}
                  onClick={() => choose(entry)}
                >
                  <Icon
                    name={GROUP_ICON[entry.kind ?? entry.group] ?? "arrow"}
                    className="search-result-icon"
                  />
                  <span className="search-result-label">
                    {entry.label}
                    {preview && preview.trim() !== entry.label.trim() && (
                      <span className="search-result-preview">{preview}</span>
                    )}
                    {context && (
                      <span className="search-result-context">{context}</span>
                    )}
                  </span>
                </button>
              </Fragment>
            );
          })}
          {!matches.length && !loading && (
            <div className="search-empty">
              {failures.length ||
              notices.length ||
              moreTasks ||
              research.more ||
              messages.more ||
              chats.more ? (
                <p>
                  No matches in the results loaded so far. Some sources could
                  not be searched.
                </p>
              ) : chip === "settings" && !hasQuery ? (
                <p>Type a setting's name or what it changes.</p>
              ) : (
                <p>No matches.</p>
              )}
              {narrowed && (hasQuery || chip !== "settings") && (
                <Button
                  variant="link"
                  size="sm"
                  onClick={() =>
                    narrow(() => {
                      setChip("all");
                      setThisProject(false);
                    })
                  }
                >
                  Clear filters
                </Button>
              )}
            </div>
          )}
        </div>
        <div className="search-more">
          {moreTasks && (
            <Button
              variant="quiet"
              size="sm"
              disabled={states.Automations === "loading"}
              onClick={loadMoreTasks}
            >
              Search older automations
            </Button>
          )}
          {fullText.more && (
            <Button
              variant="quiet"
              size="sm"
              disabled={fullText.loading}
              onClick={fullText.loadMore}
            >
              Load more matching passages
            </Button>
          )}
          {research.more && (
            <Button variant="quiet" size="sm" onClick={research.loadMore}>
              Search older findings (newest {research.limit} reviews searched)
            </Button>
          )}
          {chats.more && (
            <Button
              variant="quiet"
              size="sm"
              disabled={chats.loading}
              onClick={chats.loadMore}
            >
              Load more conversations
            </Button>
          )}
          {chats.moreError && (
            <p role="alert" className="basis-full text-ui-label">
              Couldn't load more conversations. {chats.moreError}
            </p>
          )}
          {messages.more && (
            <Button
              variant="quiet"
              size="sm"
              disabled={messages.loading}
              onClick={messages.loadMore}
            >
              Search older messages
            </Button>
          )}
          {groups
            .filter((g) => g.items.length > g.visible.length)
            .map((g) => (
              <Button
                key={g.label}
                variant="link"
                size="sm"
                aria-controls={`${title}-results`}
                onClick={() => setExpanded((old) => [...old, g.label])}
              >
                {g.total > g.items.length
                  ? `Show ${g.items.length} of ${g.total.toLocaleString()}`
                  : `Show all ${g.items.length}`}{" "}
                {g.label.toLowerCase()}
              </Button>
            ))}
        </div>
        <div
          id={`${title}-details`}
          className="search-details"
          hidden={!detailsOpen}
        >
          {coverage}
        </div>
        <footer>
          <span>↑ ↓ to browse · Enter to open · Esc to close</span>
          <IconButton
            label="Search details"
            size="sm"
            aria-expanded={detailsOpen}
            aria-controls={`${title}-details`}
            onClick={() => setDetailsOpen((open) => !open)}
          >
            <Icon name="help" />
          </IconButton>
        </footer>
      </div>
    </div>,
    document.body,
  );
}
