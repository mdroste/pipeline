import { useEffect, useId, useState } from "react";
import { harnessClient } from "../../lib/workbench/harnessClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { NativePromptCatalog } from "../../lib/workbench/harnessTypes";
import { dateTimeLabel } from "../../lib/time";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import ReportIssueLink from "../ReportIssueLink";

export default function NativePromptViewer({
  onUseTemplate,
  busy,
}: {
  onUseTemplate?: (text: string) => void;
  busy: boolean;
}) {
  const [catalog, setCatalog] = useState<NativePromptCatalog | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [sourceIndex, setSourceIndex] = useState(0);
  const [modelId, setModelId] = useState("");
  const sourceLabelId = useId();
  const modelLabelId = useId();
  useEffect(() => {
    let live = true;
    harnessClient
      .nativePromptCatalog()
      .then((result) => {
        if (live) {
          setCatalog(result);
          setError(null);
        }
      })
      .catch((cause) => {
        if (live) setError(workbenchErrorMessage(cause));
      });
    return () => {
      live = false;
    };
  }, [attempt]);
  const source = catalog?.sources[sourceIndex] ?? catalog?.sources[0];
  const model =
    source?.models.find((item) => item.model === modelId) ?? source?.models[0];
  return (
    <div className="space-y-3 text-xs">
      <details className="text-ink-muted">
        <summary>About these templates</summary>
        <p className="mt-1">
          Saved Codex prompt templates. Placeholders appear as saved. The
          assistant also receives Pipeline’s instructions, tools, permissions,
          and project instructions.
        </p>
      </details>
      {error && (
        <Notice
          tone="error"
          role="alert"
          title="Couldn't read the saved prompt templates."
          action={
            <Button size="sm" onClick={() => setAttempt((value) => value + 1)}>
              Retry
            </Button>
          }
        >
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      {!catalog && !error && (
        <Spinner inline label="Reading saved prompt templates…" />
      )}
      {catalog && (
        <>
          <p className="text-ink-muted">
            Installed Codex: {catalog.installedVersion ?? "unknown"}
          </p>
          {catalog.diagnostics.map((note) => (
            <p key={note} className="break-words text-warning">
              {note}
            </p>
          ))}
          {source && model ? (
            <>
              <div>
                <p id={sourceLabelId} className="ui-field-label">
                  Prompt source
                </p>
                <Select
                  labelledBy={sourceLabelId}
                  className="mt-1 w-full"
                  value={String(catalog.sources.indexOf(source))}
                  options={catalog.sources.map((item, index) => ({
                    value: String(index),
                    label:
                      item.origin === "pipeline"
                        ? "Pipeline runtime cache"
                        : "Codex installation cache · reference only",
                  }))}
                  onChange={(value) => {
                    setSourceIndex(Number(value));
                    setModelId("");
                  }}
                />
              </div>
              {source.origin === "codex" && (
                <p className="text-warning">
                  Templates from your Codex installation may differ from the
                  prompts Pipeline uses.
                </p>
              )}
              <p className="break-all text-ink-muted">
                {source.path}
                <br />
                Cache client: {source.clientVersion ?? "unknown"} · Fetched:{" "}
                {dateTimeLabel(source.fetchedAt) ||
                  source.fetchedAt ||
                  "unknown"}
              </p>
              {catalog.installedVersion &&
                source.clientVersion &&
                catalog.installedVersion !== source.clientVersion && (
                  <p className="text-warning">
                    The cache version differs from the installed CLI version.
                  </p>
                )}
              <div>
                <p id={modelLabelId} className="ui-field-label">
                  Model template
                </p>
                <Select
                  labelledBy={modelLabelId}
                  className="mt-1 w-full"
                  value={model.model}
                  options={source.models.map((item) => ({
                    value: item.model,
                    label: item.model,
                  }))}
                  onChange={setModelId}
                />
              </div>
              <p className="break-all text-ui-meta text-ink-muted">
                Source field: {model.templateField}
              </p>
              <pre
                aria-label="Codex native base prompt"
                className="max-h-80 overflow-auto whitespace-pre-wrap rounded border border-line bg-sunken p-3 leading-relaxed"
              >
                {model.template}
              </pre>
              {onUseTemplate && (
                <Button
                  size="sm"
                  disabled={busy}
                  onClick={() => onUseTemplate(model.template)}
                >
                  Use this template as replacement
                </Button>
              )}
              {model.sections.length > 0 && (
                <details>
                  <summary className="cursor-pointer font-medium">
                    Other cached instruction sections ({model.sections.length})
                  </summary>
                  <p className="my-2 text-ink-muted">
                    The runtime selects these according to its configuration.
                    Replacing the base prompt does not replace every section
                    listed here.
                  </p>
                  {model.sections.map((section) => (
                    <details
                      key={section.id}
                      className="my-2 rounded border border-line"
                    >
                      <summary className="cursor-pointer break-all p-2">
                        {section.label}
                      </summary>
                      <pre className="max-h-60 overflow-auto whitespace-pre-wrap p-3 leading-relaxed">
                        {section.text}
                      </pre>
                    </details>
                  ))}
                </details>
              )}
            </>
          ) : (
            <p>
              No saved prompt templates are available. Connect ChatGPT in
              Settings, load the model list, then refresh. You can also enter
              your own base prompt.
            </p>
          )}
        </>
      )}
      <Button size="sm" onClick={() => setAttempt((value) => value + 1)}>
        Refresh prompt cache
      </Button>
    </div>
  );
}
