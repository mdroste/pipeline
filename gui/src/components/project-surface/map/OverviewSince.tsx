import { Icon, type IconName } from "../../../ui/icons";
import type {
  CatchUp,
  CatchUpGroup,
  CatchUpItem,
} from "../../../lib/project-map/catchup";
import { catchUpPrompt } from "../../../lib/project-map/catchup";
import type { OverviewAction } from "../../../lib/project-overview/types";
import { plural } from "../../../lib/format";
import Button from "../../../ui/Button";
import EmptyState from "../../../ui/EmptyState";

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
        <Button
          size="sm"
          className="self-center"
          onClick={() => onAction(group.action!)}
        >
          {group.action.label}
        </Button>
      )}
    </li>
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
      <Button
        size="sm"
        className="self-center"
        onClick={() => onAction(item.action)}
      >
        {item.action.label}
      </Button>
    </li>
  );
}

/** How many changes the list leaves out, and where they all are. */
function MoreItems({
  count,
  tab,
  onAction,
}: {
  count: number;
  tab: "files" | "version-control";
  onAction: (action: OverviewAction) => void;
}) {
  if (!count) return null;
  const label = tab === "files" ? "Open Files" : "Open Changes";
  return (
    <p className="overview-meta">
      and {count.toLocaleString()} more{" "}
      <Button size="sm" onClick={() => onAction({ kind: "tab", label, tab })}>
        {label}
      </Button>
    </p>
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
            {plural(incoming.commits, "commit")} by{" "}
            {incoming.authors.join(", ")} on {incoming.upstream}, not merged
            here
          </h3>
          {incoming.items.length > 0 && (
            <ul className="map-since-items">
              {incoming.items.map((item) => (
                <SinceItem key={item.id} item={item} onAction={onAction} />
              ))}
            </ul>
          )}
          {incoming.more > 0 && (
            <p className="overview-meta">
              and {incoming.more.toLocaleString()} more
            </p>
          )}
          <Button
            size="sm"
            onClick={() =>
              onAction({
                kind: "tab",
                label: "Compare",
                tab: "version-control",
              })
            }
          >
            Compare in version control
          </Button>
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
          <EmptyState compact title="No files changed." />
        )}
        <MoreItems
          count={catchUp.more}
          tab={catchUp.source === "git" ? "version-control" : "files"}
          onAction={onAction}
        />
        {catchUp.truncated && (
          <p className="overview-meta">Only the latest changes are listed.</p>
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
      <div className="overview-actions">
        <Button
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
        </Button>
        <Button disabled={busy} onClick={onSeen}>
          Mark these changes seen
        </Button>
      </div>
    </div>
  );
}
