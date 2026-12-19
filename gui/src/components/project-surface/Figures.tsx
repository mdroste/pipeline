import { lazy, Suspense, useEffect, useState } from "react";
import { scriptClient } from "../../lib/scriptClient";
import { dateTimeLabel } from "../../lib/time";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { ResearchExecution } from "../../lib/workbench/executionTypes";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";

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
        label: `${file.path} · ${dateTimeLabel(run.createdAt)}`,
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
        <Button
          size="sm"
          className="shrink-0"
          disabled={!data}
          onClick={() =>
            void scriptClient
              .export(figure.name, data)
              .catch((e) =>
                setError(
                  "Couldn't export the copy. " + workbenchErrorMessage(e),
                ),
              )
          }
        >
          Export copy…
        </Button>
      </div>
      {figure.note && <p className="text-ink-muted">{figure.note}</p>}
      {error ? (
        <Notice
          tone="error"
          role="alert"
          action={
            <Button size="sm" onClick={() => setRetry((n) => n + 1)}>
              Retry
            </Button>
          }
        >
          {error}
        </Notice>
      ) : !data ? (
        <Spinner inline label="Loading plot…" />
      ) : (
        <div
          className="flex min-w-0 flex-col overflow-hidden rounded border border-line"
          style={{ height: large ? "70vh" : "clamp(10rem, 26vh, 20rem)" }}
        >
          <Suspense fallback={<Spinner label="Opening preview…" />}>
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
  const current = items[index] ?? items[0];
  if (!current) return null;
  const others = [...history, ...items].filter((f) => f.id !== current.id);
  const prior = others.find((f) => f.id === compare);
  const position = `${items.indexOf(current) + 1} / ${items.length}`;
  const controls = (
    <>
      {items.length > 1 && (
        <>
          <Button
            size="sm"
            disabled={index === 0}
            onClick={() => setIndex(index - 1)}
          >
            Previous plot
          </Button>
          <Button
            size="sm"
            disabled={index >= items.length - 1}
            onClick={() => setIndex(index + 1)}
          >
            Next plot
          </Button>
        </>
      )}
      {others.length > 0 && (
        <Select
          label="Compare plots"
          size="sm"
          className="max-w-64"
          value={prior?.id ?? ""}
          onChange={setCompare}
          placeholder="Compare with…"
          options={[
            ...(prior ? [{ value: "", label: "No comparison" }] : []),
            ...others.map((f) => ({ value: f.id, label: f.label })),
          ]}
        />
      )}
    </>
  );
  const panels = (
    <div className="flex gap-2">
      <Panel key={current.id} figure={current} large={large} />
      {prior && <Panel key={prior.id} figure={prior} large={large} />}
    </div>
  );
  if (large)
    return (
      <Dialog
        open
        size="xl"
        title={`Plots · ${position}`}
        closeLabel="Close enlarged plots"
        onClose={() => setLarge(false)}
        toolbar={
          items.length > 1 || others.length > 0 ? (
            <div className="flex flex-wrap items-center gap-1">{controls}</div>
          ) : undefined
        }
        bodyClassName="text-ui-meta"
      >
        {panels}
      </Dialog>
    );
  return (
    <section aria-label="Plots" className="my-1 space-y-1">
      <div className="flex flex-wrap items-center gap-1">
        <strong>Plots · {position}</strong>
        <Button size="sm" onClick={() => setLarge(true)}>
          Enlarge plots
        </Button>
        {controls}
      </div>
      {panels}
    </section>
  );
}
