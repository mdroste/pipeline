import { Icon, type IconName } from "../../../ui/icons";
import type {
  CatchUp,
  CatchUpGroup,
  CatchUpItem,
} from "../../../lib/project-map/catchup";
import { catchUpPrompt } from "../../../lib/project-map/catchup";
import type { OverviewAction } from "../../../lib/project-overview/types";

const GROUP_ICON: Record<CatchUpGroup["kind"], IconName> = {
  coauthor: "project",
  you: "project",
  assistant: "assistant",
  review: "review",
  folder: "folder",
};

function itemIcon(item: CatchUpItem): IconName {
  if (item.kind === "section") return "manuscript";
  if (item.kind === "script") return "code";
  if (item.kind === "data") return "data";
  if (item.kind === "exhibit")
    return item.exhibits?.[0]?.kind === "figure" ? "image" : "table";
  return "file";
}

/** One person, or the assistant, and what they did, in a sentence. */
function SinceGroup({
  group,
  onAction,
}: {
  group: CatchUpGroup;
  onAction: (action: OverviewAction) => void;
}) {
  return (
    <li data-kind={group.kind} data-waiting={group.waiting || undefined}>
      <span className="map-since-avatar" aria-hidden="true">
        {group.initials ?? <Icon name={GROUP_ICON[group.kind]} />}
      </span>
      <div className="map-since-body">
        <p className="map-since-who">
          <strong>{group.name}</strong>
          <span>
            {group.waiting ? "Not merged · " : ""}
            {group.meta}
          </span>
        </p>
        <p className="map-since-text">{group.text}</p>
      </div>
      {group.action && (
        <button
          type="button"
          className="ui-button ui-button--sm"
          onClick={() => onAction(group.action!)}
        >
          {group.action.label}
        </button>
      )}
    </li>
  );
}

/** Since your last visit, by who did it, on the Overview. */
export default function OverviewSince({
  catchUp,
  onAction,
  onOpen,
  onSeen,
}: {
  catchUp: CatchUp;
  onAction: (action: OverviewAction) => void;
  onOpen: () => void;
  onSeen: () => void;
}) {
  return (
    <section
      className="overview-card overview-activity map-since"
      aria-label="Since your last visit"
    >
      <div className="overview-card-heading">
        <h2>
          {catchUp.title}
          {catchUp.source === "folder" && (
            <span className="map-heading-meta">from the folder's files</span>
          )}
        </h2>
        <button type="button" className="project-home-link" onClick={onOpen}>
          File by file →
        </button>
      </div>
      <ul className="map-since-groups">
        {catchUp.groups.slice(0, 4).map((group) => (
          <SinceGroup key={group.id} group={group} onAction={onAction} />
        ))}
      </ul>
      <div className="overview-card-footer overview-actions">
        {catchUp.groups.length > 4 && (
          <button type="button" className="project-home-link" onClick={onOpen}>
            {catchUp.groups.length - 4} more →
          </button>
        )}
        <button type="button" className="project-home-link" onClick={onSeen}>
          Mark as seen
        </button>
      </div>
    </section>
  );
}

function SinceItem({
  item,
  onAction,
}: {
  item: CatchUpItem;
  onAction: (action: OverviewAction) => void;
}) {
  return (
    <li data-attention={item.attention || undefined}>
      <Icon name={itemIcon(item)} className="map-since-kind" />
      <div className="map-since-body">
        <p className="map-since-who">
          <strong className={item.mono ? "map-mono" : undefined}>
            {item.title}
          </strong>
          <span>
            {[item.who.join(", "), item.lines].filter(Boolean).join(" · ")}
          </span>
        </p>
        {item.detail && <p className="map-since-text">{item.detail}</p>}
      </div>
      <button
        type="button"
        className="ui-button ui-button--sm"
        onClick={() => onAction(item.action)}
      >
        {item.action.label}
      </button>
    </li>
  );
}

/** The catch-up in full: what is waiting, each change, and who made it. */
export function CatchUpPane({
  catchUp,
  busy,
  onAction,
  onSeen,
}: {
  catchUp: CatchUp;
  busy?: boolean;
  onAction: (action: OverviewAction) => void;
  onSeen: () => void;
}) {
  const incoming = catchUp.incoming;
  return (
    <div className="map-catchup">
      {incoming && (
        <section className="map-catchup-incoming" aria-label="Not merged yet">
          <h3>
            {incoming.commits === 1
              ? "1 commit"
              : `${incoming.commits} commits`}{" "}
            by {incoming.authors.join(", ")} on {incoming.upstream}, not merged
            here
          </h3>
          {incoming.items.length > 0 && (
            <ul className="map-since-items">
              {incoming.items.map((item) => (
                <SinceItem key={item.id} item={item} onAction={onAction} />
              ))}
            </ul>
          )}
          <button
            type="button"
            className="ui-button ui-button--sm"
            onClick={() =>
              onAction({
                kind: "tab",
                label: "Compare",
                tab: "version-control",
              })
            }
          >
            Compare in version control
          </button>
        </section>
      )}
      <section aria-label="What changed">
        <h3>What changed</h3>
        {catchUp.items.length ? (
          <ul className="map-since-items">
            {catchUp.items.map((item) => (
              <SinceItem key={item.id} item={item} onAction={onAction} />
            ))}
          </ul>
        ) : (
          <p className="overview-meta">No files changed.</p>
        )}
        {catchUp.truncated && (
          <p className="overview-meta">
            The history was long; only the latest changes are listed.
          </p>
        )}
      </section>
      {catchUp.groups.length > 0 && (
        <section aria-label="Who did it">
          <h3>Who did it</h3>
          <ul className="map-since-groups">
            {catchUp.groups.map((group) => (
              <SinceGroup key={group.id} group={group} onAction={onAction} />
            ))}
          </ul>
        </section>
      )}
      <div className="overview-actions map-catchup-actions">
        <button
          type="button"
          className="ui-button"
          onClick={() =>
            onAction({
              kind: "ask",
              label: "Summarize in a paragraph",
              prompt: catchUpPrompt(catchUp),
            })
          }
        >
          <Icon name="assistant" />
          Summarize in a paragraph
        </button>
        <button
          type="button"
          className="ui-button"
          disabled={busy}
          onClick={onSeen}
        >
          Mark these changes seen
        </button>
      </div>
    </div>
  );
}
