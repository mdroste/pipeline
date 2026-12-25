// One file of an assistant edit: its changes, and accepting them.
import SourceDiff from "../../file-workspace/SourceDiff";
import { useEffect, useMemo, useState } from "react";
import {
  projectClient,
  type Checkpoint,
  type ProjectRecord,
  type SnapshotPreview,
} from "../../../lib/projectClient";
import { workbenchErrorMessage } from "../../../lib/workbenchError";
import { lineDiff } from "../../../lib/diff";
import { Spinner } from "../../../ui";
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
  const [loaded, setLoaded] = useState<{
    path: string;
    sides: [SnapshotPreview | null, SnapshotPreview | null];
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
        if (!disposed) onError(workbenchErrorMessage(error));
      });
    return () => {
      disposed = true;
    };
  }, [baseHash, proposedHash, onError, path, workspaceId]);
  const sides = loaded?.path === path ? loaded.sides : null;
  // A diff still on screen from an earlier capture is not what would be saved.
  const current =
    sides?.[0]?.hash === baseHash && sides?.[1]?.hash === proposedHash;
  const diff = useMemo(
    () =>
      sides && sides.every((side) => side === null || side.text !== null)
        ? lineDiff(sides[0]?.text ?? "", sides[1]?.text ?? "")
        : null,
    [sides],
  );
  if (!sides) return <Spinner label="Loading changes…" />;
  return (
    <div className="max-h-[32rem] overflow-auto rounded-md border border-line p-3">
      <h4 className="mb-3 font-mono text-xs">{path}</h4>
      {diff ? (
        <SourceDiff
          key={path}
          before={sides[0]?.text ?? ""}
          after={sides[1]?.text ?? ""}
          path={path}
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
              <h5 className="mb-2 text-xs">{i ? "Proposed" : "Before"}</h5>
              {side?.imageUrl ? (
                <img
                  src={side.imageUrl}
                  alt={i ? "Proposed file" : "Original file"}
                />
              ) : (
                <p className={muted}>
                  {side
                    ? `Binary or large file · ${side.size} bytes`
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
