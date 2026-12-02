import { useState } from "react";
import {
  dropboxSyncClient,
  type SyncConflict,
  type SyncResolution,
} from "../../lib/dropboxSyncClient";
import { confirmDialog } from "../DialogService";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { button } from "../../ui/classes";

export default function SyncConflicts({
  conflicts,
  count,
  disabled,
  onResolve,
}: {
  conflicts: SyncConflict[];
  count: number;
  disabled: boolean;
  onResolve: (resolution: SyncResolution) => Promise<unknown>;
}) {
  const [details, setDetails] = useState<Record<string, string>>({});
  const [error, setError] = useState("");
  const resolve = async (conflict: SyncConflict, versionId: string | null) => {
    const confirmed = await confirmDialog(
      versionId
        ? "Use this reviewed version for the record on this computer and share that choice with your other computers? Earlier versions remain in sync history."
        : "Keep this computer's current record and share that choice with your other computers? Competing versions remain in sync history.",
      {
        title: "Resolve sync conflict",
        confirmLabel: versionId ? "Use selected version" : "Keep this computer",
      },
    );
    if (!confirmed) return;
    try {
      setError("");
      await onResolve({
        kind: conflict.kind,
        entityId: conflict.entityId,
        expectedHeads: conflict.heads,
        versionId,
      });
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    }
  };
  if (!count) return null;
  return (
    <section
      aria-label="Sync conflicts"
      className="space-y-3 border-t border-line pt-4"
    >
      <h3 className="font-semibold">
        {count} sync conflict{count === 1 ? "" : "s"}
      </h3>
      <p className="text-sm text-ink-muted">
        Both versions are kept. Review each record and choose what to use. Sync
        never permanently deletes research; archive a project or conversation to
        hide it on every computer.
      </p>
      {error && (
        <p role="alert" className="text-sm text-danger">
          {error}
        </p>
      )}
      {conflicts.map((conflict) => (
        <details
          key={`${conflict.kind}:${conflict.entityId}`}
          className="rounded border border-line p-3"
        >
          <summary className="cursor-pointer text-sm font-medium">
            {conflict.title}
          </summary>
          <div className="mt-3 space-y-3">
            <button
              type="button"
              disabled={disabled}
              className={button}
              onClick={() => void resolve(conflict, null)}
            >
              Keep this computer
            </button>
            {conflict.versions.map((version) => (
              <div
                key={version.id}
                className="space-y-2 border-t border-line pt-2"
              >
                <p className="text-xs font-medium">
                  {version.deviceName} ·{" "}
                  {new Date(version.createdAt).toLocaleString()}
                  {version.deleted ? " · Deleted on that computer" : ""}
                </p>
                {!version.deleted && (
                  <>
                    <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-words rounded bg-sunken p-2 text-xs">
                      {details[version.id] ?? version.preview}
                    </pre>
                    <div className="flex flex-wrap gap-2">
                      <button
                        type="button"
                        disabled={disabled}
                        className={button}
                        onClick={async () => {
                          try {
                            const value = await dropboxSyncClient.version(
                              version.id,
                            );
                            setDetails((old) => ({
                              ...old,
                              [version.id]: JSON.stringify(value, null, 2),
                            }));
                          } catch (cause) {
                            setError(workbenchErrorMessage(cause));
                          }
                        }}
                      >
                        View full record
                      </button>
                      <button
                        type="button"
                        disabled={disabled}
                        className={button}
                        onClick={() => void resolve(conflict, version.id)}
                      >
                        Use version from {version.deviceName}
                      </button>
                    </div>
                  </>
                )}
              </div>
            ))}
          </div>
        </details>
      ))}
      {count > conflicts.length && (
        <p className="text-xs text-ink-muted">
          Showing the first {conflicts.length}. Resolve these, then sync to
          review the rest.
        </p>
      )}
    </section>
  );
}
