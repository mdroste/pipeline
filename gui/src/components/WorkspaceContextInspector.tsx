import IconButton from "../ui/IconButton";
import { Icon } from "../ui/icons";
import { useEffect, useState } from "react";
import { harnessClient } from "../lib/workbench/harnessClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import type { EffectiveHarness } from "../lib/workbench/harnessTypes";
import Spinner from "../ui/Spinner";
import ReportIssueLink from "./ReportIssueLink";

/** The honesty surface: exactly what the assistant will see for this
 * conversation — instructions, enabled tools, and the assembled context. */
export default function WorkspaceContextInspector({
  sessionId,
  workspaceName,
  onClose,
  onOpenSettings,
  hideHeader = false,
}: {
  sessionId: string | null;
  workspaceName: string | null;
  onClose: () => void;
  onOpenSettings: () => void;
  hideHeader?: boolean;
}) {
  const [harness, setHarness] = useState<EffectiveHarness | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setError(null);
    if (!sessionId) return;
    let stale = false;
    setHarness(null);
    harnessClient
      .effectiveHarness(sessionId)
      .then((loaded) => {
        if (!stale) setHarness(loaded);
      })
      .catch((cause) => {
        if (!stale) setError(workbenchErrorMessage(cause));
      });
    return () => {
      stale = true;
    };
  }, [sessionId]);
  const enabled = harness?.moduleAvailability?.filter((m) => m.available) ?? [];
  const unavailable =
    harness?.moduleAvailability?.filter((m) => !m.available) ?? [];
  return (
    <section
      className="workspace-simple-inspector"
      aria-label="What the assistant sees"
    >
      {!hideHeader && (
        <div className="workspace-inspector-heading">
          <h2>What the assistant sees</h2>
          <IconButton onClick={onClose} label="Close inspector">
            <Icon name="close" />
          </IconButton>
        </div>
      )}
      {hideHeader && <h2 className="font-semibold">What the assistant sees</h2>}
      <p>{workspaceName ?? "Unfiled conversation"}</p>
      {!sessionId ? (
        <p className="text-ui-meta text-ink-muted">
          Start a conversation to inspect its context.
        </p>
      ) : error ? (
        <p role="alert" className="text-ui-label text-danger">
          {error}
          <ReportIssueLink />
        </p>
      ) : !harness ? (
        <Spinner inline label="Assembling context…" />
      ) : (
        <div className="space-y-3 overflow-y-auto text-xs">
          {!harness.moduleAvailability && (
            <p className="text-ink-muted">Tool availability unknown.</p>
          )}
          {enabled.length > 0 && (
            <div>
              <h3 className="font-semibold">Enabled tools</h3>
              <ul className="mt-1 list-disc pl-4 text-gray-600 dark:text-gray-300">
                {enabled.map((m) => (
                  <li key={m.id}>{m.id}</li>
                ))}
              </ul>
            </div>
          )}
          {unavailable.length > 0 && (
            <div>
              <h3 className="font-semibold">Not available</h3>
              <ul className="mt-1 list-disc pl-4 text-gray-500 dark:text-gray-400">
                {unavailable.map((m) => (
                  <li key={m.id}>
                    {m.id}
                    {m.reasons?.length ? ` — ${m.reasons.join("; ")}` : ""}
                  </li>
                ))}
              </ul>
            </div>
          )}
          <div className="border-t border-line pt-3">
            <h3 className="font-semibold">
              Assembled context
              {harness.contextTruncated ? " (truncated to budget)" : ""}
            </h3>
            {harness.contextPreview == null ? (
              <p>Context preview unavailable.</p>
            ) : harness.contextPreview ? (
              <pre className="mt-1 max-h-64 overflow-auto whitespace-pre-wrap py-2 font-mono text-ui-meta leading-relaxed text-ink">
                {harness.contextPreview}
              </pre>
            ) : (
              <p className="mt-1 text-gray-500">
                No project material attached. Use Add to message to attach it.
              </p>
            )}
          </div>
          <button type="button" onClick={onOpenSettings}>
            Instructions and tools
          </button>
        </div>
      )}
    </section>
  );
}
