/** A lazy, cross-project view. The shell still owns guarded navigation.
 * Only presentation, local time blocks and due dates belong to Dashboard. */
import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-shell";
import { Icon } from "../../ui/icons";
import Select from "../../ui/Select";
import SegmentedControl from "../../ui/SegmentedControl";
import { confirmDialog, notify } from "../DialogService";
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
import { Action, Row, small, quiet } from "./Rows";
import { Automations, Commits, Conversations, Projects } from "./Research";
import { BoardEditor, Scope, TileEditor } from "./Editor";
import Actions from "./Actions";
import Usage from "./Usage";
import Schedule from "./Schedule";
import { usePlan } from "./plan";
import { useFeeds } from "./feeds";
import Sources from "./Sources";
import "./dashboard.css";

type Navigation = { onConversation: (id: string) => void };
export default function DashboardPage(props: Navigation) {
  const [attempt, retry] = useState(0);
  const source = useSource("dashboard-location", attempt, dashboardKey);
  if (!source.data)
    return (
      <div className="dash-empty">
        {source.error ? (
          <>
            <p role="alert">{source.error}</p>
            <button className={small} onClick={() => retry(attempt + 1)}>
              Try again
            </button>
          </>
        ) : (
          "Loading Dashboard…"
        )}
      </div>
    );
  return <Dashboard key={source.data} storageKey={source.data} {...props} />;
}

function Dashboard({
  storageKey,
  onConversation,
}: Navigation & { storageKey: string }) {
  const index = useProjectIndex();
  const { projects } = index;
  const { revision, autoRevision, refresh } = useUpdates();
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
  const [target, highlight] = useState(-1);
  const [now, clock] = useState(() => new Date());
  useEffect(() => {
    const timer = setInterval(() => clock(new Date()), 30000);
    return () => clearInterval(timer);
  }, []);
  function write(next: Layout) {
    try {
      localStorage.setItem(storageKey, JSON.stringify(next));
      setLayout(next);
      setError("");
      edit(null);
    } catch (e) {
      setError("Could not save your layout. " + workbenchErrorMessage(e));
    }
  }
  if (!layout)
    return (
      <div className="dash-empty">
        <p role="alert">{error || "Could not load your saved views."}</p>
        <button className={small} onClick={() => write(defaults())}>
          Restore starter views
        </button>
      </div>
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
  const options = views.map((v) => ({ value: v.id, label: v.name }));
  const widths = fullWidths(board.tiles);
  const missing = board.projects.filter(
    (id) => !projects.some((p) => p.id === id),
  );
  const hasErrors = connections.error || connections.feeds.some((f) => f.error);
  const displayDate = now.toLocaleDateString(undefined, {
    weekday: "long",
    month: "long",
    day: "numeric",
  });
  const refreshAll = () => {
    refresh();
    void index.refresh();
    connections.sync();
  };
  return (
    <div className="dash" role="region" aria-label="Dashboard">
      <div className="dash-bar">
        <div className="dash-tools">
          <Icon name="grid" />
          <h1>Dashboard</h1>
          {!draft && (
            <Select
              label="Dashboard projects"
              value={
                board.projects.length > 1
                  ? "custom"
                  : (board.projects[0] ?? "all")
              }
              placeholder="Unavailable project"
              options={[
                { value: "all", label: "All projects" },
                ...(board.projects.length > 1
                  ? [
                      {
                        value: "custom",
                        label: board.projects.length + " projects",
                      },
                    ]
                  : []),
                ...projects.map((p) => ({ value: p.id, label: p.name })),
              ]}
              onChange={(id) =>
                save({ ...board, projects: id === "all" ? [] : [id] })
              }
            />
          )}
        </div>
        <div className="dash-tools">
          <button
            className={quiet}
            aria-expanded={sources}
            onClick={() => showSources(!sources)}
          >
            <Icon name="link" />
            Connections{hasErrors ? " · Check connection" : ""}
          </button>
          <button
            className={quiet}
            onClick={refreshAll}
            disabled={index.loading}
          >
            Refresh
          </button>
          {!draft && (
            <button className={small} onClick={() => edit(current)}>
              <Icon name="settings" />
              Customize
            </button>
          )}
        </div>
      </div>
      <div className="dash-body">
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
              <p className="dash-error" role="alert" key={i}>
                {e}
              </p>
            ),
        )}
        {planning.reset && (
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
        )}
        {draft ? (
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
                    title: "Delete view?",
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
        ) : (
          <div className="dash-heading">
            <h2>
              {board.name !== board.id
                ? board.name
                : board.id === "Today"
                  ? displayDate
                  : board.id === "Activity"
                    ? "Recent activity"
                    : board.id === "Discovery"
                      ? "Research discovery"
                      : board.name}
            </h2>
            <div className="dash-tools">
              {views.length <= 4 && views.every((v) => v.name.length <= 18) ? (
                <SegmentedControl
                  label="Saved views"
                  value={active}
                  options={options}
                  onChange={choose}
                />
              ) : (
                <Select
                  label="Saved views"
                  value={active}
                  options={options}
                  onChange={choose}
                />
              )}
              <Action
                label="Duplicate view"
                icon="copy"
                onClick={() =>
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
              />
              <Action
                label="New view"
                icon="plus"
                onClick={() =>
                  edit({
                    name: "New view",
                    id: crypto.randomUUID(),
                    tiles: [],
                    projects: [],
                  })
                }
              />
            </div>
          </div>
        )}
        {missing.length > 0 && !index.loading && (
          <p className="dash-error">
            Some selected projects are unavailable. Change the project selection
            in Customize.
          </p>
        )}
        {!index.loading && !index.error && !projects.length && !draft && (
          <div className="dash-tools dash-welcome">
            <span>Open a project to see its work here.</span>
            <button
              className={small}
              onClick={() => void router.navigate({ page: "project-index" })}
            >
              All projects
            </button>
          </div>
        )}
        {draft && !board.tiles.length && (
          <p className="dash-empty">Choose Add module to start this view.</p>
        )}
        <div className="dash-grid">
          {board.tiles.map((item, i) => {
            const [label, icon] = modules[item.kind];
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
                  "dash-card" +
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
                  <h3>
                    <Icon name={icon} />
                    {label}
                  </h3>
                  {item.kind === "usage" ? (
                    <span className="dash-pill">Account &amp; reviews</span>
                  ) : item.kind === "chats" && !draft ? (
                    <Scope
                      item={item}
                      projects={projects}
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
                    <p className="dash-empty">
                      {index.loading ? "Loading…" : "Project unavailable."}
                    </p>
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
                                  notify("Could not open this issue."),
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
                    <Usage revision={revision} />
                  ) : (
                    <Automations {...props} />
                  )}
                </div>
              </section>
            );
          })}
        </div>
      </div>
    </div>
  );
}
