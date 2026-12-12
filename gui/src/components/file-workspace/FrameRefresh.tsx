import { useState } from "react";
import { createTwoFilesPatch } from "diff";
import { compareFrames, updateFrames } from "../../lib/deckOrigins";
import { stageOutputEdits } from "../../lib/stageOutputEdits";
import { studioClient, type EditorFile } from "../../lib/studioClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export default function FrameRefresh({
  workspaceId,
  source,
  parentPath,
  onReview,
}: {
  workspaceId: string;
  source: EditorFile;
  parentPath: string;
  onReview: (id: string) => void;
}) {
  const [comparison, setComparison] =
    useState<Awaited<ReturnType<typeof compareFrames>>>();
  const [parentHash, setParentHash] = useState("");
  const [selected, setSelected] = useState<number[]>([]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function compare() {
    setBusy(true);
    setError("");
    setComparison(undefined);
    setSelected([]);
    try {
      const parent = await studioClient.editor(workspaceId, parentPath, null);
      setComparison(await compareFrames(source, parent));
      setParentHash(parent.hash);
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  async function stage() {
    if (!comparison) return;
    setBusy(true);
    setError("");
    try {
      if (
        (await studioClient.editor(workspaceId, parentPath, null)).hash !==
        parentHash
      )
        throw new Error("The parent deck changed. Check its frames again.");
      const content = updateFrames(
        source,
        comparison.updates.filter((u) => selected.includes(u.origin)),
      );
      onReview(
        await stageOutputEdits(
          workspaceId,
          "Refresh frames from " + parentPath,
          [{ source, content }],
        ),
      );
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="space-y-2 border-b border-line pb-3">
      <button
        className="ui-button"
        disabled={busy}
        onClick={() => void compare()}
      >
        Check frames from {parentPath}
      </button>
      {comparison && (
        <>
          {comparison.updates.map((u) => (
            <div key={u.origin}>
              <label className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={selected.includes(u.origin)}
                  onChange={(e) =>
                    setSelected(
                      e.target.checked
                        ? [...selected, u.origin]
                        : selected.filter((i) => i !== u.origin),
                    )
                  }
                />
                {u.title}
              </label>
              <details>
                <summary>View frame changes</summary>
                <pre className="overflow-auto">
                  {createTwoFilesPatch(
                    source.path,
                    parentPath,
                    u.before,
                    u.after,
                  )}
                </pre>
              </details>
            </div>
          ))}
          {comparison.conflicts.length > 0 && (
            <p className="text-ink-muted">
              Review manually because the frame changed locally or its origin is
              ambiguous: {comparison.conflicts.join(", ")}.
            </p>
          )}
          {!comparison.updates.length && (
            <p>No matching frames have updates ready to stage.</p>
          )}
          {comparison.updates.length > 0 && (
            <button
              className="ui-button"
              disabled={!selected.length || busy}
              onClick={() => void stage()}
            >
              Stage selected frames
            </button>
          )}
        </>
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
