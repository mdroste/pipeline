import { useEffect, useState } from "react";
import {
  Button,
  Checkbox,
  EmptyState,
  Fact,
  Facts,
  Field,
  Notice,
  Select,
  Sheet,
  Spinner,
  TextField,
} from "../../ui";
import { executionClient } from "../../lib/workbench/executionClient";
import type { ResearchResultV1 } from "../../lib/workbench/executionTypes";
import { stageOutputEdits } from "../../lib/stageOutputEdits";
import { placeEstimate, sameEstimate } from "../../lib/estimatePlacement";
import { studioClient } from "../../lib/studioClient";
import { couldnt, workbenchErrorMessage } from "../../lib/workbenchError";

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
  const changed = () => {
    setPreview([]);
    setError("");
  };
  useEffect(() => {
    let live = true;
    void executionClient
      .listStructuredResults(ws)
      .then((rows) => {
        if (live) setResults(rows);
      })
      .catch((e) => {
        if (live) setError(couldnt("load recorded estimates", e));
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
            throw new Error(`${source}: ${workbenchErrorMessage(e)}`);
          }
        }
        setPreview(rows);
      }
    } catch (e) {
      setError(
        couldnt(
          `${preview.length ? "stage the edits" : "preview the placements"}`,
          e,
        ),
      );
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
            <fieldset disabled={busy} className="space-y-3" onChange={changed}>
              <Field label="Result">
                {(field) => (
                  <Select
                    id={field.id}
                    labelledBy={field.labelId}
                    className="w-full"
                    disabled={busy}
                    value={String(next)}
                    onChange={(value) => {
                      setNext(Number(value));
                      setPrevious(-1);
                      changed();
                    }}
                    options={results.map((r, i) => ({
                      value: String(i),
                      label: `${r.estimand} · ${r.estimate} ${r.units} · ${r.resultId}`,
                    }))}
                  />
                )}
              </Field>
              <Facts layout="inline">
                <Fact label="Sample">{result.sampleId}</Fact>
                <Fact label="Specification">{result.specificationId}</Fact>
              </Facts>
              <Field label="Placement">
                {(field) => (
                  <Select
                    id={field.id}
                    labelledBy={field.labelId}
                    className="w-full"
                    disabled={busy}
                    value={String(previous)}
                    onChange={(value) => {
                      setPrevious(Number(value));
                      changed();
                    }}
                    options={[
                      {
                        value: "-1",
                        label: "Replace a {{estimate}} placeholder",
                      },
                      ...results.flatMap((r, i) =>
                        sameEstimate(r, result)
                          ? [
                              {
                                value: String(i),
                                label: `Update ${r.estimate} ${r.units} from ${r.resultId}`,
                              },
                            ]
                          : [],
                      ),
                    ]}
                  />
                )}
              </Field>
              <TextField
                label="Decimal places"
                type="number"
                min={0}
                max={12}
                value={digits}
                inputClassName="w-24"
                onChange={(e) => setDigits(e.target.valueAsNumber)}
              />
              <fieldset>
                <legend>Output sources</legend>
                {options.map((p) => (
                  <Checkbox
                    key={p}
                    label={p}
                    className="py-1"
                    checked={sources.includes(p)}
                    onChange={(checked) =>
                      setSources(
                        checked
                          ? [...sources, p]
                          : sources.filter((s) => s !== p),
                      )
                    }
                  />
                ))}
              </fieldset>
            </fieldset>
            {preview.map((p) => (
              <div key={p.source.path}>
                <strong>
                  {p.source.path} · line {p.line}
                </strong>
                <pre className="whitespace-pre-wrap bg-diff-del">
                  − {p.before}
                </pre>
                <pre className="whitespace-pre-wrap bg-diff-add">
                  + {p.after}
                </pre>
              </div>
            ))}
            <Button
              variant="primary"
              disabled={busy || !sources.length}
              onClick={() => void submit()}
            >
              {busy
                ? preview.length
                  ? "Staging edits…"
                  : "Previewing…"
                : preview.length
                  ? "Stage and review edits"
                  : "Preview placements"}
            </Button>
          </>
        ) : (
          !error &&
          (results ? (
            <EmptyState
              title="No recorded estimates yet."
              description="Run a script that records structured results, then place its estimates here."
            />
          ) : (
            <Spinner label="Loading recorded estimates…" />
          ))
        )}
        {error && (
          <Notice tone="error" role="alert">
            {error}
          </Notice>
        )}
      </div>
    </Sheet>
  );
}
