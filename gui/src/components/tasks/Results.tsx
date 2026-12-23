/**
 * The Results block, directly under the status line of every automation
 * detail pane: what the automation produced, each with Open, Save as… or
 * Show in project as it applies. Each type supplies its own items; per-step
 * output stays in Activity.
 */
import Button from "../../ui/Button";
import { router } from "../../lib/router";
import { taskClient } from "../../lib/taskClient";
import type { Step, TaskRun } from "../../lib/taskTypes";
import type { WorkspaceDestination } from "../../lib/workspaceNavigation";
import { flattenSteps } from "./language";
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

/** Replies whose text a later step saved as a file, listed as that file. */
function savedReplies(steps: Step[]) {
  return new Set(
    flattenSteps(steps).flatMap((step) =>
      step.kind === "snapshot" && step.input.kind === "output"
        ? [step.input.step]
        : [],
    ),
  );
}
/** A receipt's preview lists at most 12 items of a longer list. */
const PREVIEW_ITEMS = 12;
const paperCount = (count: number) =>
  count >= PREVIEW_ITEMS
    ? `${count} or more papers found`
    : `${count} paper${count === 1 ? "" : "s"} found`;
const excerpt = (text: string, max = 280) => {
  const plain = text.replace(/\s+/g, " ").trim();
  return plain.length > max ? `${plain.slice(0, max - 1).trimEnd()}…` : plain;
};

/** What each step of a step automation produced: its reply, the papers it
 *  found, whether its check passed, its final file and its review. A step that
 *  ran in a loop keeps only its latest result. */
export function taskResults(
  run: TaskRun,
  onError: (error: string) => void,
  onConversation?: (id: string) => void | Promise<void>,
): ResultItem[] {
  const steps = flattenSteps(run.chain.steps);
  const saved = savedReplies(run.chain.steps);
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
    const step = steps.find((item) => item.id === receipt.stepId);
    const session = run.scope.sessionId;
    if (step?.kind === "workspace" && parts.text && !saved.has(step.id))
      items.push({
        key: `${receipt.operation}:reply`,
        name: receipt.label,
        detail: excerpt(parts.text),
        ...(session && onConversation
          ? {
              open: () =>
                void Promise.resolve(onConversation(session)).catch((e) =>
                  onError(String(e)),
                ),
              openLabel: "Open reply",
            }
          : {}),
      });
    if (step?.kind === "paperSearch" && Array.isArray(parts.result?.works))
      items.push({
        key: `${receipt.operation}:papers`,
        name: receipt.label,
        detail: paperCount(parts.result.works.length),
      });
    if (step?.kind === "check" || step?.kind === "capturedCheck")
      items.push({
        key: `${receipt.operation}:check`,
        name: receipt.label,
        detail: parts.result?.passed === true ? "Passed" : "Did not pass",
      });
    // A revision of the paper's own files also waits in the project.
    if (
      step?.kind === "snapshot" &&
      step.requireChange &&
      step.input.kind === "literal"
    )
      items.push({
        key: `${receipt.operation}:edits`,
        name: "Edits to the paper",
        detail: "Accept or discard them in Assistant edits",
        showIn: "edits",
      });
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
