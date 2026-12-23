import { useEffect, useId, useState } from "react";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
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
import Checkbox from "../../ui/Checkbox";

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
  const phaseLabel = useId();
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
      <div>
        <label className="block text-ui-label font-medium text-ink-muted mb-1">
          Step name
        </label>
        <input
          type="text"
          aria-label="Step label"
          maxLength={MAX_STEP_LABEL_CHARS}
          value={step.label}
          onChange={(event) => onUpdate(step.id, { label: event.target.value })}
          className="w-full py-1.5 px-3 border border-line-control rounded-lg text-sm font-medium text-ink bg-raised"
        />
      </div>
      <section className="rounded-lg border border-line p-3">
        <h3 className="text-xs font-semibold text-ink">
          Pipeline check
          {spec ? ` · ${spec.id} v${spec.version}` : ""}
        </h3>
        {info === undefined ? (
          <Spinner inline label="Loading the check…" />
        ) : info === null ? (
          <p role="alert" className="mt-1 text-xs text-danger">
            This version of Pipeline does not provide this check. The review
            cannot run until the step is removed.
          </p>
        ) : (
          <>
            <p className="mt-1 text-xs leading-5 text-ink-muted">
              {info.description}
            </p>
            <p className="mt-1 text-ui-meta text-ink-muted">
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
        <div className="flex flex-col gap-1 text-ui-label text-ink-muted">
          <span id={phaseLabel}>When it runs</span>
          <Select<Phase>
            labelledBy={phaseLabel}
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
        </div>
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
      <p className="text-ui-meta leading-5 text-ink-muted">
        Later model steps can read this check&apos;s results by selecting this
        step&apos;s output under Inputs.
      </p>
    </div>
  );
}
