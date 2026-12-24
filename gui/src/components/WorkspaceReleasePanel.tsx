import { displayPath } from "../lib/displayPath";
import { documentType } from "../lib/documentTypes";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { releaseClient } from "../lib/workbench/releaseClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { confirmDialog, notify } from "./DialogService";
import { Button, Notice, Spinner } from "../ui";
import WorkspaceRestoreRootsDialog, {
  type RootMappings,
} from "./WorkspaceRestoreRootsDialog";
import type { ConversationSnapshot } from "../lib/workbench/sessionTypes";
import type { PaperWithRevision } from "../lib/workbench/researchTypes";
import type {
  PerformanceBudget,
  ResearchArchiveReport,
  ReviewHandoff,
} from "../lib/workbench/releaseTypes";

const ExchangePanel = lazy(() => import("./WorkspaceExchangePanel"));

const plural = (count: number, noun: string) =>
  `${count} ${noun}${count === 1 ? "" : "s"}`;

function operation(prefix: string) {
  return `${prefix}-${crypto.randomUUID()}`;
}

/** Long enough to recognize the damage, short enough to fit in a dialog. */
const LISTED_FILES = 12;
const bullets = (names: string[]) =>
  names.map((name) => `• ${name}`).join("\n");
function fileList(names: string[]) {
  return bullets(
    names.length > LISTED_FILES
      ? [
          ...names.slice(0, LISTED_FILES),
          `and ${names.length - LISTED_FILES} more`,
        ]
      : names,
  );
}

/** Each reason something is not in the backup, with the names it covers. */
function leftOutOf(report: ResearchArchiveReport) {
  const missing = report.omittedFiles.length
    ? [
        `Left out because their files were missing:\n${fileList(report.omittedFiles)}`,
      ]
    : [];
  // The export bounds these lists, and the dialog scrolls.
  const others = report.leftOut.map(({ reason, items }) =>
    items.length ? `${reason}\n${bullets(items)}` : reason,
  );
  return [...missing, ...others];
}

interface WorkspaceReleasePanelProps {
  snapshot?: ConversationSnapshot | null;
  workspaceId?: string | null;
  view?: "all" | "share" | "review" | "backup" | "diagnostics";
  selectedPaper: PaperWithRevision | null;
  busy: boolean;
  onAction: (action: () => Promise<void>) => void;
  onError: (message: string) => void;
  onReviewHandoff?: (handoff: ReviewHandoff) => void;
}

export default function WorkspaceReleasePanel({
  snapshot,
  workspaceId: projectId,
  view = "all",
  selectedPaper,
  busy,
  onAction,
  onError,
  onReviewHandoff,
}: WorkspaceReleasePanelProps) {
  const workspaceId = projectId ?? snapshot?.session.workspaceId ?? null;
  const [budgets, setBudgets] = useState<PerformanceBudget[]>([]);
  const [restoreRoots, setRestoreRoots] = useState<string[] | null>(null);
  const rootMappingAnswer = useRef<
    ((value: RootMappings | null) => void) | null
  >(null);

  useEffect(() => () => rootMappingAnswer.current?.(null), []);

  const chooseRootMappings = (roots: string[]) =>
    new Promise<RootMappings | null>((resolve) => {
      rootMappingAnswer.current = resolve;
      setRestoreRoots(roots);
    });

  const finishRootMappings = (mappings: RootMappings | null) => {
    const answer = rootMappingAnswer.current;
    rootMappingAnswer.current = null;
    setRestoreRoots(null);
    answer?.(mappings);
  };

  useEffect(() => {
    if (view !== "all" && view !== "diagnostics") return;
    void releaseClient
      .performanceBudgets()
      .then(setBudgets)
      .catch((cause) => onError(workbenchErrorMessage(cause)));
  }, [onError, view]);

  const exportArchive = async () => {
    const missing = await releaseClient.missingBackupFiles();
    if (
      missing.length &&
      !(await confirmDialog(
        `The files behind ${plural(missing.length, "saved item")} are missing from your research data folder, so a backup can't include them:\n${fileList(missing.map((file) => file.description))}\n\nEverything else will be saved. After restoring, these items stay in your projects and show as unavailable. If you still have the files, cancel and copy them back first.`,
        {
          title: "Back up without these files?",
          confirmLabel: "Back up without them",
        },
      ))
    )
      return;
    const path = await save({
      defaultPath: "research-backup.pwrx",
      filters: [{ name: "Research backup", extensions: ["pwrx"] }],
    });
    if (!path) return;
    const report = await releaseClient.exportResearchArchive(
      path,
      missing.map((file) => file.reference),
    );
    const summary = `Exported ${plural(report.workspaceCount, "project")}, ${plural(report.sessionCount, "conversation")}, and ${plural(report.blobCount, "file")}.`;
    // A success message closes by itself, which is no way to read a list.
    const leftOut = leftOutOf(report);
    if (leftOut.length) {
      await confirmDialog(
        `${summary}\n\n${leftOut.join("\n\n")}\n\n${report.portabilityNote}`,
        {
          title: "Backup saved without some files",
          confirmLabel: "Close",
          acknowledgeOnly: true,
        },
      );
      return;
    }
    notify(`${summary}\n\n${report.portabilityNote}`, "success");
  };

  const restoreArchive = async () => {
    const path = await open({
      multiple: false,
      filters: [{ name: "Research backup", extensions: ["pwrx"] }],
    });
    if (typeof path !== "string") return;
    const inspection = await releaseClient.inspectResearchArchive(path);
    const roots = inspection.workspaceRoots.length
      ? inspection.workspaceRoots
          .map((root) => `• ${displayPath(root)}`)
          .join("\n")
      : "• None";
    const count = inspection.omittedFileCount;
    const leftOut = count
      ? `This backup has no file for ${plural(count, "saved item")}, so ${count === 1 ? "it comes" : "they come"} back as unavailable.\n\n`
      : "";
    if (
      !(await confirmDialog(
        `You can restore only into an empty research data folder: one with no projects, conversations (including deleted ones), or saved settings. To get one, open Settings → Data & Storage → Research data folder, choose an empty folder, and restart Pipeline. Conversations restart from saved context. Test your command profiles again after restoring.\n\nProject folders in this backup:\n${roots}\n\n${leftOut}${inspection.portabilityNote}`,
        {
          title: "Restore this research backup?",
          confirmLabel: "Restore backup",
        },
      ))
    )
      return;
    const mappings = inspection.workspaceRoots.length
      ? await chooseRootMappings(inspection.workspaceRoots)
      : {};
    if (!mappings) return;
    const report = await releaseClient.importResearchArchive(path, mappings);
    const unavailable = report.omittedFiles.length
      ? `Unavailable because their files were missing from this backup:\n${fileList(report.omittedFiles)}\n\n`
      : "";
    await confirmDialog(
      `Restored ${plural(report.workspaceCount, "project")} and ${plural(report.sessionCount, "conversation")}.\n\n${unavailable}${report.portabilityNote}`,
      {
        title: "Research backup restored",
        confirmLabel: "Done",
        acknowledgeOnly: true,
      },
    );
    window.location.reload();
  };

  const handoffToReview = async () => {
    if (!workspaceId || !selectedPaper?.revision || !onReviewHandoff) return;
    const handoff = await releaseClient.prepareReviewHandoff({
      workspaceId,
      sessionId: snapshot?.session.id ?? null,
      paperId: selectedPaper.paper.id,
      metadata: {
        paperTitle: selectedPaper.paper.title,
        documentType: documentType(selectedPaper.paper),
      },
      operationId: operation("review-handoff"),
    });
    onReviewHandoff(handoff);
  };

  return (
    <div className="space-y-4">
      {restoreRoots && (
        <WorkspaceRestoreRootsDialog
          roots={restoreRoots}
          onDone={finishRootMappings}
        />
      )}
      {(view === "all" || view === "backup") && (
        <section>
          <h3 className="ui-section-label">Research backup</h3>
          <div className="mt-1 space-y-1 text-xs text-ink-muted">
            <p>Back up projects, research files, and conversations.</p>
            <p>
              <strong>Excluded:</strong> Attached project folders, reviews,
              automations, Trash, and sign-ins.
            </p>
            <p>Back up attached folders separately.</p>
          </div>
          <div className="mt-3 flex flex-wrap gap-2">
            <Button disabled={busy} onClick={() => onAction(exportArchive)}>
              Export research backup
            </Button>
            <Button disabled={busy} onClick={() => onAction(restoreArchive)}>
              Restore research backup
            </Button>
          </div>
        </section>
      )}

      {(view === "all" || view === "share") && workspaceId && (
        <Suspense
          fallback={<Spinner inline label="Loading project exchange…" />}
        >
          <ExchangePanel
            showStorage={view === "all"}
            workspaceId={workspaceId}
            sessionId={snapshot?.session.id ?? null}
            busy={busy}
            onAction={onAction}
            onError={onError}
          />
        </Suspense>
      )}

      {(view === "all" || view === "review") && (
        <section>
          <h3 className="ui-section-label">Paper review</h3>
          <p className="mt-1 text-xs text-ink-muted">
            Review a saved copy of this paper. Choose the review and models in
            the preview before starting.
          </p>
          <Button
            size="sm"
            variant="primary"
            className="mt-3"
            disabled={
              busy ||
              !workspaceId ||
              !selectedPaper?.revision ||
              !onReviewHandoff
            }
            onClick={() => onAction(handoffToReview)}
          >
            Review this revision…
          </Button>
          <p className="mt-2 text-ui-meta text-ink-muted">
            Send the paper and selected document details using your Reviews
            settings and account. Project notes stay out of the review.
          </p>
        </section>
      )}

      {(view === "all" || view === "diagnostics") && (
        <details>
          <summary className="cursor-pointer text-ui-label font-semibold">
            Performance targets
          </summary>
          <div className="mt-2 space-y-2">
            {budgets.map((budget) => (
              <div
                key={budget.metric}
                className="rounded border bg-surface p-2 text-ui-meta"
              >
                <span className="font-medium">
                  {budget.metric.replaceAll("_", " ")}: {budget.budgetValue}{" "}
                  {budget.unit}
                </span>
                <span className="block text-ink-muted">{budget.rationale}</span>
              </div>
            ))}
          </div>
        </details>
      )}

      {(view === "all" || view === "backup") && (
        <Notice>
          After restoring, sign in to ChatGPT. Conversations restart from your
          notes and evidence. You can still read earlier messages.
        </Notice>
      )}
    </div>
  );
}
