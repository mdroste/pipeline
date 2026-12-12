import { useEffect, useState } from "react";
import { Sheet } from "../../ui";
import { executionClient } from "../../lib/workbench/executionClient";
import type { ResearchResultV1 } from "../../lib/workbench/executionTypes";
import { stageOutputEdits } from "../../lib/stageOutputEdits";
import { placeEstimate, sameEstimate } from "../../lib/estimatePlacement";
import { studioClient } from "../../lib/studioClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export default function EstimatePlacement({
  ws,
  path,
  paths,
  onClose,
  onReview,
}: {
  ws: string;
  path: string;
  paths: string[];
  onClose: () => void;
  onReview: (id: string) => void;
}) {
  const [results, setResults] = useState<ResearchResultV1[]>();
  const [next, setNext] = useState(0),
    [previous, setPrevious] = useState(-1),
    [digits, setDigits] = useState(2);
  const [sources, setSources] = useState([path]);
  const [preview, setPreview] = useState<
    Awaited<ReturnType<typeof placeEstimate>>[]
  >([]);
  const [error, setError] = useState(""),
    [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    void executionClient
      .listStructuredResults(ws)
      .then((rows) => {
        if (live) setResults(rows);
      })
      .catch((e) => {
        if (live) setError(workbenchErrorMessage(e));
      });
    return () => {
      live = false;
    };
  }, [ws]);
  const result = results?.[next];
  const options = [...new Set([path, ...paths])].filter((p) =>
    /\.(tex|md|qmd|rmd)$/i.test(p),
  );
  async function submit() {
    if (!result) return;
    setBusy(true);
    setError("");
    try {
      if (preview.length)
        onReview(
          await stageOutputEdits(
            ws,
            "Place estimate " + result.resultId,
            preview,
          ),
        );
      else {
        const rows = [];
        for (const source of sources) {
          try {
            rows.push(
              await placeEstimate(
                await studioClient.editor(ws, source, null),
                result,
                digits,
                results?.[previous],
              ),
            );
          } catch (e) {
            throw new Error(source + " — " + workbenchErrorMessage(e));
          }
        }
        setPreview(rows);
      }
    } catch (e) {
      setError(workbenchErrorMessage(e));
      setPreview([]);
    } finally {
      setBusy(false);
    }
  }
  return (
    <Sheet
      open
      title="Use recorded estimate"
      width={500}
      onClose={() => {
        if (!busy) onClose();
      }}
    >
      <div className="space-y-4 p-4 text-ui-label">
        {result && results ? (
          <>
            <fieldset
              disabled={busy}
              className="space-y-3"
              onChange={() => {
                setPreview([]);
                setError("");
              }}
            >
              <label className="block">
                Result
                <select
                  className="ui-input w-full"
                  value={next}
                  onChange={(e) => {
                    setNext(Number(e.target.value));
                    setPrevious(-1);
                  }}
                >
                  {results.map((r, i) => (
                    <option key={i} value={i}>
                      {r.estimand} · {r.estimate} {r.units} ·{" "}
                      {r.sourceExecutionId} / {r.resultId}
                    </option>
                  ))}
                </select>
              </label>
              <p>
                Sample {result.sampleId} · Specification{" "}
                {result.specificationId}
              </p>
              <label className="block">
                Placement
                <select
                  className="ui-input w-full"
                  value={previous}
                  onChange={(e) => setPrevious(Number(e.target.value))}
                >
                  <option value={-1}>
                    Replace a {"{{estimate}}"} placeholder
                  </option>
                  {results.map(
                    (r, i) =>
                      sameEstimate(r, result) && (
                        <option key={i} value={i}>
                          Update {r.estimate} {r.units} from{" "}
                          {r.sourceExecutionId} / {r.resultId}
                        </option>
                      ),
                  )}
                </select>
              </label>
              <label className="block">
                Decimal places
                <input
                  type="number"
                  min={0}
                  max={12}
                  value={digits}
                  className="ui-input ml-2 w-16"
                  onChange={(e) => setDigits(e.target.valueAsNumber)}
                />
              </label>
              <fieldset>
                <legend>Output sources</legend>
                {options.map((p) => (
                  <label className="flex items-center gap-2 py-1" key={p}>
                    <input
                      type="checkbox"
                      checked={sources.includes(p)}
                      onChange={(e) =>
                        setSources(
                          e.target.checked
                            ? [...sources, p]
                            : sources.filter((s) => s !== p),
                        )
                      }
                    />
                    {p}
                  </label>
                ))}
              </fieldset>
            </fieldset>
            {preview.map((p) => (
              <div key={p.source.path}>
                <strong>
                  {p.source.path} · line {p.line}
                </strong>
                <pre className="whitespace-pre-wrap text-ink-muted">
                  {p.before}
                </pre>
                <pre className="whitespace-pre-wrap">{p.after}</pre>
              </div>
            ))}
            <button
              className="ui-button"
              disabled={busy || !sources.length}
              onClick={() => void submit()}
            >
              {busy
                ? "Working…"
                : preview.length
                  ? "Stage and review edits"
                  : "Preview placements"}
            </button>
          </>
        ) : (
          !error && (
            <p>
              {results
                ? "This project has no recorded estimates."
                : "Loading recorded estimates…"}
            </p>
          )
        )}
        {error && <p role="alert">{error}</p>}
      </div>
    </Sheet>
  );
}
