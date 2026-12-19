import { useId, useState, type ReactNode } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import {
  operation,
  reference,
  type OpenResearchObject,
} from "../../lib/deskClient";
import {
  programClient,
  type Artifact,
  type Choices,
  type ObjectChoice,
} from "../../lib/programClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { Button, Select, TextField } from "../../ui";
import { editStateLabel } from "../project-surface/shared";
import {
  button,
  input,
  card,
  muted,
  type DeskProps,
} from "../research-desk/shared";
export { button, input, card, muted, operation, reference };
export type { DeskProps };
export const lines = (s: string) =>
  s
    .split("\n")
    .map((v) => v.trim())
    .filter(Boolean);
export const key = (r: OpenResearchObject) =>
  JSON.stringify([r.kind, r.id, r.revision, r.start ?? null, r.end ?? null]);
export function Field({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <label className="block space-y-1 text-ui-label">
      <span>{label}</span>
      {children}
    </label>
  );
}
export function Inspect({
  value,
  label = "View saved record",
}: {
  value: unknown;
  label?: string;
}) {
  return (
    <details className="text-xs">
      <summary>{label}</summary>
      <pre className="max-h-80 overflow-auto whitespace-pre-wrap break-words pt-2">
        {JSON.stringify(value, null, 2)}
      </pre>
    </details>
  );
}
export function ObjectSelect({
  choices,
  value,
  onChange,
  label = "Source object",
  filter,
}: {
  choices: ObjectChoice[];
  value: OpenResearchObject | null;
  onChange: (v: OpenResearchObject | null) => void;
  label?: string;
  filter?: (o: ObjectChoice) => boolean;
}) {
  const shown = choices.filter(filter ?? (() => true));
  const labelId = useId();
  return (
    <div className="space-y-1 text-ui-label">
      <span id={labelId} className="block">
        {label}
      </span>
      <Select
        labelledBy={labelId}
        className="w-full"
        placeholder="Choose saved evidence"
        value={value ? key(value) : ""}
        onChange={(chosen) =>
          onChange(
            shown.find((o) => key(o.reference) === chosen)?.reference ?? null,
          )
        }
        options={shown.map((o) => ({
          value: key(o.reference),
          label: `${o.label} · ${o.recordKind ?? o.reference.kind} · ${o.reference.revision.slice(0, 8)}`,
        }))}
      />
    </div>
  );
}
export function Sources({
  sources,
  choices,
  onChange,
  onOpen,
}: {
  sources: OpenResearchObject[];
  choices: ObjectChoice[];
  onChange: (r: OpenResearchObject[]) => void;
  onOpen: DeskProps["onOpen"];
}) {
  return (
    <div className="space-y-2">
      <ObjectSelect
        choices={choices}
        value={null}
        label="Add exact source"
        onChange={(r) => {
          if (r && !sources.some((s) => key(s) === key(r)))
            onChange([...sources, r]);
        }}
      />
      {sources.map((s) => (
        <div key={key(s)} className="flex items-center gap-2 text-xs">
          <button
            className="flex-1 text-left underline"
            onClick={() => onOpen(s)}
          >
            {choices.find((c) => key(c.reference) === key(s))?.label ?? s.kind}{" "}
            · {s.revision.slice(0, 8)}
          </button>
          <Button
            size="sm"
            onClick={() => onChange(sources.filter((r) => key(r) !== key(s)))}
          >
            Remove
          </Button>
        </div>
      ))}
    </div>
  );
}
export function Artifacts({
  workspaceId,
  recordId,
  artifacts,
  choices,
  onError,
  onChanged,
}: {
  workspaceId: string;
  recordId: string;
  artifacts: Artifact[];
  choices: Choices | null;
  onError: DeskProps["onError"];
  onChanged?: DeskProps["onChanged"];
}) {
  const [preview, setPreview] = useState<{
      artifact: Artifact;
      base64: string;
    } | null>(null),
    [checkpoint, setCheckpoint] = useState(""),
    [path, setPath] = useState(""),
    [expected, setExpected] = useState(""),
    [selected, setSelected] = useState(""),
    [busy, setBusy] = useState(false),
    [notice, setNotice] = useState("");
  const run = async (fn: () => Promise<unknown>) => {
    if (busy) return;
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      onError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap gap-2">
        {artifacts.map((a) => (
          <div key={a.id} className="flex gap-1">
            <Button
              size="sm"
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  setSelected(a.id);
                  setPreview({
                    artifact: a,
                    ...(await programClient.call(workspaceId, {
                      action: "artifact",
                      id: a.id,
                    })),
                  });
                })
              }
            >
              Preview {a.extension.toUpperCase()}
            </Button>
            <Button
              size="sm"
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  const path = await save({
                    defaultPath: `research-asset.${a.extension}`,
                  });
                  if (path)
                    await programClient.call(workspaceId, {
                      action: "exportArtifact",
                      id: a.id,
                      path,
                    });
                })
              }
            >
              Export
            </Button>
          </div>
        ))}
      </div>
      {preview &&
        (["png", "svg"].includes(preview.artifact.extension) ? (
          <img
            className="max-h-[36rem] max-w-full bg-white"
            alt="Generated scientific figure from retained numeric sources"
            src={`data:image/${preview.artifact.extension === "svg" ? "svg+xml" : "png"};base64,${preview.base64}`}
          />
        ) : ["md", "tex", "csv", "json"].includes(
            preview.artifact.extension,
          ) ? (
          <pre className="max-h-80 overflow-auto whitespace-pre-wrap text-xs">
            {new TextDecoder().decode(
              Uint8Array.from(atob(preview.base64), (c) => c.charCodeAt(0)),
            )}
          </pre>
        ) : (
          <p className={muted}>Export the PDF to open it in your PDF reader.</p>
        ))}
      <details className="space-y-2 text-xs">
        <summary>Add the selected file to a working copy for review</summary>
        <Select
          label="File to add"
          className="w-full"
          placeholder="Choose a file"
          value={selected}
          onChange={setSelected}
          options={artifacts.map((a) => ({
            value: a.id,
            label: a.extension.toUpperCase(),
          }))}
        />
        <Select
          label="Publication task copy"
          className="w-full"
          placeholder="Choose an open task copy"
          value={checkpoint}
          onChange={setCheckpoint}
          options={(choices?.checkpoints ?? [])
            .filter((c) => ["isolated", "review"].includes(c.body.state))
            .map((c) => ({
              value: c.id,
              label: `${c.body.taskId} · ${editStateLabel(c.body.state)}`,
            }))}
        />
        <TextField
          label="Relative destination file"
          value={path}
          onChange={(e) => setPath(e.target.value)}
          placeholder="figures/result.pdf"
        />
        <TextField
          label="Current file hash (blank for a new file)"
          value={expected}
          onChange={(e) => setExpected(e.target.value)}
        />
        <Button
          size="sm"
          disabled={busy || !selected || !checkpoint || !path}
          onClick={() =>
            void run(async () => {
              await programClient.call(workspaceId, {
                action: "stage",
                recordId,
                artifactId: selected,
                checkpointId: checkpoint,
                path,
                expectedHash: expected || null,
              });
              onChanged?.();
              setNotice(
                "Added to the working copy. Open Assistant edits to check and accept the change.",
              );
            })
          }
        >
          Add to working copy
        </Button>
      </details>
      {notice && (
        <p role="status" className={muted}>
          {notice}
        </p>
      )}
    </div>
  );
}
