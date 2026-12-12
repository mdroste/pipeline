import { createPortal } from "react-dom";
import useModalDialog from "../../hooks/useModalDialog";
import { lazy, Suspense, useEffect, useState } from "react";
import { scriptClient } from "../../lib/scriptClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { ResearchExecution } from "../../lib/workbench/executionTypes";

const PdfReader = lazy(() => import("../file-workspace/PdfReader"));
const ImageViewer = lazy(() => import("../file-workspace/viewers/ImageViewer"));
export interface Figure {
  id: string;
  name: string;
  label: string;
  load: () => Promise<string>;
  note?: string;
}
type Output = { artifactId: string; path: string; sizeBytes?: number };

export function outputs(run: ResearchExecution): Output[] {
  const files = run.outputManifest?.artifacts;
  return Array.isArray(files)
    ? files.filter(
        (f) => typeof f?.artifactId === "string" && typeof f.path === "string",
      )
    : [];
}
export function figures(workspaceId: string, run: ResearchExecution): Figure[] {
  if (run.validation.processStarted === false) return [];
  return outputs(run)
    .filter((file) => /\.(png|jpe?g|gif|webp|pdf)$/i.test(file.path))
    .map((file) => {
      const unchanged = run.validation.unchangedPreexistingOutputs;
      const note =
        Array.isArray(unchanged) && unchanged.includes(file.path)
          ? "Unchanged from before this run"
          : run.outcome !== "completed"
            ? "Incomplete run · check this output"
            : run.validation.importedFrom
              ? "Imported output"
              : undefined;
      return {
        id: run.id + "/" + file.artifactId + "/" + file.path,
        name: file.path,
        label: `${file.path} · ${new Date(run.createdAt).toLocaleString()} · ${run.id.slice(-6)}`,
        note,
        load: () =>
          (file.sizeBytes ?? 0) > 32 * 1024 * 1024
            ? Promise.reject(
                new Error(
                  "This output is larger than the 32 MiB preview limit.",
                ),
              )
            : scriptClient.preview(workspaceId, run.id, file.artifactId),
      };
    });
}
function Panel({ figure, large }: { figure: Figure; large: boolean }) {
  const [data, setData] = useState("");
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    let live = true;
    setError("");
    void figure.load().then(
      (value) => {
        if (live) setData(value);
      },
      (e) => {
        if (live) setError(workbenchErrorMessage(e));
      },
    );
    return () => {
      live = false;
    };
  }, [figure.id, retry]);
  const ext = figure.name.split(".").pop()?.toLowerCase();
  return (
    <div className="min-w-0 flex-1">
      <div className="flex items-center gap-2">
        <span title={figure.label} className="min-w-0 truncate">
          {figure.label}
        </span>
        <button
          className="file-action shrink-0"
          disabled={!data}
          onClick={() =>
            void scriptClient
              .export(figure.name, data)
              .catch((e) => setError(workbenchErrorMessage(e)))
          }
        >
          Export copy…
        </button>
      </div>
      {figure.note && <p className="text-ink-muted">{figure.note}</p>}
      {error ? (
        <p role="alert">
          {error}{" "}
          <button className="underline" onClick={() => setRetry((n) => n + 1)}>
            Retry
          </button>
        </p>
      ) : !data ? (
        <p>Loading figure…</p>
      ) : (
        <div
          className="flex min-w-0 flex-col overflow-hidden rounded border border-line"
          style={{ height: large ? "74vh" : "clamp(10rem, 26vh, 20rem)" }}
        >
          <Suspense fallback={<p>Opening preview…</p>}>
            {ext === "pdf" ? (
              <PdfReader
                title={figure.name}
                documentKey={figure.id}
                positionKey={figure.id}
                load={() => Promise.resolve(data)}
              />
            ) : (
              <ImageViewer
                alt={figure.name}
                bytes={Math.floor(data.length * 0.75)}
                src={`data:image/${ext === "jpg" ? "jpeg" : ext};base64,${data}`}
              />
            )}
          </Suspense>
        </div>
      )}
    </div>
  );
}
export default function Figures({
  items,
  history = [],
}: {
  items: Figure[];
  history?: Figure[];
}) {
  const [index, setIndex] = useState(0);
  const [compare, setCompare] = useState("");
  const [large, setLarge] = useState(false);
  const dialog = useModalDialog<HTMLDivElement>(
    () => setLarge(false),
    large && items.length > 0,
    true,
  );
  const current = items[index] ?? items[0];
  if (!current) return null;
  const others = [...history, ...items].filter((f) => f.id !== current.id);
  const prior = others.find((f) => f.id === compare);
  const content = (
    <section aria-label="Plots" className="my-1 space-y-1">
      <div className="flex flex-wrap items-center gap-1">
        <strong>
          Plots · {items.indexOf(current) + 1} / {items.length}
        </strong>
        <button
          type="button"
          className="file-action"
          onClick={() => setLarge(!large)}
        >
          {large ? "Close enlarged plots" : "Enlarge plots"}
        </button>
        {items.length > 1 && (
          <>
            <button
              className="file-action"
              disabled={index === 0}
              onClick={() => setIndex(index - 1)}
            >
              Previous plot
            </button>
            <button
              className="file-action"
              disabled={index >= items.length - 1}
              onClick={() => setIndex(index + 1)}
            >
              Next plot
            </button>
          </>
        )}
        {others.length > 0 && (
          <select
            aria-label="Compare plots"
            className="max-w-64 truncate rounded border border-line bg-surface"
            value={prior?.id ?? ""}
            onChange={(e) => setCompare(e.target.value)}
          >
            <option value="">Compare with…</option>
            {others.map((f) => (
              <option key={f.id} value={f.id}>
                {f.label}
              </option>
            ))}
          </select>
        )}
      </div>
      <div className="flex gap-2">
        <Panel key={current.id} figure={current} large={large} />
        {prior && <Panel key={prior.id} figure={prior} large={large} />}
      </div>
    </section>
  );
  return large
    ? createPortal(
        <div
          ref={dialog}
          tabIndex={-1}
          role="dialog"
          aria-modal="true"
          aria-label="Enlarged plots"
          className="fixed inset-0 z-50 overflow-auto bg-surface p-4 text-xs text-ink"
        >
          {content}
        </div>,
        document.body,
      )
    : content;
}
