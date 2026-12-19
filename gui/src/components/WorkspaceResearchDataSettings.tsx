import { lazy, Suspense, useState } from "react";
import { workbenchErrorMessage } from "../lib/workbenchError";
import ReportIssueLink from "./ReportIssueLink";
import { Button, Notice, Skeleton } from "../ui";
import { SectionHeader } from "./settings/controls";
const Release = lazy(() => import("./WorkspaceReleasePanel"));
const Retention = lazy(() => import("./WorkspaceStorageRetention"));

/** Whole-store operations are available without choosing a project or chat. */
export default function WorkspaceResearchDataSettings({
  onSavingChange,
  expanded = false,
  mode = "data",
}: {
  onSavingChange?: (saving: boolean) => void;
  expanded?: boolean;
  mode?: "data" | "diagnostics";
}) {
  const [open, setOpen] = useState(expanded);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const action = async (operation: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    onSavingChange?.(true);
    setError(null);
    try {
      await operation();
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    } finally {
      setBusy(false);
      onSavingChange?.(false);
    }
  };
  return (
    <section
      id={mode === "data" ? "workspace-research-data" : "research-diagnostics"}
      tabIndex={-1}
      className={mode === "data" ? "settings-card settings-anchor" : "mt-5"}
    >
      <SectionHeader
        title={
          mode === "data"
            ? "Research backups & cleanup"
            : "Research diagnostics"
        }
        description="Applies to all projects and conversations on this computer."
      />
      {!expanded && (
        <Button
          size="sm"
          disabled={busy}
          className="mt-1"
          aria-expanded={open}
          onClick={() => setOpen((value) => !value)}
        >
          Manage research data
        </Button>
      )}
      {error && (
        <Notice tone="error" role="alert" className="mt-3">
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      {open && (
        <Suspense
          fallback={
            <Skeleton
              label="Opening research data settings…"
              lines={3}
              className="mt-4"
            />
          }
        >
          <div className="mt-5 space-y-6">
            {mode === "data" && (
              <>
                <Release
                  view="backup"
                  selectedPaper={null}
                  busy={busy}
                  onAction={(operation) => void action(operation)}
                  onError={setError}
                />
                <Retention
                  busy={busy}
                  onAction={(operation) => void action(operation)}
                />
              </>
            )}
            {mode === "diagnostics" && (
              <div>
                <Release
                  view="diagnostics"
                  selectedPaper={null}
                  busy={busy}
                  onAction={(operation) => void action(operation)}
                  onError={setError}
                />
              </div>
            )}
          </div>
        </Suspense>
      )}
    </section>
  );
}
