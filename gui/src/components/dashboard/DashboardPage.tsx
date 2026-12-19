/** A lazy, cross-project view. The shell still owns guarded navigation.
 * Only presentation, local time blocks and due dates belong to Dashboard.
 * The page follows the Automations reference: ui/PageHeader with the date,
 * Customize and a "⋯" menu for sources, refresh and new views; the view tabs
 * with the project scope beside them; then quiet cards. */
import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-shell";
import Select from "../../ui/Select";
import PageHeader from "../../ui/PageHeader";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import { confirmDialog, notify } from "../DialogService";
import WorkspaceMenu from "../WorkspaceMenu";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import useProjectIndex from "../../hooks/useProjectIndex";
import { router } from "../../lib/router";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import {
  dashboardKey,
  defaults,
  fullWidths,
  modules,
  move,
  readLayout,
  type Board,
  type Layout,
  type Tile,
} from "./layout";
import { useUpdates, useSource } from "./data";
import { Row, small, quiet } from "./Rows";
import { Automations, Commits, Conversations, Projects } from "./Research";
import { BoardEditor, Scope, TileEditor } from "./Editor";
import Actions from "./Actions";
import Usage from "./Usage";
import Schedule from "./Schedule";
import { usePlan } from "./plan";
import { useFeeds } from "./feeds";
import Sources from "./Sources";
import ViewTabs from "./ViewTabs";
import "./dashboard.css";

type Navigation = { onConversation: (id: string) => void };

const today = () =>
  new Date().toLocaleDateString(undefined, {
    weekday: "long",
    month: "long",
    day: "numeric",
  });
/** The local date. It rolls over at midnight; an unchanged date leaves the
 * page alone. */
function useToday() {
  const [date, setDate] = useState(today);
  useEffect(() => {
    const timer = setInterval(() => setDate(today()), 30000);
    return () => clearInterval(timer);
  }, []);
  return date;
}
export default function DashboardPage(props: Navigation) {
  const [attempt, retry] = useState(0);
  const source = useSource("dashboard-location", attempt, dashboardKey);
  if (!source.data)
    return (
      <main className="ui-page ui-page--index dash" aria-label="Dashboard">
        {source.error ? (
          <Notice
            tone="error"
            role="alert"
            title="Couldn't open the Dashboard."
            action={
              <Button size="sm" onClick={() => retry(attempt + 1)}>
                Retry
              </Button>
            }
          >
            {source.error}
          </Notice>
        ) : (
          <Spinner label="Loading the Dashboard…" />
        )}
      </main>
    );
  return <Dashboard key={source.data} storageKey={source.data} {...props} />;
}

function Dashboard({
  storageKey,
  onConversation,
}: Navigation & { storageKey: string }) {
  const index = useProjectIndex();
  const { projects } = index;
  const { revision, autoRevision, accountRevision, refresh, refreshAll } =
    useUpdates();
  const planning = usePlan(storageKey);
  const connections = useFeeds();
  const [sources, showSources] = useState(false);
  const [layout, setLayout] = useState<Layout | null>(() => {
    try {
      return readLayout(storageKey);
    } catch {
      return null;
    }
  });
  const [error, setError] = useState("");
  const [draft, edit] = useState<Board | null>(null);
  // The editor replaces the controls that open it. When it closes, focus
  // goes back to Customize instead of falling to the page body.
  const customize = useRef<HTMLButtonElement>(null);
  const wasEditing = useRef(false);
  const editing = draft !== null;
  useEffect(() => {
    if (wasEditing.current && !editing) customize.current?.focus();
    wasEditing.current = editing;
  }, [editing]);
  const [target, highlight] = useState(-1);
  const date = useToday();
  function write(next: Layout) {
    try {
      localStorage.setItem(storageKey, JSON.stringify(next));
      setLayout(next);
      setError("");
      edit(null);
    } catch (e) {
      setError("Couldn't save your layout. " + workbenchErrorMessage(e));
    }
  }
  if (!layout)
    return (
      <main className="ui-page ui-page--index dash" aria-label="Dashboard">
        <Notice
          tone="error"
          role="alert"
          action={
            <Button size="sm" onClick={() => write(defaults())}>
              Restore starter views
            </Button>
          }
        >
          {error || "Couldn't load your saved views."}
        </Notice>
      </main>
    );
  const { views, active } = layout;
  const current = views.find((v) => v.id === active)!;
  const board = draft ?? current;
  function save(b: Board) {
    const next = { ...b, name: b.name.trim() };
    write({
      active: b.id,
      views: views.some((v) => v.id === b.id)
        ? views.map((v) => (v.id === b.id ? next : v))
        : [...views, next],
    });
  }
  function change(id: string, patch: Partial<Tile>) {
    const next = {
      ...board,
      tiles: board.tiles.map((t) => (t.id === id ? { ...t, ...patch } : t)),
    };
    if (draft) edit(next);
    else save(next);
  }
  const invalid =
    !board.name.trim() ||
    views.some(
      (v) =>
        v.id !== board.id &&
        v.name.toLowerCase() === board.name.trim().toLowerCase(),
    );
  const choose = (id: string) => write({ ...layout, active: id });
  const widths = fullWidths(board.tiles);
  const missing = board.projects.filter(
    (id) => !projects.some((p) => p.id === id),
  );
  const projectsPending = index.loading && !projects.length;
  const scope =
    board.projects.length > 1 ? "custom" : (board.projects[0] ?? "all");
  const scopeOptions = [
    { value: "all", label: "All projects" },
    ...(board.projects.length > 1
      ? [{ value: "custom", label: board.projects.length + " projects" }]
      : []),
    ...projects.map((p) => ({ value: p.id, label: p.name })),
  ];
  // A deleted project keeps its own option, so the picker never shows its ID.
  if (!scopeOptions.some((o) => o.value === scope))
    scopeOptions.push({
      value: scope,
      label: projectsPending ? "Loading projects…" : "Unavailable project",
    });
  const failing =
    (connections.error ? 1 : 0) +
    connections.feeds.filter((f) => f.error).length;
  const refreshEverything = () => {
    refreshAll();
    void index.refresh();
    connections.sync();
  };
  return (
    <main className="ui-page ui-page--index dash" aria-label="Dashboard">
      <PageHeader
        variant="compact"
        title="Dashboard"
        description={date}
        action={
          !draft && (
            <>
              <Button ref={customize} onClick={() => edit(current)}>
                Customize
              </Button>
              <WorkspaceMenu label="Dashboard options">
                <MenuItem onSelect={() => showSources(!sources)}>
                  {sources ? "Hide sources" : "Show sources"}
                </MenuItem>
                <MenuItem disabled={index.loading} onSelect={refreshEverything}>
                  Refresh
                </MenuItem>
                <MenuSeparator />
                <MenuItem
                  onSelect={() =>
                    edit({
                      ...board,
                      id: crypto.randomUUID(),
                      name: board.name.slice(0, 43) + " copy",
                      tiles: board.tiles.map((t) => ({
                        ...t,
                        id: crypto.randomUUID(),
                      })),
                    })
                  }
                >
                  Duplicate view
                </MenuItem>
                <MenuItem
                  onSelect={() =>
                    edit({
                      name: "New view",
                      id: crypto.randomUUID(),
                      tiles: [],
                      projects: [],
                    })
                  }
                >
                  New view
                </MenuItem>
              </WorkspaceMenu>
            </>
          )
        }
      />
      <ViewTabs
        views={views}
        active={active}
        choose={choose}
        hidden={!!draft}
        tools={
          <>
            {failing > 0 && !sources && (
              <button className={quiet} onClick={() => showSources(true)}>
                Sources · {failing}{" "}
                {failing === 1 ? "needs attention" : "need attention"}
              </button>
            )}
            <Select
              label="Dashboard projects"
              value={scope}
              options={scopeOptions}
              onChange={(id) =>
                save({ ...board, projects: id === "all" ? [] : [id] })
              }
            />
          </>
        }
      >
        {sources && (
          <Sources
            connections={connections}
            projects={projects}
            close={() => showSources(false)}
          />
        )}
        {[
          error,
          index.error,
          planning.error,
          !sources && connections.error,
        ].map(
          (e, i) =>
            e && (
              <Notice tone="error" role="alert" key={i}>
                {e}
              </Notice>
            ),
        )}
        {planning.reset && (
          <div>
            <button
              className={small}
              onClick={async () => {
                if (
                  await confirmDialog(
                    "Remove unreadable local dates and work blocks? Project action items will stay intact.",
                    {
                      title: "Reset schedule?",
                      confirmLabel: "Reset schedule",
                      destructive: true,
                    },
                  )
                )
                  planning.reset?.();
              }}
            >
              Reset schedule
            </button>
          </div>
        )}
        {draft && (
          <BoardEditor
            board={draft}
            set={edit}
            projects={projects}
            invalid={invalid}
            save={() => save(board)}
            cancel={() => edit(null)}
            remove={async () => {
              if (!views.some((v) => v.id === board.id)) {
                edit(null);
                return;
              }
              if (
                await confirmDialog(
                  "Remove this saved view? Your projects, action items and schedule will stay intact.",
                  {
                    title: `Delete ${board.name || "this view"}?`,
                    confirmLabel: "Delete view",
                    destructive: true,
                  },
                )
              ) {
                const rest = views.filter((v) => v.id !== board.id);
                write({ active: rest[0].id, views: rest });
              }
            }}
          />
        )}
        {missing.length > 0 && !index.loading && (
          <Notice tone="warning">
            Some selected projects are unavailable. Change the project selection
            in Customize.
          </Notice>
        )}
        {!index.loading && !index.error && !projects.length && !draft && (
          <EmptyState
            title="No projects yet."
            description="Open a project to see its work here."
            action={
              <Button
                size="sm"
                onClick={() => void router.navigate({ page: "project-index" })}
              >
                All projects
              </Button>
            }
          />
        )}
        {draft && !board.tiles.length && (
          <EmptyState compact title="Choose Add section to start this view." />
        )}
        <div className="dash-grid">
          {board.tiles.map((item, i) => {
            const [label] = modules[item.kind];
            const ids =
              item.scope === "follow"
                ? board.projects.length
                  ? board.projects
                  : ["all"]
                : [item.scope];
            const scoped = ids.includes("all")
              ? projects
              : projects.filter((p) => ids.includes(p.id));
            const props = {
              tile: item,
              projects: scoped,
              ids:
                ids.includes("all") || item.scope === "unfiled"
                  ? ids
                  : scoped.map((p) => p.id),
              revision,
              autoRevision,
              refresh,
            };
            const feeds = connections.feeds.filter(
              (f) => ids.includes("all") || ids.includes(f.projectId),
            );
            const pinned =
              item.scope === "follow"
                ? ""
                : item.scope === "all"
                  ? "All projects"
                  : item.scope === "unfiled"
                    ? "No project"
                    : (scoped[0]?.name ?? "Unavailable project");
            const wide = widths[i];
            return (
              <section
                className={
                  "ui-page-card dash-card" +
                  (wide ? " full" : "") +
                  (target === i ? " drop" : "")
                }
                aria-label={label}
                data-tile={i}
                key={item.id}
              >
                {draft && (
                  <TileEditor
                    item={item}
                    projects={projects}
                    change={(patch) => change(item.id, patch)}
                    index={i}
                    count={board.tiles.length}
                    reorder={(to) =>
                      edit({ ...board, tiles: move(board.tiles, i, to) })
                    }
                    remove={() =>
                      edit({
                        ...board,
                        tiles: board.tiles.filter((t) => t.id !== item.id),
                      })
                    }
                    highlight={highlight}
                  />
                )}
                <div className="dash-cardhead">
                  <h2>{label}</h2>
                  {item.kind === "usage" ? (
                    <span className="dash-pill">Account &amp; reviews</span>
                  ) : item.kind === "chats" && !draft ? (
                    <Scope
                      item={item}
                      projects={projects}
                      loading={projectsPending}
                      change={(patch) => change(item.id, patch)}
                    />
                  ) : pinned ? (
                    <span className="dash-pill">{pinned}</span>
                  ) : item.kind === "schedule" ? (
                    <span className="dash-meta">Local time</span>
                  ) : null}
                </div>
                <div
                  inert={!!draft}
                  className="dash-content"
                  key={JSON.stringify(ids)}
                >
                  {!ids.includes("all") &&
                  item.scope !== "unfiled" &&
                  !scoped.length &&
                  item.kind !== "usage" ? (
                    <EmptyState
                      compact
                      title={
                        index.loading
                          ? "Loading projects…"
                          : "Project unavailable."
                      }
                    />
                  ) : item.kind === "chats" ? (
                    <Conversations
                      {...props}
                      all={projects}
                      onConversation={onConversation}
                    />
                  ) : item.kind === "commits" ? (
                    <Commits {...props} />
                  ) : item.kind === "projects" ? (
                    <Projects {...props} />
                  ) : item.kind === "actions" ? (
                    <>
                      <Actions {...props} planning={planning} />
                      {feeds.flatMap((f) =>
                        f.issues
                          .slice(0, item.rows)
                          .map((issue) => (
                            <Row
                              key={issue.url}
                              title={issue.title}
                              meta={[
                                "GitHub",
                                f.label + " #" + issue.number,
                                scoped.find((p) => p.id === f.projectId)?.name,
                              ]
                                .filter(Boolean)
                                .join(" · ")}
                              onClick={() =>
                                void open(issue.url).catch(() =>
                                  notify("Couldn't open this issue."),
                                )
                              }
                            />
                          )),
                      )}
                    </>
                  ) : item.kind === "schedule" ? (
                    <Schedule
                      {...props}
                      planning={planning}
                      connections={connections}
                      onConversation={onConversation}
                    />
                  ) : item.kind === "usage" ? (
                    <Usage
                      revision={revision}
                      accountRevision={accountRevision}
                    />
                  ) : (
                    <Automations {...props} />
                  )}
                </div>
              </section>
            );
          })}
        </div>
      </ViewTabs>
    </main>
  );
}
