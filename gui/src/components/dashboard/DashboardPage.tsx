/** A lazy, cross-project view. The shell still owns guarded navigation.
 * Only presentation, local time blocks and due dates belong to Dashboard.
 * The page follows the Automations reference: ui/PageHeader with Customize
 * and a "⋯" menu for sources, refresh and new views; the view tabs
 * with the project scope beside them; then quiet cards on a grid.
 *
 * Customize arranges a copy of every view, so moving between view tabs keeps
 * all edits until Save layout writes them or Cancel drops them. The layout
 * sits beside the Customize panel; Board owns the grid and Customize the
 * panel. */
import { useEffect, useRef, useState } from "react";
import Select from "../../ui/Select";
import PageHeader from "../../ui/PageHeader";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import { Icon } from "../../ui/icons";
import { confirmDialog } from "../DialogService";
import WorkspaceMenu from "../WorkspaceMenu";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import useProjectIndex from "../../hooks/useProjectIndex";
import useToday from "../../hooks/useToday";
import { plural } from "../../lib/format";
import { router } from "../../lib/router";
import { couldnt } from "../../lib/workbenchError";
import {
  dashboardKey,
  defaults,
  move,
  readLayout,
  tile,
  type Board as View,
  type Kind,
  type Layout,
  type Tile,
} from "./layout";
import { useUpdates, useSource } from "./data";

import Board from "./Board";
import Customize, { type PanelFocus, type PanelTab } from "./Customize";
import type { SectionEnv } from "./Section";
import { usePlan } from "./plan";
import { useFeeds } from "./feeds";
import { useWeeklySetup } from "./useWeeklySetup";
import Sources from "./Sources";
import ViewTabs from "./ViewTabs";
import "./dashboard.css";
import "./customize.css";

type Navigation = {
  onConversation: (id: string) => void;
  /** Whether a layout being arranged has changes that aren't saved. */
  onDirtyChange?: (dirty: boolean) => void;
};

export default function DashboardPage(props: Navigation) {
  const [attempt, retry] = useState(0);
  const source = useSource("dashboard-location", attempt, dashboardKey);
  if (!source.data)
    return (
      <main className="ui-page dash" aria-label="Dashboard">
        {source.error ? (
          <Notice
            tone="error"
            role="alert"
            title="Couldn’t open the Dashboard."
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

const copyOf = (view: View): View => ({
  ...view,
  fitContent: undefined,
  id: crypto.randomUUID(),
  name: view.name.slice(0, 43) + " copy",
  tiles: view.tiles.map((t) => ({ ...t, id: crypto.randomUUID() })),
});
function blankView(views: View[]): View {
  const taken = new Set(views.map((v) => v.name.trim().toLowerCase()));
  let name = "New view";
  for (let n = 2; taken.has(name.toLowerCase()); n++) name = "New view " + n;
  return { id: crypto.randomUUID(), name, projects: [], tiles: [] };
}

function Dashboard({
  storageKey,
  onConversation,
  onDirtyChange,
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
  const [draft, setDraft] = useState<Layout | null>(null);
  const { start, recovery } = useWeeklySetup(storageKey, setLayout, setDraft);
  const [selected, setSelected] = useState<string | null>(null);
  const [panelTab, setPanelTab] = useState<PanelTab>("section");
  const [focus, setFocus] = useState<PanelFocus>({ target: "tabs", n: 0 });
  // The panel replaces the controls that open it. When it closes, focus
  // goes back to Customize instead of falling to the page body.
  const customize = useRef<HTMLButtonElement>(null);
  const wasEditing = useRef(false);
  // A section can ask for its sources from far down the page.
  const sourcesPanel = useRef<HTMLDivElement>(null);
  const [reveal, setReveal] = useState(0);
  useEffect(() => {
    if (reveal) sourcesPanel.current?.scrollIntoView?.({ block: "nearest" });
  }, [reveal]);
  const editing = draft !== null;
  // Countdowns and overdue marks turn over at midnight.
  useToday();
  useEffect(() => {
    if (wasEditing.current && !editing) customize.current?.focus();
    wasEditing.current = editing;
  }, [editing]);
  const dirty =
    editing && JSON.stringify(draft) !== JSON.stringify(layout ?? null);
  useEffect(() => {
    onDirtyChange?.(dirty);
    return () => onDirtyChange?.(false);
  }, [dirty, onDirtyChange]);
  function write(next: Layout) {
    try {
      localStorage.setItem(storageKey, JSON.stringify(next));
      setLayout(next);
      setError("");
      setDraft(null);
    } catch (e) {
      setError(couldnt("save your layout", e));
    }
  }
  if (!layout)
    return (
      <main className="ui-page dash" aria-label="Dashboard">
        <Notice
          tone="error"
          role="alert"
          action={
            <Button size="sm" onClick={() => write(defaults())}>
              Restore starter views
            </Button>
          }
        >
          {error || "Couldn’t load your saved views."}
        </Notice>
      </main>
    );
  const shown = draft ?? layout;
  const { views, active } = shown;
  const board = views.find((v) => v.id === active)!;
  const current = board.tiles.some((t) => t.id === selected)
    ? selected
    : (board.tiles[0]?.id ?? null);
  /** Open the panel on a copy of the layout and move focus into it. */
  function begin(
    next: Layout,
    tab: PanelTab = "section",
    target: PanelFocus["target"] = "tabs",
  ) {
    setDraft(next);
    setSelected(
      next.views.find((v) => v.id === next.active)?.tiles[0]?.id ?? null,
    );
    setPanelTab(tab);
    setFocus((f) => ({ target, n: f.n + 1 }));
  }
  const addView = (view: View) =>
    begin(
      { ...shown, active: view.id, views: [...views, view] },
      "view",
      "name",
    );
  /** Change the view being arranged. Pointer moves arrive faster than
   * renders, so each change applies to the latest draft. */
  const arrange = (fn: (view: View) => View) =>
    setDraft(
      (d) =>
        d && {
          ...d,
          views: d.views.map((v) =>
            v.id === d.active ? fn({ ...v, fitContent: undefined }) : v,
          ),
        },
    );
  function change(id: string, patch: Partial<Tile>) {
    const apply = (view: View) => ({
      ...view,
      tiles: view.tiles.map((t) => (t.id === id ? { ...t, ...patch } : t)),
    });
    if (draft) arrange(apply);
    else
      write({
        ...shown,
        views: views.map((v) => (v.id === board.id ? apply(v) : v)),
      });
  }
  const reorder = (id: string, to: number) => {
    arrange((view) => ({
      ...view,
      tiles: move(
        view.tiles,
        view.tiles.findIndex((t) => t.id === id),
        to,
      ),
    }));
    setSelected(id);
  };
  function remove(id: string) {
    const at = board.tiles.findIndex((t) => t.id === id);
    setSelected((board.tiles[at + 1] ?? board.tiles[at - 1])?.id ?? null);
    arrange((view) => ({
      ...view,
      tiles: view.tiles.filter((t) => t.id !== id),
    }));
  }
  function add(kind: Kind) {
    const item = tile(kind);
    arrange((view) => {
      const after = view.tiles.findIndex((t) => t.id === current);
      const tiles = view.tiles.slice();
      tiles.splice(after < 0 ? tiles.length : after + 1, 0, item);
      return { ...view, tiles };
    });
    setSelected(item.id);
  }
  const taken = (view: View) =>
    !view.name.trim() ||
    views.some(
      (v) =>
        v.id !== view.id &&
        v.name.trim().toLowerCase() === view.name.trim().toLowerCase(),
    );
  const invalid = views.some(taken);
  const choose = (id: string) =>
    draft
      ? setDraft({ ...draft, active: id })
      : write({ ...layout, active: id });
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
  const env: SectionEnv = {
    board,
    projects,
    loading: index.loading,
    revision,
    autoRevision,
    accountRevision,
    refresh,
    planning,
    connections,
    onConversation,
    change,
    setup: (item, session) => start(board.id, item, session),
    showSources: () => {
      showSources(true);
      setReveal((n) => n + 1);
    },
    customize: (id) => {
      begin(layout);
      setSelected(id);
    },
  };
  const grid = (
    <Board
      env={env}
      arranging={editing}
      selected={current}
      select={setSelected}
      reorder={reorder}
      remove={remove}
      addSection={() => {
        setPanelTab("add");
        setFocus((f) => ({ target: "tabs", n: f.n + 1 }));
      }}
    />
  );
  return (
    <main className="ui-page dash" aria-label="Dashboard">
      <PageHeader
        variant="compact"
        title="Dashboard"
        action={
          editing ? (
            <>
              <span className="dash-meta" role="status">
                {dirty ? "Unsaved changes" : ""}
              </span>
              <Button onClick={() => setDraft(null)}>Cancel</Button>
              <Button
                variant="primary"
                disabled={invalid || !board.tiles.length}
                onClick={() =>
                  draft &&
                  write({
                    ...draft,
                    sized: true,
                    views: draft.views.map((v) => ({
                      ...v,
                      name: v.name.trim(),
                    })),
                  })
                }
              >
                Save layout
              </Button>
            </>
          ) : (
            <>
              <Button ref={customize} onClick={() => begin(layout)}>
                Customize
              </Button>
              <WorkspaceMenu label="More actions">
                <MenuItem onSelect={() => showSources(!sources)}>
                  {sources ? "Hide sources" : "Show sources"}
                </MenuItem>
                <MenuItem disabled={index.loading} onSelect={refreshEverything}>
                  Refresh
                </MenuItem>
                <MenuSeparator />
                <MenuItem onSelect={() => addView(copyOf(board))}>
                  Duplicate view
                </MenuItem>
                <MenuItem onSelect={() => addView(blankView(views))}>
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
        tools={
          editing ? (
            <Button
              size="sm"
              variant="quiet"
              onClick={() => addView(blankView(views))}
            >
              <Icon name="plus" />
              New view
            </Button>
          ) : (
            <>
              {failing > 0 && !sources && (
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={() => showSources(true)}
                >
                  Sources · {plural(failing, "needs", "need")} attention
                </Button>
              )}
              <Select
                size="sm"
                className="max-w-64"
                label="Dashboard projects"
                value={scope}
                options={scopeOptions}
                onChange={(id) =>
                  write({
                    ...layout,
                    views: views.map((v) =>
                      v.id === board.id
                        ? { ...v, projects: id === "all" ? [] : [id] }
                        : v,
                    ),
                  })
                }
              />
            </>
          )
        }
      >
        {sources && !editing && (
          <div ref={sourcesPanel}>
            <Sources
              connections={connections}
              projects={projects}
              close={() => showSources(false)}
            />
          </div>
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
        {recovery}
        {planning.reset && (
          <div>
            <Button
              size="sm"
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
            </Button>
          </div>
        )}
        {missing.length > 0 && !index.loading && (
          <Notice tone="warning">
            Some selected projects are unavailable. Change the project selection
            in Customize.
          </Notice>
        )}
        {!index.loading &&
          !index.error &&
          !projects.length &&
          !editing &&
          !missing.length && (
            <EmptyState
              title="No projects yet."
              action={
                <Button
                  size="sm"
                  onClick={() =>
                    void router.navigate({ page: "project-index" })
                  }
                >
                  All projects
                </Button>
              }
            />
          )}
        {editing ? (
          <div className="dash-arrange">
            {grid}
            <Customize
              board={board}
              views={views}
              projects={projects}
              loading={index.loading}
              selected={current}
              tab={panelTab}
              setTab={setPanelTab}
              focus={focus}
              invalid={taken(board)}
              setBoard={(next) => arrange(() => next)}
              change={change}
              reorder={reorder}
              remove={remove}
              add={add}
              duplicate={() => addView(copyOf(board))}
              deleteView={() => {
                const rest = views.filter((v) => v.id !== board.id);
                setDraft({ ...shown, active: rest[0].id, views: rest });
                setPanelTab("section");
              }}
            />
          </div>
        ) : (
          grid
        )}
      </ViewTabs>
    </main>
  );
}
