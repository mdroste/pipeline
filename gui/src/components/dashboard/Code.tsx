/** Code runs: the latest Stata, R, Python and other runs in the view's
 * projects, failures first, with the shared status words. One bounded read
 * across projects that never carries a run's output; the project's Files
 * holds the run itself. */
import WorkStatus from "../../ui/WorkStatus";
import { executionClient } from "../../lib/workbench/executionClient";
import { relativeTime } from "../../lib/time";
import { useSource } from "./data";
import { List, project, Row, type Props } from "./Rows";
import { limitOf } from "./layout";

const adapters: Record<string, string> = {
  stata: "Stata",
  r: "R",
  python: "Python",
  julia: "Julia",
  notebook: "Notebook",
  quarto: "Quarto",
  typst: "Typst",
  latex: "LaTeX",
  command: "Command",
};
const failed = new Set([
  "failed",
  "interrupted",
  "timed_out",
  "outcome_unknown",
]);
const SCRIPT = /\.(do|r|py|jl|ipynb|qmd|rmd|tex|typ|sh)$/i;
/** The script a command ran, or the command itself. */
const script = (command: string[]) =>
  [...command]
    .reverse()
    .find((part) => SCRIPT.test(part))
    ?.split(/[\\/]/)
    .pop() ?? command.join(" ").slice(0, 120);

export default function Code({ tile, projects, revision }: Props) {
  const ids = projects.map((p) => p.id).slice(0, 100);
  const limit = limitOf(tile);
  const data = useSource("code:" + JSON.stringify([ids, limit]), revision, () =>
    executionClient.recentExecutions(ids, limit),
  );
  const runs = (data.data ?? []).sort(
    (a, b) =>
      Number(failed.has(b.outcome)) - Number(failed.has(a.outcome)) ||
      b.createdAt.localeCompare(a.createdAt),
  );
  const name = (id: string) => projects.find((p) => p.id === id)?.name;
  return (
    <List
      pending={data.pending}
      errors={data.error ? [{ id: "code", message: data.error }] : []}
      projects={projects}
      limit={limit}
      empty="No runs in this view."
      rows={runs.map((run) => (
        <Row
          key={run.id}
          title={script(run.command)}
          meta={[
            adapters[run.adapter] ?? run.adapter,
            [name(run.workspaceId), run.folderName].filter(Boolean).join(" / "),
            relativeTime(run.endedAt ?? run.startedAt ?? run.createdAt),
          ]
            .filter(Boolean)
            .join(" · ")}
          status={<WorkStatus state={run.outcome} />}
          onClick={() => project(run.workspaceId, "files", run.folderId)}
        />
      ))}
    />
  );
}
