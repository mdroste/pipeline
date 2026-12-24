// Compare a table or figure's file with its earlier copy from Git: changed
// lines for text, the cells that moved for a table the map reads, and the two
// copies side by side for an image or a PDF.

import { useEffect, useRef, useState } from "react";
import "./ProjectTools.css";
import { projectMapClient } from "../../../lib/project-map/client";
import {
  cellChanges,
  changedLines,
  earlierSource,
} from "../../../lib/project-map/earlier";
import type { EarlierCopy } from "../../../lib/project-map/types";
import { workbenchErrorMessage } from "../../../lib/workbenchError";
import Spinner from "../../../ui/Spinner";
import OverviewDialog from "../OverviewDialog";

export default function EarlierCompare({
  workspaceId,
  path,
  name,
  open,
  onClose,
}: {
  workspaceId: string;
  path: string;
  name: string;
  open: boolean;
  onClose: () => void;
}) {
  const [copy, setCopy] = useState<EarlierCopy | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!open) return;
    let live = true;
    setCopy(null);
    setError(null);
    projectMapClient
      .earlier(workspaceId, path)
      .then((found) => live && setCopy(found))
      .catch(
        (cause: unknown) =>
          live &&
          setError(
            "Couldn't read the earlier copy. " + workbenchErrorMessage(cause),
          ),
      );
    return () => {
      live = false;
    };
  }, [open, workspaceId, path]);

  return (
    <OverviewDialog
      title={`${name}: compare with the earlier copy`}
      open={open}
      onClose={onClose}
      error={error}
      onDismissError={() => setError(null)}
    >
      {!copy ? (
        !error && <Spinner label="Reading the earlier copy…" />
      ) : (
        <div className="earlier-compare">
          <p className="map-mono">{copy.path}</p>
          <p>{earlierSource(copy)}</p>
          <Readings copy={copy} />
          <Body copy={copy} />
        </div>
      )}
    </OverviewDialog>
  );
}

function Readings({ copy }: { copy: EarlierCopy }) {
  if (copy.readings.length < 2) return null;
  const changes = cellChanges(copy.readings[1], copy.readings[0]);
  return (
    <section>
      <h3>Cells that changed when Pipeline last read the table</h3>
      {changes.length ? (
        <table className="earlier-cells">
          <thead>
            <tr>
              <th scope="col">Row</th>
              <th scope="col">Column</th>
              <th scope="col">Before</th>
              <th scope="col">Now</th>
            </tr>
          </thead>
          <tbody>
            {changes.map((change) => (
              <tr key={`${change.row}:${change.column}`}>
                <th scope="row">
                  {change.label}
                  {change.line ? " (under it)" : ""}
                </th>
                <td>{change.column}</td>
                <td>
                  <del>{change.before}</del>
                </td>
                <td>
                  <ins>{change.after}</ins>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <p>
          No cell found in both readings changed value; the rows, columns or
          headings did.
        </p>
      )}
    </section>
  );
}

function Body({ copy }: { copy: EarlierCopy }) {
  if (copy.tooLarge)
    return (
      <p>The file is too large to compare here. Open it in Git instead.</p>
    );
  if (copy.kind === "binary")
    return <p>This file is not text, an image or a PDF, so it is not shown.</p>;
  if (!copy.earlier) return null;
  if (copy.kind === "text") {
    if (copy.now === null) return <p>The file is no longer in the folder.</p>;
    const rows = changedLines(copy.earlier, copy.now);
    if (!rows.length) return <p>The two copies have the same text.</p>;
    return (
      <section>
        <h3>Lines</h3>
        <ol className="earlier-lines">
          {rows.map((row, index) =>
            row.kind === "gap" ? (
              <li key={index} data-kind="gap">
                {row.count} unchanged {row.count === 1 ? "line" : "lines"}
              </li>
            ) : (
              <li key={index} data-kind={row.kind}>
                <span aria-hidden="true">
                  {row.kind === "add" ? "+" : row.kind === "del" ? "−" : " "}
                </span>
                <span className="sr-only">
                  {row.kind === "add"
                    ? "Added: "
                    : row.kind === "del"
                      ? "Removed: "
                      : ""}
                </span>
                <code>{row.text || " "}</code>
              </li>
            ),
          )}
        </ol>
      </section>
    );
  }
  const source = (data: string) => `data:${copy.mime};base64,${data}`;
  return (
    <div className="earlier-pair">
      <figure>
        {copy.kind === "image" ? (
          <img src={source(copy.earlier)} alt="Earlier copy" />
        ) : (
          <PdfFirstPage data={copy.earlier} label="Earlier copy" />
        )}
        <figcaption>Earlier</figcaption>
      </figure>
      <figure>
        {copy.now === null ? (
          <p>No longer in the folder.</p>
        ) : copy.kind === "image" ? (
          <img src={source(copy.now)} alt="Copy now" />
        ) : (
          <PdfFirstPage data={copy.now} label="Copy now" />
        )}
        <figcaption>Now</figcaption>
      </figure>
    </div>
  );
}

/** The first page of a PDF given in base64, drawn with the bundled pdf.js. */
function PdfFirstPage({ data, label }: { data: string; label: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let live = true;
    let loading: { destroy: () => Promise<void> } | null = null;
    void (async () => {
      try {
        const [pdfjs, worker, assets] = await Promise.all([
          import("pdfjs-dist/legacy/build/pdf.mjs"),
          import("pdfjs-dist/legacy/build/pdf.worker.min.mjs?url"),
          import("../../../lib/pdfAssets"),
        ]);
        if (!pdfjs.GlobalWorkerOptions.workerSrc)
          pdfjs.GlobalWorkerOptions.workerSrc = worker.default;
        const bytes = Uint8Array.from(atob(data), (char) => char.charCodeAt(0));
        const task = pdfjs.getDocument({
          ...assets.pdfAssetOptions,
          data: bytes,
          isOffscreenCanvasSupported: false,
        });
        loading = task;
        const pdf = await task.promise;
        const page = await pdf.getPage(1);
        const size = page.getViewport({ scale: 1 });
        const viewport = page.getViewport({ scale: 320 / size.width });
        const target = canvas.current;
        if (!live || !target) return;
        target.width = Math.ceil(viewport.width);
        target.height = Math.ceil(viewport.height);
        await page.render({ canvas: target, viewport }).promise;
      } catch {
        if (live) setFailed(true);
      }
    })();
    return () => {
      live = false;
      void loading?.destroy().catch(() => undefined);
    };
  }, [data]);
  return failed ? (
    <p>Couldn't draw this PDF.</p>
  ) : (
    <canvas ref={canvas} role="img" aria-label={label} />
  );
}
