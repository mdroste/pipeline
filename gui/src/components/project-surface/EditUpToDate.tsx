import { useState } from "react";
import {
  projectClient,
  type Checkpoint,
  type EditUpdate,
  type ProjectRecord,
} from "../../lib/projectClient";
import { muted, type SurfaceApi } from "./shared";
import { Button, Notice } from "../../ui";

/** The file an acceptance refusal names when it changed in the folder after
 * the edit started. The text is `external_change` in `tasks/application.rs`. */
export function externalChangePath(cause: unknown): string | null {
  const message = (cause as { message?: unknown } | null)?.message;
  if (typeof message !== "string") return null;
  return (
    /^External change detected in (.+); no changes applied/.exec(
      message,
    )?.[1] ?? null
  );
}

/** Offered where an acceptance was refused because `path` changed in the
 * folder, such as with a pull. A clean merge becomes the edit's new proposal,
 * reviewed like any other; overlapping changes are shown, and nothing changes. */
export default function EditUpToDate({
  workspaceId,
  record,
  path,
  run,
  onMerged,
}: {
  workspaceId: string;
  record: ProjectRecord<Checkpoint>;
  path: string;
  run: SurfaceApi["run"];
  onMerged: (revision: number) => void;
}) {
  const [update, setUpdate] = useState<EditUpdate | null>(null);
  const overlaps =
    update?.conflicts.flatMap((file) =>
      file.conflicts.map((conflict, i) => ({
        ...conflict,
        label: `${file.path} · overlap ${i + 1} of ${file.conflicts.length}`,
      })),
    ) ?? [];
  return (
    <Notice tone="warning">
      <div className="space-y-3">
        <p>
          {path} changed in your folder after this edit started, for example
          with a pull. Bring the edit up to date to merge those changes into it.
          You review the result before anything reaches your folder.
        </p>
        <Button
          size="sm"
          onClick={() =>
            void run(async () => {
              const result = (await projectClient.mutate<Checkpoint>(
                workspaceId,
                {
                  action: "bringUpToDate",
                  checkpointId: record.id,
                  expectedRevision: record.revision,
                },
              )) as EditUpdate;
              setUpdate(result);
              if (
                !result.conflicts.length &&
                result.revision !== record.revision
              )
                onMerged(result.revision);
            })
          }
        >
          Bring this edit up to date
        </Button>
        {update && !overlaps.length && update.revision === record.revision && (
          <p className={muted}>
            This edit is already up to date with your folder.
          </p>
        )}
        {overlaps.length > 0 && (
          <section aria-label="Overlapping changes" className="space-y-3">
            <p>
              {overlaps.length === 1
                ? "One change in this edit overlaps"
                : `${overlaps.length} changes in this edit overlap`}{" "}
              changes in your folder, so nothing was changed. Change one side so
              they no longer overlap and try again, or discard this edit and ask
              for it again.
            </p>
            {overlaps.map((overlap) => (
              <div key={overlap.label}>
                <h4 className="mb-1 font-mono text-xs">{overlap.label}</h4>
                <div className="grid grid-cols-2 gap-3">
                  {(
                    [
                      ["In your folder", overlap.folder],
                      ["In this edit", overlap.edit],
                    ] as const
                  ).map(([side, text]) => (
                    <div key={side}>
                      <h5 className="mb-1 text-xs">{side}</h5>
                      <pre className="max-h-48 overflow-auto whitespace-pre-wrap rounded-md border border-line p-2 font-mono text-xs">
                        {text || "(removed)"}
                      </pre>
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </section>
        )}
      </div>
    </Notice>
  );
}
