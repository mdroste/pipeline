/** Writing progress: words added to each project's paper, from the daily
 * counts the project map keeps. A day without a reading has no count, so the
 * next reading's change counts on its own day. History starts when a
 * project is first read. The grid is neutral gray; deeper means more words,
 * full once the day reaches the goal. */
import { projectMapClient } from "../../lib/project-map/client";
import { useSource } from "./data";
import { List, project, Row, type Props } from "./Rows";
import { limitOf } from "./layout";
import { ymd } from "./days";

const WEEKS = 12;
const DAY = 86_400_000;
const number = (n: number) => n.toLocaleString();

/** Words added on each of the last WEEKS·7 days, oldest first. */
export function added(days: Record<string, number>, now = Date.now()) {
  const recorded = Object.entries(days).sort(([a], [b]) => a.localeCompare(b));
  const change = new Map<string, number>();
  for (let i = 1; i < recorded.length; i++)
    change.set(
      recorded[i][0],
      Math.max(0, recorded[i][1] - recorded[i - 1][1]),
    );
  const out: { day: string; words: number }[] = [];
  for (let i = WEEKS * 7 - 1; i >= 0; i--) {
    const day = ymd(now - i * DAY);
    out.push({ day, words: change.get(day) ?? 0 });
  }
  return out;
}
/** Days in a row, ending today or yesterday, that reached the goal. */
export function streak(series: { words: number }[], goal: number) {
  let i = series.length - 1;
  if (series[i]?.words < goal) i--;
  let n = 0;
  for (; i >= 0 && series[i].words >= goal; i--) n++;
  return n;
}

export default function Writing({ tile, projects, revision }: Props) {
  const ids = projects
    .filter((p) => p.root && !p.missingRootAt)
    .map((p) => p.id)
    .slice(0, 100);
  const data = useSource("writing:" + JSON.stringify(ids), revision, () =>
    projectMapClient.writing(ids),
  );
  const goal = tile.goal;
  const rows = (data.data ?? [])
    .filter((p) => Object.keys(p.days).length)
    .map((p) => {
      const series = added(p.days);
      return {
        p,
        series,
        today: series[series.length - 1].words,
        week: series.slice(-7).reduce((sum, d) => sum + d.words, 0),
      };
    })
    .sort((a, b) => b.week - a.week);
  return (
    <List
      pending={data.pending}
      errors={data.error ? [{ id: "writing", message: data.error }] : []}
      projects={projects}
      limit={limitOf(tile)}
      empty="No paper found in this view's projects."
      rows={rows.map(({ p, series, today, week }) => {
        const top = Math.max(goal ?? 0, ...series.map((d) => d.words), 1);
        const run = goal ? streak(series, goal) : 0;
        return (
          <Row
            key={p.workspaceId}
            title={projects.find((x) => x.id === p.workspaceId)?.name ?? ""}
            meta={[
              number(today) + " words today",
              number(week) + " this week",
              run > 1 && run + "-day streak",
            ]
              .filter(Boolean)
              .join(" · ")}
            onClick={() => project(p.workspaceId, "overview")}
            extra={
              <span
                className="dash-heat"
                role="img"
                aria-label={`Words added each day for the last ${WEEKS} weeks`}
              >
                {series.map((d) => (
                  <i
                    key={d.day}
                    data-level={
                      d.words === 0
                        ? 0
                        : Math.min(4, Math.ceil((d.words / top) * 4))
                    }
                  />
                ))}
              </span>
            }
          />
        );
      })}
    />
  );
}
