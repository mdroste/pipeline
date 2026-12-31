/** The Dashboard grid. Sections span one or both columns and one to three
 * rows. A fresh Today fits its contents until it is arranged. While arranging, each section
 * is a select target that can be dragged, with a remove button and resize
 * handles; its contents stay inert. The corner handle is the keyboard's way
 * to resize, and the Customize panel's buttons do the rest. */
import IconButton from "../../ui/IconButton";
import SectionHeading from "../../ui/SectionHeading";
import Tag from "../../ui/Tag";
import { Icon } from "../../ui/icons";
import { heightOf, modules, sizeLabel, type Tile } from "./layout";
import { useArrange, type Edge } from "./arrange";
import {
  scopeOf,
  sectionTag,
  SectionBody,
  SectionHead,
  type SectionEnv,
} from "./Section";

const edges: Edge[] = ["left", "right", "bottom"];

export default function Board({
  env,
  arranging,
  selected,
  select,
  reorder,
  remove,
  addSection,
}: {
  env: SectionEnv;
  arranging: boolean;
  selected: string | null;
  select: (id: string) => void;
  reorder: (id: string, to: number) => void;
  remove: (id: string) => void;
  addSection: () => void;
}) {
  const { tiles } = env.board;
  const arrange = useArrange({ tiles, reorder, change: env.change, select });
  const moving = tiles.find((t) => t.id === arrange.moving);
  const card = (item: Tile) => {
    const label = modules[item.kind];
    const { ids } = scopeOf(item, env.board, env.projects);
    const style = {
      gridColumn: item.wide ? "1 / -1" : undefined,
      gridRow: "span " + heightOf(item),
    };
    const body = <SectionBody item={item} env={env} />;
    if (!arranging)
      return (
        <section
          className="ui-page-card dash-card"
          aria-label={label}
          key={item.id}
          style={style}
        >
          <SectionHead item={item} env={env} />
          <div className="dash-content" key={JSON.stringify(ids)}>
            {body}
          </div>
        </section>
      );
    const tag = sectionTag(item, env);
    const on = item.id === selected;
    return (
      <section
        className={
          "ui-page-card dash-card dash-arranged" +
          (on ? " selected" : "") +
          (item.id === arrange.moving ? " moving" : "")
        }
        aria-label={label}
        data-tile-id={item.id}
        key={item.id}
        style={style}
      >
        <button
          type="button"
          className="dash-pick"
          aria-label={"Select " + label}
          aria-pressed={on}
          onClick={() => select(item.id)}
          onPointerDown={(e) => arrange.press(e, item.id)}
        />
        <div className="dash-arrangehead">
          <Icon name="grip" size="md" className="dash-grip" />
          <SectionHeading level={2} className="min-w-0 truncate">
            {label}
          </SectionHeading>
          {tag && <Tag>{tag}</Tag>}
          <IconButton
            label={"Remove " + label}
            size="sm"
            onClick={() => remove(item.id)}
          >
            <Icon name="close" />
          </IconButton>
        </div>
        <div inert className="dash-content" key={JSON.stringify(ids)}>
          {body}
        </div>
        {edges.map((edge) => (
          <span
            key={edge}
            aria-hidden="true"
            className={"dash-handle " + edge}
            onPointerDown={(e) => arrange.resize(e, item.id, edge)}
          />
        ))}
        <button
          type="button"
          className="dash-handle corner"
          aria-label={"Resize " + label + ". Arrow keys change its size."}
          onPointerDown={(e) => arrange.resize(e, item.id, "corner")}
          onKeyDown={(e) => arrange.keys(e, item)}
        >
          <svg viewBox="0 0 12 12" aria-hidden="true">
            <path d="M10.5 4.5l-6 6M10.5 8l-2.5 2.5" />
          </svg>
        </button>
        {item.id === arrange.sizing && (
          <span className="dash-size">{sizeLabel(item)}</span>
        )}
      </section>
    );
  };
  const fit =
    !arranging && env.board.id === "Today" && env.board.fitContent === true;
  // With no project, the page already invites setup. Keep global work,
  // including calendar entries, pending automations and unfiled chats.
  const blank =
    fit &&
    !env.loading &&
    !env.projects.length &&
    !env.board.projects.length &&
    !env.connections.feeds.length;
  const grid = (
    <div className="dash-grid" data-fit={fit || undefined}>
      {tiles.map((item) =>
        blank && item.kind === "actions" && item.scope === "follow"
          ? null
          : card(item),
      )}
    </div>
  );
  if (!arranging) return grid;
  return (
    <div className="dash-canvas" data-arrange>
      {grid}
      <button
        type="button"
        className="dash-add"
        data-tile-id="end"
        onClick={addSection}
      >
        <Icon name="plus" size="md" />
        Add a section
      </button>
      {moving && arrange.ghost && (
        <div
          className="dash-ghost"
          aria-hidden="true"
          style={{ left: arrange.ghost.x, top: arrange.ghost.y }}
        >
          <Icon name="grip" size="md" />
          {modules[moving.kind]}
        </div>
      )}
    </div>
  );
}
