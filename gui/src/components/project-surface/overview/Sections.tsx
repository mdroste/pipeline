// Small summaries open the same retained detail panels from every layout.
import { Icon, type IconName } from "../../../ui/icons";
import type { PickUpTile } from "../../../lib/project-overview/pickup";
import OverviewAttention from "../OverviewAttention";
import OverviewWorkingSet from "../OverviewWorkingSet";
import { OverviewStatus } from "../map/OverviewPaper";
import type { LayoutProps } from "./useOverviewData";

export const tileIcons: Record<PickUpTile["id"], IconName> = {
  file: "file",
  code: "code",
  paper: "manuscript",
  version: "book",
  conversation: "assistant",
};

export function PaperTools({
  model,
  project,
  open,
  inline = false,
}: LayoutProps & { inline?: boolean }) {
  const items = model.resources;
  if (!items.length && !model.documents.length && !project.workspace?.root)
    return null;
  return (
    <section
      className={inline ? "ov-strip" : "ov-group ov-tools"}
      aria-label="Paper"
    >
      {!inline && (
        <div className="ov-heading">
          <h2>{model.reading.map?.paper ? "Paper" : "Project tools"}</h2>
          {!!model.documents.length && (
            <button type="button" onClick={() => project.setTab("documents")}>
              All documents →
            </button>
          )}
        </div>
      )}
      {items.map((item) => (
        <button
          type="button"
          className="ov-row"
          key={item.panel}
          onClick={() => open(item.panel)}
        >
          <Icon name={item.icon} />
          <span>{item.title}</span>
          {!inline && (
            <>
              <small data-warning={item.warning || undefined}>
                {item.detail}
              </small>
              <Icon name="chevron-right" />
            </>
          )}
        </button>
      ))}
      {inline && !!model.documents.length && (
        <button
          type="button"
          className="ov-row"
          onClick={() => project.setTab("documents")}
        >
          <Icon name="book" />
          All documents →
        </button>
      )}
      {(inline || !items.length) && project.workspace?.root && (
        <button
          type="button"
          className="ov-row"
          onClick={() => project.setTab("files")}
        >
          <Icon name="folder" />
          Open files →
        </button>
      )}
      {!items.length && !inline && (
        <button type="button" className="ov-row" onClick={() => open("brief")}>
          <Icon name="notes" />
          Project context
        </button>
      )}
    </section>
  );
}

function Resume({
  tile,
  resume,
  shelf,
}: Pick<LayoutProps, "resume"> & { tile: PickUpTile; shelf: boolean }) {
  const detail = (tile.draft ? "Unsent draft · " : "") + tile.where;
  return (
    <button
      type="button"
      className={shelf ? "ov-tile" : "ov-row"}
      title={tile.title + " · " + detail}
      aria-label={tile.sessionId ? "Resume conversation →" : undefined}
      onClick={() => resume(tile)}
    >
      {shelf ? (
        <span className="ov-art" data-kind={tile.id}>
          <Icon name={tileIcons[tile.id]} />
        </span>
      ) : (
        <Icon name={tileIcons[tile.id]} />
      )}
      <strong>{tile.title}</strong>
      <small>{detail}</small>
      {!shelf && <Icon name="chevron-right" />}
    </button>
  );
}

export function PaperHeader({ model, project, act }: LayoutProps) {
  const {
    primary,
    reading: { map },
  } = model;
  const status = map?.paper ? (
    <OverviewStatus map={map} onAction={act} />
  ) : undefined;
  if (!primary && !map?.paper) return null;
  return (
    <section aria-label="Working set" className="overview-paper ov-paper">
      {primary ? (
        <OverviewWorkingSet
          data={project.data}
          workspace={project.workspace}
          items={[primary]}
          sourceOf={model.sourceOf}
          status={status}
          onAction={act}
          onError={project.reportError}
        />
      ) : (
        map?.paper && (
          <div className="overview-artifact">
            <Icon name="manuscript" className="ov-file" />
            <div className="ov-document-label">
              <h3>{map.paper.title || map.paper.root}</h3>
              {status}
            </div>
            <button
              type="button"
              className="ui-button ui-button--sm"
              onClick={() =>
                act({
                  kind: "file",
                  label: "Open source",
                  location: { path: map.paper!.root },
                })
              }
            >
              Open source
            </button>
          </div>
        )
      )}
    </section>
  );
}

export function PickUp({
  model,
  project,
  open,
  resume,
  act,
  shelf = false,
  inline = false,
}: LayoutProps & { shelf?: boolean; inline?: boolean }) {
  const { tiles, work, own, documents, recentIds } = model;
  const picks = shelf ? tiles : tiles.slice(0, 3);
  const rest = inline
    ? []
    : documents
        .filter(
          (doc) =>
            (shelf || doc !== model.primary) &&
            !recentIds.includes(doc.revision!.id),
        )
        .slice(0, (shelf ? 4 : 3) - picks.length);
  const hasRecent = !!(work.length || own.length);
  if (inline && !hasRecent) return null;
  return (
    <section
      className={
        shelf
          ? "ov-group ov-shelf overview-paper"
          : inline
            ? "ov-strip ov-pick"
            : "ov-group ov-pick"
      }
      aria-label={shelf ? "Working set" : "Resume work"}
    >
      <div className="ov-heading">
        <h2>{shelf ? "Working set" : "Pick up"}</h2>
        {hasRecent && (
          <button type="button" onClick={() => open("conversation")}>
            Recent work →
          </button>
        )}
      </div>
      <div className={shelf ? "ov-covers" : "ov-places"}>
        {picks.map((tile) => (
          <Resume key={tile.id} {...{ tile, resume, shelf }} />
        ))}
        {!!rest.length && (
          <OverviewWorkingSet
            data={project.data}
            workspace={project.workspace}
            items={rest}
            sourceOf={model.sourceOf}
            onAction={act}
            onError={project.reportError}
            shelf={shelf}
          />
        )}
        {!picks.length && !rest.length && (
          <button
            type="button"
            className="ov-row"
            onClick={project.onStartConversation}
          >
            <Icon name="assistant" />
            Start conversation →
          </button>
        )}
      </div>
    </section>
  );
}

export function Attention({
  model,
  act,
  open,
  onSelect,
  selected,
}: LayoutProps & { onSelect?: (id: string) => void; selected?: string }) {
  const { attention, due, preferences, savePreferences } = model;
  if (!attention.length) return null;
  return (
    <section className="ov-group overview-decisions" aria-label="Attention">
      <div className="ov-heading">
        <h2>
          Attention <span>{due.length}</span>
        </h2>
        <button type="button" onClick={() => open("needs")}>
          All items →
        </button>
      </div>
      {due.length ? (
        <OverviewAttention
          rows={due.slice(0, 3)}
          preferences={preferences}
          onPreferences={savePreferences}
          onAction={act}
          preview
          selected={selected}
          onSelect={onSelect}
        />
      ) : (
        <button type="button" className="ov-row" onClick={() => open("needs")}>
          Deferred items →
        </button>
      )}
    </section>
  );
}

export function Changes({
  model,
  act,
  open,
  onSelect,
  selected,
}: LayoutProps & { onSelect?: (id: string) => void; selected?: string }) {
  const { activity } = model;
  if (!activity.length) return null;
  return (
    <section
      className="ov-group ov-activity"
      aria-label="Since your last visit"
    >
      <div className="ov-heading">
        <h2>Since your last visit</h2>
        <button type="button" onClick={() => open("since")}>
          View all →
        </button>
      </div>
      {activity.slice(0, 3).map((row) => (
        <button
          type="button"
          key={row.id}
          className="ov-row"
          title={[row.text, row.detail].filter(Boolean).join(" · ")}
          aria-pressed={onSelect ? selected === row.id : undefined}
          onClick={() =>
            onSelect
              ? onSelect(row.id)
              : row.action
                ? act(row.action)
                : open("since")
          }
        >
          <Icon
            name={
              row.action?.kind === "run"
                ? "review"
                : row.action?.kind === "file"
                  ? "file"
                  : "history"
            }
          />
          <span>{row.text}</span>
          {row.detail && <small>{row.detail}</small>}
        </button>
      ))}
    </section>
  );
}

export function CompactDesk(props: LayoutProps) {
  return (
    <>
      <PaperHeader {...props} />
      <div className="overview-grid ov-desk">
        <Attention {...props} />
        <PaperTools {...props} />
        <PickUp {...props} />
        <Changes {...props} />
      </div>
    </>
  );
}

export function WorkingSet(props: LayoutProps) {
  const map = props.model.reading.map;
  return (
    <>
      {map?.paper && <OverviewStatus map={map} onAction={props.act} />}
      <PickUp {...props} shelf />
      <div className="overview-grid ov-split">
        <Attention {...props} />
        <Changes {...props} />
      </div>
      <PaperTools {...props} inline />
    </>
  );
}
