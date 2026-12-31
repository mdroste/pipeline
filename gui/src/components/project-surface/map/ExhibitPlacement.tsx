import { useId, useState } from "react";
import {
  Button,
  Checkbox,
  EmptyState,
  Fold,
  Notice,
  Select,
  Sheet,
} from "../../../ui";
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
  const placementLabel = useId();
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
            "Place " + (replacement || asset),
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
            throw new Error(`${path}: ${workbenchErrorMessage(e)}`);
          }
        }
        setChanges(preview);
      }
    } catch (e) {
      setChanges([]);
      setError(
        (changes.length
          ? "Couldn’t stage the edits. "
          : "Couldn’t preview the placements. ") + workbenchErrorMessage(e),
      );
    } finally {
      setBusy(false);
    }
  }
  return (
    <Sheet
      open
      title="Use in outputs"
      width={480}
      onClose={() => {
        if (!busy) onClose();
      }}
    >
      <div className="space-y-4 p-4 text-ui-label">
        <p className="break-all font-mono">{asset}</p>
        <p className="text-ink-muted">
          Each placement links to the project file. To keep a delivered version
          fixed, choose a versioned file.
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
            <div className="space-y-1">
              <span id={placementLabel} className="ui-field-label">
                Placement
              </span>
              <Select
                labelledBy={placementLabel}
                className="w-full"
                value={replacement}
                disabled={busy}
                onChange={(value) => {
                  setReplacement(value);
                  setChanges([]);
                  setError("");
                }}
                options={[
                  { value: "", label: "Insert a link to it" },
                  ...alternates.map((p) => ({
                    value: p,
                    label: `Update existing placement to ${p}`,
                  })),
                ]}
              />
            </div>
          )}
          <fieldset className="space-y-1">
            <legend>Output sources</legend>
            {candidates.map((p) => (
              <Checkbox
                key={p}
                className="break-all"
                label={p}
                checked={selected.includes(p)}
                onChange={(checked) =>
                  setSelected(
                    checked
                      ? [...selected, p]
                      : selected.filter((s) => s !== p),
                  )
                }
              />
            ))}
            {!candidates.length && (
              <EmptyState
                compact
                title="No TeX or Markdown output sources found."
              />
            )}
          </fieldset>
        </fieldset>
        {changes.map((c) => (
          <Fold
            key={c.source.path}
            open
            title={`${c.source.path} · line ${c.line}`}
          >
            {c.before && (
              <pre className="whitespace-pre-wrap break-all text-ink-muted">
                {c.before}
              </pre>
            )}
            <pre className="whitespace-pre-wrap break-all">{c.after}</pre>
          </Fold>
        ))}
        {error && (
          <Notice tone="error" role="alert">
            {error}
          </Notice>
        )}
        <Button
          disabled={busy || !selected.length}
          onClick={() => void submit()}
        >
          {busy
            ? changes.length
              ? "Staging edits…"
              : "Previewing…"
            : changes.length
              ? "Stage and review edits"
              : "Preview placements"}
        </Button>
      </div>
    </Sheet>
  );
}
