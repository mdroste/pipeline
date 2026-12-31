// One file of an assistant edit: its changes, and accepting them.
import SourceDiff from "../../file-workspace/SourceDiff";
import { useEffect, useState } from "react";
import {
  projectClient,
  type Checkpoint,
  type ProjectRecord,
  type SnapshotPreview,
} from "../../../lib/projectClient";
import { formatBytes } from "../../../lib/format";
import { workbenchErrorMessage } from "../../../lib/workbenchError";
import { Button, Notice, Spinner } from "../../../ui";
import { muted } from "../shared";

export default function ChangePreview({
  workspaceId,
  record,
  path,
  canAccept,
  onError,
  onRefused,
  onAccepted,
}: {
  workspaceId: string;
  record: ProjectRecord<Checkpoint>;
  path: string;
  canAccept: boolean;
  onError: (message: string) => void;
  /** Hears why an acceptance was refused; the diff shows the reason too. */
  onRefused: (cause: unknown) => void;
  onAccepted: () => Promise<void>;
}) {
  const checkpoint = record.body;
  // Every project refresh delivers a new checkpoint object, so the preview
  // reloads only when this file's snapshots change. The previous diff stays
  // on screen meanwhile, keeping hunk choices and the scroll position.
  const baseHash = checkpoint.base[path]?.hash;
  const proposedHash = checkpoint.proposed[path]?.hash;
  const [attempt, setAttempt] = useState(0);
  const [loaded, setLoaded] = useState<{
    path: string;
    sides: [SnapshotPreview | null, SnapshotPreview | null] | null;
  } | null>(null);
  useEffect(() => {
    let disposed = false;
    void Promise.all(
      [baseHash, proposedHash].map((hash) =>
        hash ? projectClient.preview(workspaceId, hash) : Promise.resolve(null),
      ),
    )
      .then((result) => {
        if (!disposed)
          setLoaded({
            path,
            sides: result as [SnapshotPreview | null, SnapshotPreview | null],
          });
      })
      .catch((error) => {
        if (!disposed) {
          setLoaded({ path, sides: null });
          onError(workbenchErrorMessage(error));
        }
      });
    return () => {
      disposed = true;
    };
  }, [attempt, baseHash, proposedHash, onError, path, workspaceId]);
  if (loaded?.path === path && !loaded.sides)
    return (
      <Notice
        tone="error"
        action={
          <Button
            size="sm"
            onClick={() => {
              setLoaded(null);
              setAttempt((value) => value + 1);
            }}
          >
            Retry
          </Button>
        }
      >
        Couldn’t load changes for {path}.
      </Notice>
    );
  const sides = loaded?.path === path ? loaded.sides : null;
  // A diff still on screen from an earlier capture is not what would be saved.
  const current =
    sides?.[0]?.hash === baseHash && sides?.[1]?.hash === proposedHash;
  if (!sides) return <Spinner label="Loading changes…" />;
  return (
    <div className="edit-diff">
      <h4 className="edit-diff-path">{path}</h4>
      {sides.every((side) => side === null || side.text !== null) ? (
        <SourceDiff
          key={path}
          before={sides[0]?.text ?? ""}
          after={sides[1]?.text ?? ""}
          onAccept={
            canAccept &&
            current &&
            sides[0]?.text != null &&
            sides[1]?.text != null
              ? async (content) => {
                  try {
                    await projectClient.mutate(workspaceId, {
                      action: "acceptChanges",
                      checkpointId: record.id,
                      path,
                      content,
                      expectedRevision: record.revision,
                    });
                  } catch (cause) {
                    onRefused(cause);
                    throw cause;
                  }
                  await onAccepted();
                }
              : undefined
          }
        />
      ) : (
        <div className="grid grid-cols-2 gap-3">
          {sides.map((side, i) => (
            <div key={i}>
              <h5 className="mb-2 text-ui-meta">{i ? "Proposed" : "Before"}</h5>
              {side?.imageUrl ? (
                <img
                  src={side.imageUrl}
                  alt={i ? "Proposed file" : "Original file"}
                />
              ) : (
                <p className={muted}>
                  {side
                    ? `Binary or large file · ${formatBytes(side.size)}`
                    : "File absent"}
                </p>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
