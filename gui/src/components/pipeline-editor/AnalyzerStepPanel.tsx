import { useEffect, useState } from "react";
import Checkbox from "../../ui/Checkbox";
import Field from "../../ui/Field";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import TextField from "../../ui/TextField";
import type {
  Phase,
  PipelineConfig,
  StepConfig,
} from "../../lib/workflowTypes";
import {
  analyzerNetworkEnabled,
  listAnalyzers,
  standsAlone,
  type AnalyzerInfo,
} from "../../lib/analyzers";
import { NetworkDisclosure } from "./AnalyzerChoice";
import { MAX_STEP_LABEL_CHARS } from "./editorState";

/** Editor for a Pipeline check step: no prompt, providers, or model. */
export default function AnalyzerStepPanel({
  step,
  config,
  onUpdate,
  onPhaseChange,
  onOutputRoleChange,
}: {
  step: StepConfig;
  config: PipelineConfig;
  onUpdate: (id: string, patch: Partial<StepConfig>) => void;
  onPhaseChange: (id: string, phase: Phase) => void;
  onOutputRoleChange: (
    id: string,
    role: "primary_step" | "findings_step",
    enabled: boolean,
  ) => void;
}) {
  const [info, setInfo] = useState<AnalyzerInfo | null | undefined>(undefined);
  const spec = step.analyzer;
  useEffect(() => {
    let stale = false;
    listAnalyzers()
      .then((items) => {
        if (stale) return;
        setInfo(
          items.find(
            (item) => item.id === spec?.id && item.version === spec?.version,
          ) ?? null,
        );
      })
      .catch(() => {
        if (!stale) setInfo(null);
      });
    return () => {
      stale = true;
    };
  }, [spec?.id, spec?.version]);

  const publishesFindings = config.outputs?.findings_step === step.id;
  return (
    <div className="flex-1 overflow-y-auto px-5 py-4 space-y-4">
      <TextField
        label="Step name"
        maxLength={MAX_STEP_LABEL_CHARS}
        value={step.label}
        onChange={(event) => onUpdate(step.id, { label: event.target.value })}
      />
      <section className="space-y-1">
        <SectionHeading level={3} look="label">
          Pipeline check
        </SectionHeading>
        {info === undefined ? (
          <Spinner inline label="Loading the check…" />
        ) : info === null ? (
          <Notice variant="inline" tone="error" role="alert">
            This version of Pipeline does not provide this check. The review
            cannot run until the step is removed.
          </Notice>
        ) : (
          <>
            <p className="text-ui-label">{info.description}</p>
            <p className="text-ui-meta text-ink-muted">
              Reads: {info.reads.join("; ")}.{" "}
              {standsAlone(info.id)
                ? "Makes no model call."
                : "Runs on this computer and makes no model call."}
            </p>
          </>
        )}
      </section>
      {info && spec && !standsAlone(info.id) && (
        <NetworkDisclosure
          info={info}
          enabled={analyzerNetworkEnabled(step)}
          onChange={(network) =>
            onUpdate(step.id, {
              analyzer: {
                ...spec,
                options: { ...(spec.options ?? {}), network },
              },
            })
          }
        />
      )}
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label="Runs">
          {(field) => (
            <Select<Phase>
              id={field.id}
              labelledBy={field.labelId}
              className="w-full"
              value={step.phase}
              onChange={(phase) => onPhaseChange(step.id, phase)}
              options={[
                { value: "parallel", label: "With the parallel reviewers" },
                {
                  value: "sequential",
                  label: "After earlier steps, on its own",
                },
              ]}
            />
          )}
        </Field>
        <Checkbox
          className="self-end"
          label="Use this check’s results as the Review’s findings"
          description={
            step.phase !== "sequential"
              ? "Available when it runs after earlier steps."
              : undefined
          }
          checked={publishesFindings}
          disabled={step.phase !== "sequential" && !publishesFindings}
          onChange={(checked) =>
            onOutputRoleChange(step.id, "findings_step", checked)
          }
        />
      </div>
    </div>
  );
}
