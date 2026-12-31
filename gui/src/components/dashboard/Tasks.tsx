/** Todoist and Trello: open Todoist tasks and Trello cards from the connected sources
 * assigned to the view's projects, soonest due first. Read only; choosing a
 * row opens it in its service. */
import { open } from "@tauri-apps/plugin-shell";
import Button from "../../ui/Button";
import { notify } from "../DialogService";
import type { Connections } from "./feeds";
import { List, Row, type Props } from "./Rows";
import { limitOf } from "./layout";
import { countdown, dayLabel, dayOf, daysUntil } from "./days";

const due = (value: string | null) =>
  !value
    ? null
    : (dayOf(value) ??
      (Number.isFinite(Date.parse(value)) ? Date.parse(value) : null));

export default function Tasks({
  tile,
  ids,
  projects,
  connections,
  showSources,
}: Props & { connections: Connections; showSources: () => void }) {
  const feeds = connections.feeds.filter(
    (f) =>
      (f.provider === "Todoist" || f.provider === "Trello cards") &&
      (ids.includes("all") || ids.includes(f.projectId)),
  );
  const now = Date.now();
  const rows = feeds
    .flatMap((f) => f.tasks.map((t) => ({ t, f, at: due(t.due) })))
    .sort(
      (a, b) =>
        (a.at ?? Infinity) - (b.at ?? Infinity) ||
        a.t.title.localeCompare(b.t.title),
    );
  return (
    <List
      pending={
        !connections.ready || feeds.some((f) => f.refreshing && !f.updated)
      }
      errors={feeds.flatMap((f) =>
        f.error ? [{ id: f.id, message: f.label + ": " + f.error }] : [],
      )}
      projects={projects}
      limit={limitOf(tile)}
      empty={feeds.length ? "No open tasks." : "No task source connected."}
      emptyAction={
        !feeds.length && (
          <Button size="sm" onClick={showSources}>
            Connect a source
          </Button>
        )
      }
      rows={rows.map(({ t, f, at }) => (
        <Row
          key={f.id + t.id}
          title={t.title}
          meta={[
            f.provider === "Todoist" ? "Todoist" : "Trello",
            t.list || f.label,
            at && dayLabel(at),
          ]
            .filter(Boolean)
            .join(" · ")}
          status={
            at ? (
              <span
                className={
                  daysUntil(at, now) < 0 ? "dash-overdue" : "dash-meta"
                }
              >
                {countdown(at, now)}
              </span>
            ) : undefined
          }
          onClick={() =>
            void open(t.url).catch(() =>
              notify("Couldn’t open this item.", "error"),
            )
          }
        />
      ))}
    />
  );
}
