/** Edit a copy of the layout. Pointer capture works with Tauri's native file
 * drop handler, and the move buttons give keyboard users the same ordering.
 * Opening the editor moves focus to the view name; the page returns it. */
import Notice from "../../ui/Notice";
import { useEffect, useRef, useState, type PointerEvent } from "react";
import Select from "../../ui/Select";
import { Icon } from "../../ui/icons";
import { Action, small, quiet, primary } from "./Rows";
import {
  isStarter,
  modules,
  starter,
  tile,
  type Tile,
  type Board,
  type Kind,
} from "./layout";
import type { Project } from "./data";
export function BoardEditor({
  board,
  set,
  save,
  cancel,
  remove,
  projects,
  invalid,
}: {
  board: Board;
  set: (b: Board) => void;
  save: () => void;
  cancel: () => void;
  remove: () => void;
  projects: Project[];
  invalid: boolean;
}) {
  const name = useRef<HTMLInputElement>(null);
  useEffect(() => name.current?.focus(), []);
  return (
    <div className="dash-card dash-editor">
      <div className="dash-tools">
        <input
          ref={name}
          className="ui-input"
          aria-label="View name"
          maxLength={50}
          value={board.name}
          onChange={(e) => set({ ...board, name: e.target.value })}
        />
        <Select
          label="Add section"
          value=""
          placeholder="Add section"
          options={Object.entries(modules).map(([value, [label]]) => ({
            value,
            label,
          }))}
          onChange={(k) =>
            set({ ...board, tiles: [tile(k as Kind), ...board.tiles] })
          }
        />
        {isStarter(board.id) ? (
          <button className={quiet} onClick={() => set(starter(board.id))}>
            Restore starter layout
          </button>
        ) : (
          <button className={quiet} onClick={remove}>
            Delete view
          </button>
        )}
        <div className="dash-tools ml-auto">
          <button className={small} onClick={cancel}>
            Cancel
          </button>
          <button
            className={primary}
            disabled={invalid || !board.tiles.length}
            onClick={save}
          >
            Save layout
          </button>
        </div>
      </div>
      {invalid && (
        <Notice tone="error" role="alert">
          Give this view a unique name.
        </Notice>
      )}
      <div className="dash-tools">
        <span className="dash-meta">Show projects</span>
        <button
          className={small}
          aria-pressed={!board.projects.length}
          onClick={() => set({ ...board, projects: [] })}
        >
          All projects
        </button>
        <Select
          label="Include project"
          value=""
          placeholder="Add project…"
          options={projects
            .filter((p) => !board.projects.includes(p.id))
            .map((p) => ({ label: p.name, value: p.id }))}
          disabled={!projects.some((p) => !board.projects.includes(p.id))}
          onChange={(id) =>
            set({ ...board, projects: [...board.projects, id] })
          }
        />
        {board.projects.map((id) => (
          <button
            className={small}
            key={id}
            onClick={() =>
              set({
                ...board,
                projects: board.projects.filter((p) => p !== id),
              })
            }
          >
            {projects.find((p) => p.id === id)?.name ?? "Unavailable project"}{" "}
            <Icon name="close" className="h-3.5 w-3.5" />
          </button>
        ))}
      </div>
    </div>
  );
}
export function Scope({
  item,
  projects,
  change,
  loading = false,
}: {
  item: Tile;
  projects: Project[];
  change: (change: Partial<Tile>) => void;
  /** The project list has not arrived yet, so no project is unavailable. */
  loading?: boolean;
}) {
  const options = [
    { label: "Use this view's projects", value: "follow" },
    { label: "All projects", value: "all" },
    ...(item.kind === "chats"
      ? [{ label: "No project", value: "unfiled" }]
      : []),
    ...projects.map((p) => ({ label: p.name, value: p.id })),
  ];
  // A deleted project keeps its own option, so the picker never shows its ID.
  if (!options.some((o) => o.value === item.scope))
    options.push({
      label: loading ? "Loading projects…" : "Unavailable project",
      value: item.scope,
    });
  return (
    <Select
      label={modules[item.kind][0] + " scope"}
      value={item.scope}
      options={options}
      onChange={(scope) => change({ scope })}
    />
  );
}
export function TileEditor({
  item,
  projects,
  change,
  index,
  count,
  reorder,
  remove,
  highlight,
}: {
  item: Tile;
  projects: Project[];
  change: (patch: Partial<Tile>) => void;
  index: number;
  count: number;
  reorder: (to: number) => void;
  remove: () => void;
  highlight: (n: number) => void;
}) {
  const [drag, setDrag] = useState(false);
  const name = modules[item.kind][0];
  const target = (e: PointerEvent) =>
    Number(
      document
        .elementFromPoint(e.clientX, e.clientY)
        ?.closest<HTMLElement>("[data-tile]")?.dataset.tile ?? -1,
    );
  function release() {
    setDrag(false);
    highlight(-1);
  }
  return (
    <div className="dash-tools dash-edit">
      <span
        className="dash-grip"
        aria-hidden="true"
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          setDrag(true);
        }}
        onPointerMove={(e) => {
          if (drag) highlight(target(e));
        }}
        onPointerUp={(e) => {
          if (drag) {
            reorder(target(e));
            release();
          }
        }}
        onLostPointerCapture={release}
      >
        <Icon name="grip" />
      </span>
      <Action
        label={"Move " + name + " earlier"}
        icon="arrow-up"
        disabled={!index}
        onClick={() => reorder(index - 1)}
      />
      <Action
        label={"Move " + name + " later"}
        icon="arrow-down"
        disabled={index === count - 1}
        onClick={() => reorder(index + 1)}
      />
      <Action
        label={item.wide ? "Regular width" : "Full width"}
        icon={item.wide ? "columns" : "grid"}
        onClick={() => change({ wide: !item.wide })}
      />
      {item.kind !== "usage" && (
        <>
          <Scope item={item} projects={projects} change={change} />
          <Select
            label={name + " rows"}
            value={String(item.rows)}
            options={[3, 5, 10].map((n) => ({
              value: String(n),
              label: n + " rows",
            }))}
            onChange={(rows) => change({ rows: Number(rows) })}
          />
        </>
      )}
      {(item.runFilter || item.query || item.archived) && (
        <button
          className={quiet}
          onClick={() =>
            change({
              query: undefined,
              archived: undefined,
              runFilter: undefined,
            })
          }
        >
          Clear filters
        </button>
      )}
      <Action label={"Remove " + name} icon="close" onClick={remove} />
    </div>
  );
}
