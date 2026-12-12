import { useState } from "react";
import { Sheet } from "../../../ui";
import { studioClient } from "../../../lib/studioClient";
import { stageOutputEdits } from "../../../lib/stageOutputEdits";
import { placeExhibit, type Placement } from "../../../lib/exhibitPlacement";
import { workbenchErrorMessage } from "../../../lib/workbenchError";

interface Props {
  workspaceId: string;
  asset: string;
  paths: string[];
  assets: string[];
  onClose: () => void;
  onReview: (id: string) => void;
}

export default function ExhibitPlacement({
  workspaceId,
  asset,
  paths,
  assets,
  onClose,
  onReview,
}: Props) {
  const [selected, setSelected] = useState<string[]>([]);
  const [replacement, setReplacement] = useState("");
  const [busy, setBusy] = useState(false);
  const [changes, setChanges] = useState<Placement[]>([]);
  const [error, setError] = useState("");
  const candidates = paths.filter(
    (p) => /\.(tex|qmd|rmd|md)$/i.test(p) && p !== asset,
  );
  const alternates = assets.filter(
    (p) =>
      p !== asset &&
      p.split(".").pop()?.toLowerCase() ===
        asset.split(".").pop()?.toLowerCase(),
  );
  async function submit() {
    setBusy(true);
    setError("");
    try {
      if (changes.length)
        onReview(
          await stageOutputEdits(
            workspaceId,
            "Place exhibit " + (replacement || asset),
            changes,
          ),
        );
      else {
        const preview = [];
        for (const path of selected) {
          try {
            preview.push(
              placeExhibit(
                await studioClient.editor(workspaceId, path, null),
                asset,
                replacement || undefined,
              ),
            );
          } catch (e) {
            throw new Error(path + " — " + workbenchErrorMessage(e));
          }
        }
        setChanges(preview);
      }
    } catch (e) {
      setChanges([]);
      setError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Sheet
      open
      title="Use exhibit in outputs"
      width={480}
      onClose={() => {
        if (!busy) onClose();
      }}
    >
      <div className="space-y-4 p-4 text-ui-label">
        <p className="break-all font-mono">{asset}</p>
        <p className="text-ink-muted">
          Each placement links to the project file. To keep a delivered version
          fixed, choose a versioned exhibit file.
        </p>
        <fieldset
          disabled={busy}
          className="space-y-3"
          onChange={() => {
            setChanges([]);
            setError("");
          }}
        >
          {alternates.length > 0 && (
            <label className="block">
              Placement
              <select
                className="ui-input w-full"
                value={replacement}
                onChange={(e) => setReplacement(e.target.value)}
              >
                <option value="">Insert a linked exhibit</option>
                {alternates.map((p) => (
                  <option key={p} value={p}>
                    Update existing placement to {p}
                  </option>
                ))}
              </select>
            </label>
          )}
          <fieldset className="space-y-1">
            <legend>Output sources</legend>
            {candidates.map((p) => (
              <label key={p} className="flex items-center gap-2 break-all">
                <input
                  type="checkbox"
                  checked={selected.includes(p)}
                  onChange={(e) =>
                    setSelected(
                      e.target.checked
                        ? [...selected, p]
                        : selected.filter((s) => s !== p),
                    )
                  }
                />
                {p}
              </label>
            ))}
            {!candidates.length && (
              <p>No TeX or Markdown output sources were found.</p>
            )}
          </fieldset>
        </fieldset>
        {changes.map((c) => (
          <details key={c.source.path} open>
            <summary>
              {c.source.path} · line {c.line}
            </summary>
            {c.before && (
              <pre className="whitespace-pre-wrap break-all text-ink-muted">
                {c.before}
              </pre>
            )}
            <pre className="whitespace-pre-wrap break-all">{c.after}</pre>
          </details>
        ))}
        {error && <p role="alert">{error}</p>}
        <button
          className="ui-button"
          disabled={busy || !selected.length}
          onClick={() => void submit()}
        >
          {busy
            ? "Working…"
            : changes.length
              ? "Stage and review edits"
              : "Preview placements"}
        </button>
      </div>
    </Sheet>
  );
}
