/** Citations and New papers. Citations lists works citing the researcher's
 * own papers, from a connected OpenAlex source, with a quiet New tag for
 * ones not seen before; the seen IDs are public OpenAlex references kept on
 * this computer. New papers searches arXiv, and OpenAlex when connected, for
 * the section's search terms; complete results stay in memory for an hour so a
 * refresh never repeats a search sooner. A weekly Automation can rank them
 * against the project, for as long as it keeps running. */
import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-shell";
import Button from "../../ui/Button";
import Tag from "../../ui/Tag";
import { notify } from "../DialogService";
import {
  dashboardClient,
  type Papers,
  type Work,
} from "../../lib/dashboardClient";
import { taskClient } from "../../lib/taskClient";
import { dateTimeLabel, relativeTime } from "../../lib/time";
import { useSource } from "./data";
import type { Connections } from "./feeds";
import { List, Row, type Props } from "./Rows";
import { limitOf } from "./layout";
import { dayLabel, dayOf } from "./days";
import AssistantSetup from "./AssistantSetup";
import { ranking } from "./assistant";

const SEEN = "pipeline.dashboard.citations.seen";
const HOUR = 3_600_000;
/** A weekly ranking older than this belongs to an Automation that stopped. */
const RANKING_DAYS = 10;
const link = (url: string | null) =>
  url &&
  void open(url).catch(() => notify("Couldn’t open this paper.", "error"));
const day = (value: string) => {
  const at = dayOf(value.slice(0, 10));
  return at ? dayLabel(at) : "";
};
function seen(): Set<string> {
  try {
    const list: unknown = JSON.parse(localStorage.getItem(SEEN) ?? "[]");
    return new Set(
      Array.isArray(list) ? list.filter((v) => typeof v === "string") : [],
    );
  } catch {
    return new Set();
  }
}

function WorkRow({
  work,
  fresh,
  reason,
}: {
  work: Work;
  fresh?: boolean;
  reason?: string;
}) {
  return (
    <Row
      title={work.title}
      meta={[
        reason || (work.cites?.length ? "Cites " + work.cites[0] : work.source),
        work.venue || work.authors,
        day(work.date),
      ]
        .filter(Boolean)
        .join(" · ")}
      status={fresh ? <Tag>New</Tag> : undefined}
      onClick={() => link(work.url)}
    />
  );
}

export function Citations({
  tile,
  ids,
  projects,
  connections,
  showSources,
}: Props & { connections: Connections; showSources: () => void }) {
  const feeds = connections.feeds.filter(
    (f) =>
      f.provider === "OpenAlex" &&
      (ids.includes("all") || ids.includes(f.projectId)),
  );
  const works = feeds
    .flatMap((f) => f.works)
    .sort((a, b) => b.date.localeCompare(a.date))
    .filter((w, i, all) => all.findIndex((o) => o.id === w.id) === i);
  const follows = feeds.some((f) => f.resource !== "Paper searches only");
  const known = seen();
  const [shown, setShown] = useState(0);
  const key = works
    .slice(0, shown)
    .map((w) => w.id)
    .join();
  useEffect(() => {
    if (!key) return;
    // Shown long enough to notice, then remembered as seen.
    const timer = setTimeout(() => {
      const next = seen();
      for (const w of works.slice(0, shown)) next.add(w.id);
      try {
        localStorage.setItem(SEEN, JSON.stringify([...next].slice(-2000)));
      } catch {
        // Losing the seen list only brings back a New tag.
      }
    }, 4000);
    return () => clearTimeout(timer);
  }, [key]);
  return (
    <List
      pending={
        !connections.ready || feeds.some((f) => f.refreshing && !f.updated)
      }
      errors={feeds.flatMap((f) =>
        f.error ? [{ id: f.id, message: f.error }] : [],
      )}
      projects={projects}
      limit={limitOf(tile)}
      onShown={setShown}
      empty={
        follows
          ? "No new citations in 90 days."
          : feeds.length
            ? "The OpenAlex source has no author to follow."
            : "No OpenAlex source connected."
      }
      emptyAction={
        !follows && (
          <Button size="sm" onClick={showSources}>
            Connect a source
          </Button>
        )
      }
      rows={works.map((w) => (
        <WorkRow key={w.id} work={w} fresh={!known.has(w.id)} />
      ))}
    />
  );
}

const cache = new Map<string, { at: number; papers: Papers }>();
async function search(query: string) {
  // A search that was edited or removed may never be looked up again.
  const now = Date.now();
  for (const [key, result] of cache)
    if (now - result.at >= HOUR) cache.delete(key);
  const hit = cache.get(query);
  if (hit) return hit.papers;
  const papers = await dashboardClient.papers(query);
  // One that a service failed to answer is asked again on the next refresh.
  if (!papers.problems.length) cache.set(query, { at: Date.now(), papers });
  return papers;
}

/** The newest ranking the weekly Automation wrote, with the papers its own
 * search found, in the assistant's order. */
async function ranked(schedule: string) {
  const [found, order] = await Promise.all([
    taskClient.result(schedule, "search"),
    taskClient.result(schedule, "rank"),
  ]);
  const works = (
    (found?.output as { works?: Work[] } | null)?.works ?? []
  ).filter((w) => typeof w?.id === "string");
  return {
    at: (order?.updatedAt ?? 0) * 1000,
    rows: ranking(order?.output).flatMap(({ id, reason }) => {
      const work = works.find((w) => w.id === id);
      return work ? [{ work, reason }] : [];
    }),
  };
}

export function NewPapers({
  tile,
  ids,
  projects,
  revision,
  autoRevision,
  setup,
  customize,
}: Props & {
  setup: (session: string) => Promise<void>;
  /** Opens Customize on this section. */
  customize: () => void;
}) {
  const query = (tile.query ?? "").trim();
  const data = useSource("papers:" + query, revision, () =>
    query ? search(query) : Promise.resolve(null),
  );
  const rank = useSource("rank:" + (tile.automation ?? ""), autoRevision, () =>
    tile.automation ? ranked(tile.automation) : Promise.resolve(null),
  );
  const papers = data.data;
  const rankErrors = rank.error ? [{ id: "rank", message: rank.error }] : [];
  if (
    rank.data?.rows.length &&
    Date.now() - rank.data.at < RANKING_DAYS * 24 * HOUR
  )
    return (
      <>
        <List
          pending={false}
          errors={rankErrors}
          projects={projects}
          limit={limitOf(tile)}
          empty=""
          rows={rank.data.rows.map(({ work, reason }) => (
            <WorkRow key={work.id} work={work} reason={reason} />
          ))}
        />
        <p className="dash-meta" title={dateTimeLabel(rank.data.at)}>
          Ranked {relativeTime(rank.data.at)}
        </p>
      </>
    );
  return (
    <>
      <List
        pending={data.pending}
        errors={[
          ...rankErrors,
          ...(data.error ? [{ id: "papers", message: data.error }] : []),
          ...(papers?.problems ?? []).map((message, i) => ({
            id: "p" + i,
            message,
          })),
        ]}
        projects={projects}
        limit={limitOf(tile)}
        empty={query ? "No new papers in 30 days." : "No search terms yet."}
        emptyAction={
          !query && (
            <Button size="sm" onClick={customize}>
              Choose search terms
            </Button>
          )
        }
        rows={(papers?.works ?? []).map((w) => (
          <WorkRow key={w.id} work={w} />
        ))}
        more={
          query &&
          !tile.automation && (
            <AssistantSetup
              label="Rank weekly with the assistant"
              projectIds={ids.includes("all") ? [] : ids}
              create={setup}
            />
          )
        }
      />
      {papers?.attribution && <p className="dash-meta">{papers.attribution}</p>}
    </>
  );
}
