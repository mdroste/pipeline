/**
 * The Results block, directly under the status line of every automation
 * detail pane: what the automation produced, each with Open, Save as… or
 * Show in project as it applies. Each type supplies its own items; per-step
 * output stays in Activity.
 */
import Button from "../../ui/Button";
import { router } from "../../lib/router";
import { taskClient } from "../../lib/taskClient";
import type { TaskRun } from "../../lib/taskTypes";
import type { WorkspaceDestination } from "../../lib/workspaceNavigation";
import { outputParts } from "./Output";

export interface ResultItem {
  key: string;
  name: string;
  detail?: string;
  open?: () => void;
  openLabel?: string;
  save?: () => void;
  /** The project view that holds this result. */
  showIn?: WorkspaceDestination;
}

export default function Results({
  items,
  projectId,
}: {
  items: ResultItem[];
  projectId?: string | null;
}) {
  if (!items.length) return null;
  return (
    <section className="task-results" aria-label="Results">
      <h3>Results</h3>
      <ul>
        {items.map((item) => (
          <li key={item.key}>
            <div>
              <strong>{item.name}</strong>
              {item.detail && (
                <small className="task-muted">{item.detail}</small>
              )}
            </div>
            <div className="task-actions">
              {item.open && (
                <Button size="sm" onClick={item.open}>
                  {item.openLabel ?? "Open"}
                </Button>
              )}
              {item.save && (
                <Button size="sm" onClick={item.save}>
                  Save as…
                </Button>
              )}
              {item.showIn && projectId && (
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={() =>
                    void router.navigate({
                      page: "workspace",
                      surface: "project",
                      projectId,
                      destination: item.showIn!,
                    })
                  }
                >
                  Show in project
                </Button>
              )}
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** The final file and review of each step of a step automation. A step that
 *  ran in a loop keeps only its latest result. */
export function taskResults(
  run: TaskRun,
  onError: (error: string) => void,
): ResultItem[] {
  const latest = new Map<string, TaskRun["progress"]["receipts"][string]>();
  for (const receipt of Object.values(run.progress.receipts).sort(
    (a, b) => (a.sequence ?? 0) - (b.sequence ?? 0),
  ))
    if (
      receipt.output !== null &&
      (receipt.state === "completed" || receipt.state === "finished")
    )
      latest.set(receipt.address.replace(/\[\d+\]/g, ""), receipt);
  return [...latest.values()].flatMap((receipt) => {
    const parts = outputParts(receipt.output);
    const items: ResultItem[] = [];
    if (parts.saved)
      items.push({
        key: `${receipt.operation}:file`,
        name: parts.filename ?? receipt.label,
        detail: receipt.label,
        save: () =>
          void taskClient
            .artifact(run.id, receipt.address, receipt.operation)
            .catch((e) => onError(String(e))),
        showIn: "files",
      });
    if (parts.reviewRunId) {
      const runId = parts.reviewRunId;
      items.push({
        key: `${receipt.operation}:review`,
        name: `Review · ${receipt.label}`,
        open: () => void router.navigate({ page: "history", runId }),
        openLabel: "Open review",
        showIn: "reviews",
      });
    }
    return items;
  });
}
