/**
 * The Results block, under the controls of every automation's pane: what the automation produced, each with Open, Save as… or
 * Show in project as it applies. Each type supplies its own items; per-step
 * output stays in Activity.
 */
import Button from "../../ui/Button";
import { plural } from "../../lib/format";
import { router } from "../../lib/router";
import { taskClient } from "../../lib/taskClient";
import type { Step, TaskRun } from "../../lib/taskTypes";
import type { WorkspaceDestination } from "../../lib/workspaceNavigation";
import { flattenSteps } from "./language";
import { outputParts } from "./Output";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** Under a row of edits that wait for the researcher. */
export const EDITS_WAITING = "Accept or discard them in Assistant edits";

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
              {item.detail && <small className="ui-muted">{item.detail}</small>}
            </div>
            <div className="ui-actions">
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
/** Where a step ran: `key` is the same for every pass of a loop, whose latest
 *  result is the one that counts, and differs for each item of a **For each
 *  item**, whose results all count. `item` names those. */
function place(address: string, kinds: Map<string, Step["kind"]>) {
  const key: string[] = [];
  const items: number[] = [];
  const parts = address.split("/");
  for (let at = 0; at < parts.length; at++) {
    key.push(parts[at]);
    const kind = kinds.get(parts[at]);
    if (kind === "repeat" || kind === "while") at++;
    else if (kind === "forEach" && at + 1 < parts.length) {
      key.push(parts[++at]);
      items.push(Number(parts[at]) + 1);
    }
  }
  return {
    key: key.join("/"),
    item: items.length ? ` · item ${items.join(".")}` : "",
  };
}
/** A receipt's preview lists at most 12 items of a longer list. */
const PREVIEW_ITEMS = 12;
const paperCount = (count: number, more: boolean) =>
  more
    ? "The 40 newest papers. More matched."
    : count >= PREVIEW_ITEMS
      ? `${count} or more papers found`
      : `${plural(count, "paper")} found`;
const excerpt = (text: string, max = 280) => {
  const plain = text.replace(/\s+/g, " ").trim();
  return plain.length > max ? `${plain.slice(0, max - 1).trimEnd()}…` : plain;
};

/** What each step of a step automation produced: its reply, the papers it
 *  found, whether its command passed, its final file and its review. A step that
 *  ran in a loop keeps only its latest result. Versions of one file, and a
 *  review that a later step passed on, are one row. The final file is first. */
export function taskResults(
  run: TaskRun,
  onError: (error: string) => void,
  onConversation?: (id: string) => void | Promise<void>,
): ResultItem[] {
  const steps = flattenSteps(run.chain.steps);
  const saved = savedReplies(run.chain.steps);
  const kinds = new Map(steps.map((step) => [step.id, step.kind]));
  const latest = new Map<string, TaskRun["progress"]["receipts"][string]>();
  for (const receipt of Object.values(run.progress.receipts).sort(
    (a, b) => (a.sequence ?? 0) - (b.sequence ?? 0),
  ))
    if (
      receipt.output !== null &&
      (receipt.state === "completed" || receipt.state === "finished")
    )
      latest.set(place(receipt.address, kinds).key, receipt);
  const files = new Map<string, ResultItem>();
  const reviews = new Set<string>();
  const others = [...latest.values()].flatMap((receipt) => {
    const { item } = place(receipt.address, kinds);
    const parts = outputParts(receipt.output);
    const items: ResultItem[] = [];
    const step = steps.find((item) => item.id === receipt.stepId);
    const session = run.scope.sessionId;
    if (step?.kind === "workspace" && parts.text && !saved.has(step.id))
      items.push({
        key: `${receipt.operation}:reply`,
        name: `${receipt.label}${item}`,
        detail: excerpt(parts.text),
        ...(session && onConversation
          ? {
              open: () =>
                void Promise.resolve(onConversation(session)).catch((e) =>
                  onError(workbenchErrorMessage(e)),
                ),
              openLabel: "Open reply",
            }
          : {}),
      });
    if (step?.kind === "paperSearch" && Array.isArray(parts.result?.works))
      items.push({
        key: `${receipt.operation}:papers`,
        name: `${receipt.label}${item}`,
        detail: paperCount(
          parts.result.works.length,
          parts.result.more === true,
        ),
      });
    if (step?.kind === "check" || step?.kind === "capturedCheck")
      items.push({
        key: `${receipt.operation}:check`,
        name: `${receipt.label}${item}`,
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
        detail: EDITS_WAITING,
        showIn: "edits",
      });
    if (parts.saved) {
      const name = `${parts.filename ?? receipt.label}${item}`;
      files.delete(name);
      files.set(name, {
        key: `${receipt.operation}:file`,
        name,
        detail: receipt.label,
        save: () =>
          void taskClient
            .artifact(run.id, receipt.address, receipt.operation)
            .catch((e) => onError(workbenchErrorMessage(e))),
        showIn: "files",
      });
    }
    if (parts.reviewRunId && !reviews.has(parts.reviewRunId)) {
      const runId = parts.reviewRunId;
      reviews.add(runId);
      items.push({
        key: `${receipt.operation}:review`,
        name: `Review · ${receipt.label}${item}`,
        open: () => void router.navigate({ page: "history", runId }),
        openLabel: "Open review",
        showIn: "reviews",
      });
    }
    return items;
  });
  return [...[...files.values()].reverse(), ...others];
}
