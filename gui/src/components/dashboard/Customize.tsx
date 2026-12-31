/** The panel beside the layout while arranging a view. Section changes the
 * selected section's projects, size and position; Add section lists every
 * kind of section; View holds the name, the view's projects and the view
 * actions. Every change edits the page's draft until Save layout. The panel
 * repeats the pointer moves as buttons, so the keyboard can do them all. */
import { useEffect, useId, useRef, useState, type RefObject } from "react";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import EmptyState from "../../ui/EmptyState";
import Field from "../../ui/Field";
import IconButton from "../../ui/IconButton";
import SectionHeading from "../../ui/SectionHeading";
import SegmentedControl from "../../ui/SegmentedControl";
import Select from "../../ui/Select";
import Tabs from "../../ui/Tabs";
import TextField from "../../ui/TextField";
import { Icon } from "../../ui/icons";
import {
  heightOf,
  isStarter,
  modules,
  rowsFor,
  sizeLabel,
  starter,
  isFiltered,
  type Board,
  type Height,
  type Kind,
  type Tile,
} from "./layout";
import type { Project } from "./data";
import { about, groups } from "./catalog";
import KindSettings from "./KindSettings";

export type PanelTab = "section" | "add" | "view";
/** A request to move focus into the panel, numbered so it can repeat. */
export type PanelFocus = { target: "tabs" | "name"; n: number };

export function Scope({
  item,
  board,
  projects,
  change,
  loading = false,
  id,
  labelledBy,
  size,
  className,
}: {
  item: Tile;
  board: Board;
  projects: Project[];
  change: (change: Partial<Tile>) => void;
  /** The project list has not arrived yet, so no project is unavailable. */
  loading?: boolean;
  id?: string;
  labelledBy?: string;
  size?: "sm";
  className?: string;
}) {
  const names = board.projects.length
    ? board.projects.map(
        (id) =>
          projects.find((p) => p.id === id)?.name ??
          (loading ? "Loading projects…" : "Unavailable project"),
      )
    : projects.map((p) => p.name);
  const follows =
    names.join(", ") || (loading ? "Loading projects…" : "All projects");
  const options = [
    {
      label: "Follow view",
      value: "follow",
      description: "Changes with the view’s project selection.",
    },
    {
      label: "All projects",
      value: "all",
      description: "Always show all projects, even when the view changes.",
    },
    ...(item.kind === "chats" ? [{ label: "Unfiled", value: "unfiled" }] : []),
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
      size={size}
      id={id}
      className={className}
      label={labelledBy ? undefined : modules[item.kind] + " scope"}
      labelledBy={labelledBy}
      tooltip={
        item.scope === "follow"
          ? "Follow view · " + follows
          : options.find((o) => o.value === item.scope)?.label
      }
      value={item.scope}
      options={options}
      onChange={(scope) => change({ scope })}
    />
  );
}

export default function Customize({
  board,
  views,
  projects,
  loading,
  selected,
  tab,
  setTab,
  focus,
  invalid,
  setBoard,
  change,
  reorder,
  remove,
  add,
  duplicate,
  deleteView,
}: {
  board: Board;
  views: Board[];
  projects: Project[];
  loading: boolean;
  selected: string | null;
  tab: PanelTab;
  setTab: (tab: PanelTab) => void;
  focus: PanelFocus;
  /** The view's name is empty or used by another view. */
  invalid: boolean;
  setBoard: (board: Board) => void;
  change: (id: string, patch: Partial<Tile>) => void;
  reorder: (id: string, to: number) => void;
  remove: (id: string) => void;
  add: (kind: Kind) => void;
  duplicate: () => void;
  deleteView: () => void;
}) {
  const panel = useRef<HTMLElement>(null);
  const name = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (focus.target === "name") name.current?.focus();
    else
      panel.current
        ?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]')
        ?.focus();
  }, [focus]);
  return (
    <aside className="dash-panel" aria-label="Customize" ref={panel}>
      <Tabs
        label="Customize"
        value={tab}
        onChange={setTab}
        tabs={[
          { value: "section", label: "Section" },
          { value: "add", label: "Add section" },
          { value: "view", label: "View" },
        ]}
        panelClassName="dash-panel-body"
      >
        {tab === "section" ? (
          <SectionSettings
            board={board}
            item={board.tiles.find((t) => t.id === selected)}
            projects={projects}
            loading={loading}
            change={change}
            reorder={reorder}
            remove={remove}
          />
        ) : tab === "add" ? (
          <Library add={add} />
        ) : (
          <ViewSettings
            key={board.id}
            board={board}
            views={views}
            projects={projects}
            loading={loading}
            invalid={invalid}
            nameRef={name}
            setBoard={setBoard}
            duplicate={duplicate}
            deleteView={deleteView}
          />
        )}
      </Tabs>
    </aside>
  );
}

function SectionSettings({
  board,
  item,
  projects,
  loading,
  change,
  reorder,
  remove,
}: {
  board: Board;
  item: Tile | undefined;
  projects: Project[];
  loading: boolean;
  change: (id: string, patch: Partial<Tile>) => void;
  reorder: (id: string, to: number) => void;
  remove: (id: string) => void;
}) {
  const id = useId();
  if (!item) return <EmptyState title="Select a section to change it." />;
  const label = modules[item.kind];
  const index = board.tiles.indexOf(item);
  const height = heightOf(item);
  const filtered = isFiltered(item);
  return (
    <div className="dash-panel-stack">
      <SectionHeading level={3}>{label}</SectionHeading>
      {item.kind !== "usage" && (
        <Field label="Projects">
          {(field) => (
            <Scope
              id={field.id}
              className="w-full"
              board={board}
              item={item}
              projects={projects}
              loading={loading && !projects.length}
              labelledBy={field.labelId}
              change={(patch) => change(item.id, patch)}
            />
          )}
        </Field>
      )}
      <KindSettings item={item} change={(patch) => change(item.id, patch)} />
      <div className="ui-field">
        <span className="ui-field-label" id={id + "size"}>
          Size
        </span>
        <div className="dash-sizes" role="group" aria-labelledby={id + "size"}>
          {([1, 2, 3] as Height[]).flatMap((rows) =>
            [false, true].map((wide) => {
              const size = { wide, rows: rowsFor(rows) };
              const inside = rows <= height && (!wide || item.wide);
              return (
                <button
                  key={rows + String(wide)}
                  type="button"
                  className={"dash-cell" + (inside ? " filled" : "")}
                  aria-label={sizeLabel(size).replace(" · ", ", ")}
                  aria-pressed={rows === height && wide === item.wide}
                  onClick={() => change(item.id, size)}
                />
              );
            }),
          )}
        </div>
      </div>
      <div className="dash-position">
        <span className="ui-field-label">Position</span>
        <Button
          size="sm"
          disabled={index <= 0}
          onClick={() => reorder(item.id, index - 1)}
        >
          <Icon name="arrow-up" />
          Earlier
        </Button>
        <Button
          size="sm"
          disabled={index === board.tiles.length - 1}
          onClick={() => reorder(item.id, index + 1)}
        >
          <Icon name="arrow-down" />
          Later
        </Button>
      </div>
      {filtered && (
        <div className="dash-filtered">
          <span>Filtered</span>
          <Button
            size="sm"
            variant="quiet"
            onClick={() =>
              change(item.id, {
                query: undefined,
                archived: undefined,
                runFilter: undefined,
              })
            }
          >
            Clear filters
          </Button>
        </div>
      )}
      <div className="dash-panel-foot">
        <Button
          size="sm"
          variant="quiet"
          className="text-danger"
          onClick={() => remove(item.id)}
        >
          Remove section
        </Button>
      </div>
    </div>
  );
}

function Library({ add }: { add: (kind: Kind) => void }) {
  const [query, setQuery] = useState("");
  const words = query.trim().toLowerCase();
  const shown = groups
    .map((group) => ({
      ...group,
      kinds: group.kinds.filter(
        (kind) =>
          !words ||
          (modules[kind] + " " + about[kind]).toLowerCase().includes(words),
      ),
    }))
    .filter((group) => group.kinds.length);
  return (
    <div className="dash-panel-stack">
      <TextField
        label="Find a section"
        hideLabel
        type="search"
        placeholder="Find a section"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      {shown.length ? (
        shown.map((group) => (
          <section key={group.label} aria-label={group.label}>
            <SectionHeading level={3} look="label" className="mb-1">
              {group.label}
            </SectionHeading>
            <ul className="dash-library">
              {group.kinds.map((kind) => (
                <li key={kind}>
                  <span className="dash-library-copy">
                    <strong>{modules[kind]}</strong>
                    <span>{about[kind]}</span>
                  </span>
                  <IconButton
                    label={"Add " + modules[kind]}
                    size="sm"
                    onClick={() => add(kind)}
                  >
                    <Icon name="plus" />
                  </IconButton>
                </li>
              ))}
            </ul>
          </section>
        ))
      ) : (
        <EmptyState compact title="No matches." />
      )}
    </div>
  );
}

function ViewSettings({
  board,
  views,
  projects,
  loading,
  invalid,
  nameRef,
  setBoard,
  duplicate,
  deleteView,
}: {
  board: Board;
  views: Board[];
  projects: Project[];
  loading: boolean;
  invalid: boolean;
  nameRef: RefObject<HTMLInputElement | null>;
  setBoard: (board: Board) => void;
  duplicate: () => void;
  deleteView: () => void;
}) {
  const [choosing, setChoosing] = useState(board.projects.length > 0);
  const choices = [
    ...projects.map((p) => ({ id: p.id, name: p.name })),
    // A saved project that no longer exists stays listed so it can be cleared.
    ...board.projects
      .filter((id) => !projects.some((p) => p.id === id))
      .map((id) => ({
        id,
        name: loading ? "Loading projects…" : "Unavailable project",
      })),
  ];
  return (
    <div className="dash-panel-stack">
      <TextField
        ref={nameRef}
        label="View name"
        maxLength={50}
        value={board.name}
        error={invalid ? "Give this view a unique name." : undefined}
        onChange={(e) => setBoard({ ...board, name: e.target.value })}
      />
      <div className="ui-field">
        <span className="ui-field-label">Projects in this view</span>
        <SegmentedControl
          label="Projects in this view"
          value={choosing ? "some" : "all"}
          options={[
            { value: "all", label: "All projects" },
            { value: "some", label: "Selected projects" },
          ]}
          onChange={(value) => {
            setChoosing(value === "some");
            if (value === "all") setBoard({ ...board, projects: [] });
          }}
        />
        {choosing && (
          <div className="dash-projects">
            {choices.map((p) => (
              <Checkbox
                key={p.id}
                label={p.name}
                checked={board.projects.includes(p.id)}
                onChange={(on) =>
                  setBoard({
                    ...board,
                    projects: on
                      ? [...board.projects, p.id]
                      : board.projects.filter((id) => id !== p.id),
                  })
                }
              />
            ))}
          </div>
        )}
      </div>
      <div className="dash-panel-foot">
        <Button size="sm" onClick={duplicate}>
          Duplicate view
        </Button>
        {isStarter(board.id) ? (
          <Button
            size="sm"
            onClick={() => setBoard({ ...starter(board.id), name: board.name })}
          >
            Restore starter layout
          </Button>
        ) : (
          <Button
            size="sm"
            variant="quiet"
            className="text-danger"
            disabled={views.length < 2}
            onClick={deleteView}
          >
            Delete view
          </Button>
        )}
      </div>
    </div>
  );
}
