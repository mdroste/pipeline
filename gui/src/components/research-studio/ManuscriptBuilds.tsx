// The Builds side panel: past builds, the chosen build's errors, and the tools
// that connect a build's PDF to its source. A chosen build is read-only history.
import { lazy, Suspense, useState } from "react";
import {
  Button,
  EmptyState,
  Fact,
  Facts,
  Fold,
  Spinner,
  TextField,
} from "../../ui";
import { plainLabel } from "../research-panel/format";
import { plural } from "../../lib/format";
import { dateTimeLabel, relativeTime } from "../../lib/time";
import { runOutcomeLabel } from "../../lib/workStatus";
import { studioClient, type BuildReceipt } from "../../lib/studioClient";
import { CopyDetails, manifestPaths, Select } from "./shared";
import type { ManuscriptBuildsState } from "./useManuscriptBuilds";
import type { ManuscriptNavigationState } from "./useManuscriptNavigation";

/** When a build ended, short enough for a row, with the date in full on hover. */
const When = ({ at }: { at: string }) => (
  <span title={dateTimeLabel(at)}>{relativeTime(at)}</span>
);

const PdfComparison = lazy(() => import("../file-workspace/PdfComparison"));

export default function ManuscriptBuilds({
  workspaceId,
  buildState,
  navigation,
  busy,
  run,
  fileOpen,
  sourcePath,
  onInspected,
  onDocument,
  onJumpLine,
  prefix,
  onNavigate,
  onCandidate,
}: {
  workspaceId: string;
  buildState: ManuscriptBuildsState;
  navigation: ManuscriptNavigationState;
  busy: boolean;
  run: (work: () => Promise<unknown>) => Promise<void>;
  fileOpen: boolean;
  sourcePath: string;
  onInspected: (executionId: string) => Promise<void>;
  onDocument: (revision: string) => void;
  onJumpLine: (line: number) => void;
  /** The build's folder, which turns its file names into project paths. */
  prefix: string;
  onNavigate: (path: string, line: number) => void;
  onCandidate: (path: string, line: number) => void;
}) {
  const {
    finished: builds,
    receipts,
    shownBuild,
    receipt,
    compareBuild,
    comparison,
    setSelectedBuild: onSelect,
    setCompareBuild: onCompare,
    refresh: onRefreshBuilds,
  } = buildState;
  const {
    sourceLine,
    setSourceLine,
    pdfPage,
    setPdfPage,
    sync,
    syncCandidates,
    showSync: onSync,
    fromPdf: onPdfPoint,
  } = navigation;
  const [pdfX, setPdfX] = useState(0);
  const [pdfY, setPdfY] = useState(0);
  const lineNumber = Number(sourceLine);
  const validLine = Number.isInteger(lineNumber) && lineNumber > 0;
  const finished = receipts.map((r) => r.id);
  const known = new Set(builds.map((e) => `build_${e.id}`));
  const built =
    builds.find((e) => `build_${e.id}` === shownBuild)?.endedAt ??
    receipts.find((r) => r.id === shownBuild)?.updatedAt;
  const sources = manifestPaths(receipt?.sourceManifest);
  return (
    <div className="manuscript-side-content">
      {!builds.length && !receipts.length && (
        <EmptyState compact title="No builds yet." />
      )}
      {receipt && receipt.diagnostics.length > 0 && (
        <ul aria-label="Build messages" className="manuscript-messages">
          {[...receipt.diagnostics]
            .sort((a, b) => {
              const rank = (d: typeof a) =>
                d.severity === "error" ? (d.path && d.line ? 0 : 1) : 2;
              return rank(a) - rank(b);
            })
            .map((d, i) => (
              <li key={i} data-severity={d.severity}>
                <strong>{plainLabel(d.severity)}</strong>
                {d.path && d.line ? (
                  <button onClick={() => onNavigate(d.path!, d.line!)}>
                    {prefix}
                    {d.path}:{d.line}
                  </button>
                ) : null}{" "}
                {d.message}
              </li>
            ))}
        </ul>
      )}
      <ul aria-label="Builds" className="manuscript-build-list">
        {builds.slice(0, 12).map((e) => {
          const id = `build_${e.id}`;
          return (
            <li key={e.id}>
              <button
                type="button"
                className="ui-row"
                aria-current={id === shownBuild ? "true" : undefined}
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    if (finished.includes(id)) {
                      onSelect(id);
                      return;
                    }
                    await studioClient.mutate(workspaceId, {
                      action: "inspectBuild",
                      executionId: e.id,
                    });
                    await onInspected(e.id);
                  })
                }
              >
                <span>{runOutcomeLabel(e.outcome)}</span>
                <When at={e.endedAt ?? e.startedAt ?? e.createdAt} />
              </button>
            </li>
          );
        })}
        {receipts
          .filter((r) => !known.has(r.id) && r.body.recordType === "receipt")
          .map((r) => {
            const body = r.body as BuildReceipt;
            return (
              <li key={r.id}>
                <button
                  type="button"
                  className="ui-row"
                  aria-current={r.id === shownBuild ? "true" : undefined}
                  onClick={() => onSelect(r.id)}
                >
                  <span>{runOutcomeLabel(body.outcome)}</span>
                  <When at={r.updatedAt} />
                </button>
              </li>
            );
          })}
      </ul>
      {receipt && (
        <>
          {receipt.pdf?.revision ? (
            <>
              <Button onClick={() => onDocument(receipt.pdf!.revision!.id)}>
                Open this build’s PDF in Documents
              </Button>
              <Fold title="Find between source and PDF">
                <div className="flex flex-wrap items-end gap-2">
                  <TextField
                    label="Source line"
                    type="number"
                    min={1}
                    value={sourceLine}
                    onChange={(e) => setSourceLine(e.target.value)}
                  />
                  <Button
                    size="sm"
                    disabled={!fileOpen || !validLine}
                    onClick={() => onJumpLine(lineNumber)}
                  >
                    Go to line
                  </Button>
                  <Button
                    size="sm"
                    disabled={busy || !receipt.mappingArtifactId || !validLine}
                    onClick={() =>
                      void run(() => onSync({ sourcePath, line: lineNumber }))
                    }
                  >
                    Find line in PDF
                  </Button>
                </div>
                <div className="flex flex-wrap items-end gap-2">
                  {(
                    [
                      ["Page", pdfPage, setPdfPage],
                      ["X (PDF points)", pdfX, setPdfX],
                      ["Y (PDF points)", pdfY, setPdfY],
                    ] as const
                  ).map(([label, value, set]) => (
                    <TextField
                      key={label}
                      label={label}
                      type="number"
                      value={value}
                      onChange={(e) => set(Number(e.target.value))}
                    />
                  ))}
                  <Button
                    size="sm"
                    disabled={busy || !receipt.mappingArtifactId}
                    onClick={() =>
                      void run(() =>
                        onSync({ page: pdfPage, x: pdfX, y: pdfY }),
                      )
                    }
                  >
                    Find source
                  </Button>
                </div>
                {syncCandidates.map((c, i) => (
                  <div className="flex gap-2 text-ui-meta" key={i}>
                    {c.page && (
                      <Button size="sm" onClick={() => setPdfPage(c.page!)}>
                        Open build page {c.page}
                      </Button>
                    )}
                    {c.sourcePath && c.line && (
                      <Button
                        size="sm"
                        onClick={() => onCandidate(c.sourcePath!, c.line!)}
                      >
                        Source {prefix}
                        {c.sourcePath}:{c.line}
                      </Button>
                    )}
                  </div>
                ))}
                {sync && (
                  <pre className="max-h-40 overflow-auto whitespace-pre-wrap text-ui-meta">
                    {sync}
                  </pre>
                )}
              </Fold>
              <Fold title="Compare with another build">
                <Select
                  label="Compare PDF with"
                  value={compareBuild}
                  onChange={onCompare}
                  options={receipts
                    .filter(
                      (r) =>
                        r.id !== shownBuild &&
                        (r.body as BuildReceipt).pdf?.revision,
                    )
                    .map((r) => ({
                      value: r.id,
                      label: `${runOutcomeLabel((r.body as BuildReceipt).outcome)} · ${relativeTime(r.updatedAt)}`,
                    }))}
                />
                {comparison?.pdf?.revision && (
                  <div className="h-[36rem]">
                    <Suspense
                      fallback={<Spinner label="Loading PDF comparison…" />}
                    >
                      <PdfComparison
                        workspaceId={workspaceId}
                        primary={{
                          id: receipt.pdf.revision.id,
                          title: "Selected build",
                        }}
                        secondary={{
                          id: comparison.pdf.revision.id,
                          title: "Comparison build",
                        }}
                        page={pdfPage}
                        onSource={(point) => void onPdfPoint(point)}
                      />
                    </Suspense>
                  </div>
                )}
              </Fold>
              <Fold title="Record a page check">
                <Button
                  size="sm"
                  disabled={busy}
                  onClick={() =>
                    void run(async () => {
                      await studioClient.mutate(workspaceId, {
                        action: "inspectPages",
                        executionId: receipt.executionId,
                        pages: [pdfPage],
                        note: "I checked this page in the compiled PDF.",
                      });
                      await onRefreshBuilds();
                    })
                  }
                >
                  Record inspection of build page {pdfPage}
                </Button>
                {receipt.inspectedPages?.length ? (
                  <p className="text-ui-meta">
                    Pages marked as inspected:{" "}
                    {receipt.inspectedPages.join(", ")}
                  </p>
                ) : null}
              </Fold>
            </>
          ) : (
            <p className="text-ui-body">
              This build did not produce a PDF. Select an earlier successful
              build to view its PDF.
            </p>
          )}
          <Fold title="Build details">
            <Facts>
              <Fact label="Result">{runOutcomeLabel(receipt.outcome)}</Fact>
              {built && <Fact label="Built">{dateTimeLabel(built)}</Fact>}
              {sources.length > 0 && (
                <Fact label="Files used">
                  {plural(sources.length, "file")}
                  <ul className="manuscript-inputs">
                    {sources.map((path) => (
                      <li key={path}>
                        {prefix}
                        {path}
                      </li>
                    ))}
                  </ul>
                </Fact>
              )}
            </Facts>
            <CopyDetails value={receipt.sourceManifest} />
          </Fold>
        </>
      )}
    </div>
  );
}
