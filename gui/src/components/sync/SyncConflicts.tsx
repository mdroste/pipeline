import { useState } from "react";
import {
  dropboxSyncClient,
  type SyncConflict,
  type SyncResolution,
} from "../../lib/dropboxSyncClient";
import { deleteConversation } from "../conversationActions";
import { confirmDialog } from "../DialogService";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import { dateTimeLabel } from "../../lib/time";

export default function SyncConflicts({
  conflicts,
  count,
  disabled,
  onResolve,
  onDeleted,
}: {
  conflicts: SyncConflict[];
  count: number;
  disabled: boolean;
  onResolve: (resolution: SyncResolution) => Promise<unknown>;
  /** A conversation was deleted here too, which a sync settles. */
  onDeleted: () => Promise<unknown>;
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
  const deleteHere = async (conflict: SyncConflict) => {
    try {
      setError("");
      const { entityId: id, title } = conflict;
      if (await deleteConversation({ id, title })) await onDeleted();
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
        never permanently deletes research. To hide something on every computer,
        delete the project (it moves to Deleted projects) or archive the
        conversation.
      </p>
      {error && (
        <Notice
          tone="error"
          role="alert"
          title="Couldn't resolve the conflict."
        >
          <p>{error}</p>
        </Notice>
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
            <div className="flex flex-wrap gap-2">
              <Button
                disabled={disabled}
                onClick={() => void resolve(conflict, null)}
              >
                Keep this computer
              </Button>
              {conflict.kind === "sessions" &&
                conflict.versions.every((version) => version.deleted) && (
                  <Button
                    disabled={disabled}
                    onClick={() => void deleteHere(conflict)}
                  >
                    Delete here too
                  </Button>
                )}
            </div>
            {conflict.versions.map((version) => (
              <div
                key={version.id}
                className="space-y-2 border-t border-line pt-2"
              >
                <p className="text-xs font-medium">
                  {version.deviceName} · {dateTimeLabel(version.createdAt)}
                  {version.deleted ? " · Deleted on that computer" : ""}
                </p>
                {!version.deleted && (
                  <>
                    <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-words rounded bg-sunken p-2 text-xs">
                      {details[version.id] ?? version.preview}
                    </pre>
                    <div className="flex flex-wrap gap-2">
                      <Button
                        disabled={disabled}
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
                        Open full record
                      </Button>
                      <Button
                        disabled={disabled}
                        onClick={() => void resolve(conflict, version.id)}
                      >
                        Use version from {version.deviceName}
                      </Button>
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
