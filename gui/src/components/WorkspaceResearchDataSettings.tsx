import { lazy, Suspense, useState } from "react";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { Notice, Skeleton } from "../ui";
import { SectionHeader, SettingsCard } from "./settings/controls";
const Release = lazy(() => import("./WorkspaceReleasePanel"));
const Retention = lazy(() => import("./WorkspaceStorageRetention"));

/** Whole-store operations are available without choosing a project or chat. */
export default function WorkspaceResearchDataSettings({
  onSavingChange,
}: {
  onSavingChange?: (saving: boolean) => void;
}) {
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
    <SettingsCard id="workspace-research-data">
      <SectionHeader title="Research backups and cleanup" />
      {error && (
        <Notice tone="error" role="alert" className="mt-3">
          {error}
        </Notice>
      )}
      <Suspense
        fallback={
          <Skeleton
            label="Opening research data settings…"
            lines={3}
            className="mt-4"
          />
        }
      >
        <div className="mt-4 space-y-6">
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
        </div>
      </Suspense>
    </SettingsCard>
  );
}
