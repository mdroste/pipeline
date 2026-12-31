import { useEffect, useState } from "react";
import { harnessClient } from "../../lib/workbench/harnessClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { NativePromptCatalog } from "../../lib/workbench/harnessTypes";
import { dateTimeLabel } from "../../lib/time";
import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import Field from "../../ui/Field";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";

/** The base prompts Codex saved on this computer, to read or to start a
 * replacement from. */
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
    <div className="space-y-3 text-ui-label">
      <p className="text-ink-muted">
        Prompts Codex saved on this computer. The assistant also receives
        Pipeline’s instructions, tools and permissions, and the project’s own
        instructions.
      </p>
      {error && (
        <Notice
          tone="error"
          role="alert"
          title="Couldn’t read the saved prompt templates."
          action={
            <Button size="sm" onClick={() => setAttempt((value) => value + 1)}>
              Retry
            </Button>
          }
        >
          {error}
        </Notice>
      )}
      {!catalog && !error && (
        <Spinner inline label="Reading saved prompt templates…" />
      )}
      {catalog?.diagnostics.map((note) => (
        <Notice key={note} tone="warning">
          {note}
        </Notice>
      ))}
      {catalog && source && model && (
        <>
          <Field label="Prompt source">
            {(field) => (
              <Select
                id={field.id}
                labelledBy={field.labelId}
                className="w-full"
                value={String(catalog.sources.indexOf(source))}
                options={catalog.sources.map((item, index) => ({
                  value: String(index),
                  label:
                    item.origin === "pipeline"
                      ? "Pipeline’s copy"
                      : "Your Codex installation",
                }))}
                onChange={(value) => {
                  setSourceIndex(Number(value));
                  setModelId("");
                }}
              />
            )}
          </Field>
          {source.origin === "codex" && (
            <Notice tone="warning">
              Templates from your Codex installation may differ from the prompts
              Pipeline uses.
            </Notice>
          )}
          {catalog.installedVersion &&
            source.clientVersion &&
            catalog.installedVersion !== source.clientVersion && (
              <Notice tone="warning">
                These templates were saved by a different version of Codex than
                the one installed.
              </Notice>
            )}
          <Field label="Model template">
            {(field) => (
              <Select
                id={field.id}
                labelledBy={field.labelId}
                className="w-full"
                value={model.model}
                options={source.models.map((item) => ({
                  value: item.model,
                  label: item.model,
                }))}
                onChange={setModelId}
              />
            )}
          </Field>
          <Facts className="text-ui-meta">
            <Fact label="Installed Codex">
              {catalog.installedVersion ?? "Unknown"}
            </Fact>
            <Fact label="Saved by Codex">
              {source.clientVersion ?? "Unknown version"}
              {" · "}
              {dateTimeLabel(source.fetchedAt) ||
                source.fetchedAt ||
                "Unknown date"}
            </Fact>
            <Fact label="File">
              <span className="break-all">{source.path}</span>
            </Fact>
            <Fact label="Field in the file">
              <span className="break-all">{model.templateField}</span>
            </Fact>
          </Facts>
          <pre
            aria-label="Codex native base prompt"
            className="max-h-80 overflow-auto whitespace-pre-wrap rounded-ui-xs border border-line bg-sunken p-3 text-ui-meta leading-relaxed"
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
            <Fold
              title="Other instruction sections"
              detail={model.sections.length}
            >
              <p className="text-ink-muted">
                Codex chooses which of these to send. Replacing the base prompt
                does not replace all of them.
              </p>
              {model.sections.map((section) => (
                <section key={section.id}>
                  <SectionHeading level={4} look="label" className="break-all">
                    {section.label}
                  </SectionHeading>
                  <pre className="mt-1 max-h-60 overflow-auto whitespace-pre-wrap text-ui-meta leading-relaxed">
                    {section.text}
                  </pre>
                </section>
              ))}
            </Fold>
          )}
        </>
      )}
      {catalog && !(source && model) && (
        <p>
          No saved prompt templates are available. Connect ChatGPT in Settings,
          load the model list, then refresh. You can also enter your own base
          prompt.
        </p>
      )}
      <Button size="sm" onClick={() => setAttempt((value) => value + 1)}>
        Refresh
      </Button>
    </div>
  );
}
