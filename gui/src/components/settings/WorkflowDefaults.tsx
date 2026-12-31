import { useId } from "react";
import {
  permitsUsageFallback,
  providerAvailability,
  reviewConnectionId,
} from "../../lib/connections";
import type { DepsReport, Settings } from "../../lib/settingsTypes";
import type { ModelCatalog } from "../../lib/reviewModelTypes";
import {
  defaultMergeAgent,
  defaultMergeEffortOverrides,
  defaultMergeModelOverrides,
  defaultModelSummary,
  defaultOrientationAgent,
  defaultParallelAgents,
  defaultSequentialAgent,
  PROVIDERS,
} from "../../lib/providers";
import { stageModelSummary } from "../../lib/modelChoice";

import ModelStage from "./ModelStage";
import AgentDefaultsControl from "../AgentDefaultsControl";
import DecimalField from "../DecimalField";
import Field from "../../ui/Field";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import NumberField from "../../ui/NumberField";
import SettingRow from "../../ui/SettingRow";

import { SectionHeader, SettingSelect, Toggle } from "./controls";
import { STEP_TIME_LIMITS } from "./options";

export function ModelDefaultsSection({
  settings,
  setSettings,
  catalogs,
  dependencies,
}: {
  settings: Settings;
  setSettings: (s: Settings) => void;
  catalogs: Record<string, ModelCatalog>;
  dependencies?: DepsReport | null;
}) {
  const parallelAgents = defaultParallelAgents(settings);
  const mergeAgent = defaultMergeAgent(settings);
  const sequentialAgent = defaultSequentialAgent(settings);
  const orientationAgent = defaultOrientationAgent(settings);
  const usageLimitFallbackAgent = settings.usage_limit_fallback_agent || "";
  // A backup that isn't connected couldn't help, so offer a connected one first.
  const backupOptions = PROVIDERS.filter(
    (provider) => provider !== (settings.preferred_provider || "claude"),
  );
  // A Claude subscription default never switches to an API-billed backup, so
  // prefer one that can take over the default model's calls.
  const defaultConnection = reviewConnectionId(
    settings,
    settings.preferred_provider || "claude",
  );
  const backsUpDefault = (provider: string) =>
    permitsUsageFallback(
      defaultConnection,
      reviewConnectionId(settings, provider),
    );
  const backupStatus = (status: "ready" | "unknown", eligibleOnly: boolean) =>
    backupOptions.find(
      (provider) =>
        (!eligibleOnly || backsUpDefault(provider)) &&
        providerAvailability(provider, settings, dependencies) === status,
    );
  const backupChoice =
    backupStatus("ready", true) ??
    backupStatus("unknown", true) ??
    backupStatus("ready", false) ??
    backupStatus("unknown", false);
  const backupSkipsDefault =
    Boolean(usageLimitFallbackAgent) &&
    !backsUpDefault(usageLimitFallbackAgent);
  const defaultLabel = "Default review model";
  // Stages with their own model, which New review lists as exceptions.
  const exceptionCount = [
    settings.default_orientation_agent ||
      Object.keys(settings.default_orientation_model_overrides ?? {}).length ||
      Object.keys(settings.default_orientation_effort_overrides ?? {}).length,
    settings.default_merge_agent ||
      Object.keys(settings.default_merge_model_overrides ?? {}).length ||
      Object.keys(settings.default_merge_effort_overrides ?? {}).length,
    settings.default_sequential_agent ||
      Object.keys(settings.default_sequential_model_overrides ?? {}).length ||
      Object.keys(settings.default_sequential_effort_overrides ?? {}).length,
  ].filter(Boolean).length;
  // An inheriting stage names the model it inherits, not just where from.
  const defaultSummary = defaultModelSummary(settings, catalogs);
  const inheritsDefault = `${defaultLabel}: ${defaultSummary}`;
  const sequentialSummary = settings.default_sequential_agent
    ? stageModelSummary(
        settings,
        sequentialAgent,
        settings.default_sequential_model_overrides,
        settings.default_sequential_effort_overrides,
        catalogs,
      )
    : defaultSummary;

  return (
    <>
      <SectionHeader
        title="Review models"
        description="Reviews use the default model unless a stage or workflow step overrides it."
      />
      <ModelStage
        title="Specialist reviewers"
        inherited={
          !settings.default_parallel_agents?.length
            ? inheritsDefault
            : undefined
        }
        agents={parallelAgents}
        models={settings.default_parallel_model_overrides}
        efforts={settings.default_parallel_effort_overrides}
        settings={settings}
        catalogs={catalogs}
      >
        <AgentDefaultsControl
          agents={parallelAgents}
          modelOverrides={settings.default_parallel_model_overrides}
          effortOverrides={settings.default_parallel_effort_overrides}
          settings={settings}
          catalogs={catalogs}
          providers={PROVIDERS}
          dependencies={dependencies}
          multi
          inherit={{
            active: !settings.default_parallel_agents?.length,
            label: defaultLabel,
            onSelect: () =>
              setSettings({
                ...settings,
                default_parallel_agents: [],
                default_parallel_model_overrides: {},
                default_parallel_effort_overrides: {},
              }),
          }}
          label="Specialist reviewers"
          help="Add a model for a second opinion from each reviewer."
          onChange={(next) =>
            setSettings({
              ...settings,
              default_parallel_agents: next.agents,
              default_parallel_model_overrides: next.modelOverrides,
              default_parallel_effort_overrides: next.effortOverrides,
            })
          }
        />
      </ModelStage>
      <Fold
        variant="row"
        title="Stage exceptions"
        detail={exceptionCount === 0 ? "None" : `${exceptionCount} set`}
        open={exceptionCount > 0}
      >
        <ModelStage
          title="Reading the document"
          inherited={
            !settings.default_orientation_agent ? inheritsDefault : undefined
          }
          agents={[orientationAgent]}
          models={settings.default_orientation_model_overrides}
          efforts={settings.default_orientation_effort_overrides}
          settings={settings}
          catalogs={catalogs}
        >
          <AgentDefaultsControl
            agents={[orientationAgent]}
            modelOverrides={settings.default_orientation_model_overrides}
            effortOverrides={settings.default_orientation_effort_overrides}
            settings={settings}
            catalogs={catalogs}
            providers={PROVIDERS}
            dependencies={dependencies}
            inherit={{
              active: !settings.default_orientation_agent,
              label: defaultLabel,
              onSelect: () =>
                setSettings({
                  ...settings,
                  default_orientation_agent: "",
                  default_orientation_model_overrides: {},
                  default_orientation_effort_overrides: {},
                }),
            }}
            label="Reading the document"
            help="Reads the inputs and selects the specialist reviewers."
            onChange={(next) =>
              setSettings({
                ...settings,
                default_orientation_agent: next.agents[0],
                default_orientation_model_overrides: next.modelOverrides,
                default_orientation_effort_overrides: next.effortOverrides,
              })
            }
          />
        </ModelStage>
        <ModelStage
          title="Combining reviewer findings"
          inherited={
            !settings.default_merge_agent
              ? `Same as follow-up steps: ${sequentialSummary}`
              : undefined
          }
          agents={[mergeAgent]}
          models={defaultMergeModelOverrides(settings)}
          efforts={defaultMergeEffortOverrides(settings)}
          settings={settings}
          catalogs={catalogs}
        >
          <AgentDefaultsControl
            agents={[mergeAgent]}
            modelOverrides={defaultMergeModelOverrides(settings)}
            effortOverrides={defaultMergeEffortOverrides(settings)}
            settings={settings}
            catalogs={catalogs}
            providers={PROVIDERS}
            dependencies={dependencies}
            inherit={{
              active: !settings.default_merge_agent,
              label: "Same as follow-up steps",
              onSelect: () =>
                setSettings({
                  ...settings,
                  default_merge_agent: "",
                  default_merge_model_overrides: {},
                  default_merge_effort_overrides: {},
                }),
            }}
            label="Combining reviewer findings"
            help="Choose one model to combine findings when a specialist reviewer uses more than one provider."
            onChange={(next) =>
              setSettings({
                ...settings,
                default_merge_agent: next.agents[0],
                default_merge_model_overrides: next.modelOverrides,
                default_merge_effort_overrides: next.effortOverrides,
              })
            }
          />
        </ModelStage>
        <ModelStage
          title="Follow-up steps"
          inherited={
            !settings.default_sequential_agent ? inheritsDefault : undefined
          }
          agents={[sequentialAgent]}
          models={settings.default_sequential_model_overrides}
          efforts={settings.default_sequential_effort_overrides}
          settings={settings}
          catalogs={catalogs}
        >
          <AgentDefaultsControl
            agents={[sequentialAgent]}
            modelOverrides={settings.default_sequential_model_overrides}
            effortOverrides={settings.default_sequential_effort_overrides}
            settings={settings}
            catalogs={catalogs}
            providers={PROVIDERS}
            dependencies={dependencies}
            inherit={{
              active: !settings.default_sequential_agent,
              label: defaultLabel,
              onSelect: () =>
                setSettings({
                  ...settings,
                  default_sequential_agent: "",
                  default_sequential_model_overrides: {},
                  default_sequential_effort_overrides: {},
                }),
            }}
            label="Follow-up steps"
            help="Choose one model for steps that run one at a time, after the specialist reviewers."
            onChange={(next) =>
              setSettings({
                ...settings,
                default_sequential_agent: next.agents[0],
                default_sequential_model_overrides: next.modelOverrides,
                default_sequential_effort_overrides: next.effortOverrides,
              })
            }
          />
        </ModelStage>
      </Fold>
      <div
        id="usage-limit-fallback"
        tabIndex={-1}
        className="settings-anchor border-b border-line"
      >
        {/* In a box of its own, so its hairline comes under the backup. */}
        <div>
          <Toggle
            label="Continue after an account usage limit"
            description={`If you reach a usage or credit limit, Pipeline retries the call with your backup provider.${
              !usageLimitFallbackAgent && !backupChoice
                ? " Connect a second provider to use a backup."
                : ""
            }`}
            checked={Boolean(usageLimitFallbackAgent)}
            disabled={!usageLimitFallbackAgent && !backupChoice}
            onChange={(checked) =>
              setSettings({
                ...settings,
                usage_limit_fallback_agent: checked ? (backupChoice ?? "") : "",
              })
            }
          />
        </div>
        {usageLimitFallbackAgent && (
          <div className="pb-3">
            <AgentDefaultsControl
              agents={[usageLimitFallbackAgent]}
              modelOverrides={
                settings.usage_limit_fallback_model_overrides ?? {}
              }
              effortOverrides={
                settings.usage_limit_fallback_effort_overrides ?? {}
              }
              settings={settings}
              catalogs={catalogs}
              providers={PROVIDERS}
              dependencies={dependencies}
              label="Backup provider"
              onChange={(next) =>
                setSettings({
                  ...settings,
                  usage_limit_fallback_agent: next.agents[0],
                  usage_limit_fallback_model_overrides: next.modelOverrides,
                  usage_limit_fallback_effort_overrides: next.effortOverrides,
                })
              }
            />
            {backupSkipsDefault && (
              <Notice variant="inline" tone="warning" className="mt-2">
                Claude subscription calls use only another subscription as a
                backup, such as a ChatGPT account.
              </Notice>
            )}
          </div>
        )}
      </div>
      <Toggle
        id="review-comparison"
        label="Compare with the previous report"
        description="Lists the concerns that were addressed, remain, or are new. Uses one extra model call."
        checked={settings.auto_revision_reconciliation}
        onChange={(value) =>
          setSettings({ ...settings, auto_revision_reconciliation: value })
        }
      />
    </>
  );
}

function LimitInput({
  label,
  description,
  unlimitedId,
  value,
  onChange,
}: {
  label: string;
  description?: string;
  /** The line under the group that says 0 turns a limit off. */
  unlimitedId: string;
  value: number;
  onChange: (value: number) => void;
}) {
  return (
    <Field label={label} help={description}>
      {(field) => (
        <DecimalField
          id={field.id}
          aria-label={`Review limit: ${label}`}
          aria-describedby={[field.describedBy, unlimitedId]
            .filter(Boolean)
            .join(" ")}
          min={0}
          value={value}
          onChange={(next) => onChange(next > 0 ? next : 0)}
          className="w-full"
        />
      )}
    </Field>
  );
}

const READ_LIMITS = [
  { key: "review_max_reads", label: "Reads per call", usual: 128 },
  {
    key: "review_validation_max_reads",
    label: "Reads per validation call",
    usual: 256,
  },
] as const;

export function WorkflowSection({
  settings,
  setSettings,
}: {
  settings: Settings;
  setSettings: (s: Settings) => void;
}) {
  const limitsId = useId();
  const unlimitedId = `${limitsId}-unlimited`;
  const [reads, validationReads] = READ_LIMITS.map(
    ({ key, usual }) => settings[key] ?? usual,
  );
  // Closed, the fold still says when these are not the usual ones.
  const changedReads =
    reads !== READ_LIMITS[0].usual || validationReads !== READ_LIMITS[1].usual;
  return (
    <>
      <SectionHeader title="Limits and speed" />
      <div>
        <SettingRow
          controlId="setting-model-calls"
          label="Model calls at once"
          description="Per review. Reviews and automations share 8 in all."
        >
          <div className="flex items-center gap-3">
            <input
              id="setting-model-calls"
              aria-label="Model calls at once"
              aria-describedby="setting-model-calls-help"
              type="range"
              min={1}
              max={8}
              value={settings.max_workers}
              onChange={(e) =>
                setSettings({
                  ...settings,
                  max_workers: parseInt(e.target.value, 10),
                })
              }
              className="flex-1 accent-ink"
            />
            <span className="w-8 text-center font-mono text-ui-body text-ink">
              {settings.max_workers}
            </span>
          </div>
        </SettingRow>

        <SettingRow
          label="Step time limit"
          description="Per model call, including reading the document."
        >
          <SettingSelect
            label="Step time limit"
            value={settings.step_timeout_secs}
            onChange={(step_timeout_secs) =>
              setSettings({ ...settings, step_timeout_secs })
            }
            options={STEP_TIME_LIMITS}
          />
        </SettingRow>

        <SettingRow label="Step retries">
          <div className="flex items-center gap-3">
            <input
              aria-label="Step retries"
              type="range"
              min={0}
              max={5}
              value={settings.max_retries}
              onChange={(e) =>
                setSettings({
                  ...settings,
                  max_retries: parseInt(e.target.value, 10),
                })
              }
              className="flex-1 accent-ink"
            />
            <span className="w-8 text-center font-mono text-ui-body text-ink">
              {settings.max_retries || "Off"}
            </span>
          </div>
        </SettingRow>

        <SettingRow
          label="Reviews at once"
          description="Higher values can reach provider limits sooner."
        >
          <SettingSelect
            id="max-concurrent-reviews"
            label="Reviews at once"
            value={settings.max_concurrent_reviews ?? 2}
            onChange={(max_concurrent_reviews) =>
              setSettings({ ...settings, max_concurrent_reviews })
            }
            options={[
              { value: 1, label: "1 (one at a time)" },
              { value: 2, label: "2 · Default" },
              { value: 3, label: "3" },
              { value: 4, label: "4" },
            ]}
          />
        </SettingRow>

        <div
          role="group"
          aria-labelledby={`${limitsId}-label`}
          aria-describedby={`${limitsId}-help`}
          className="border-b border-line py-3"
        >
          <p id={`${limitsId}-label`} className="ui-field-label">
            Review limits
          </p>
          <p id={`${limitsId}-help`} className="ui-muted">
            At a limit, running steps finish and Pipeline saves a partial
            report. No new steps start.
          </p>
          <div id="review-limits" className="mt-2 grid gap-2 sm:grid-cols-3">
            <LimitInput
              label="Cost (USD)"
              description="API use at list prices."
              unlimitedId={unlimitedId}
              value={settings.review_max_cost_usd ?? 0}
              onChange={(value) =>
                setSettings({ ...settings, review_max_cost_usd: value })
              }
            />
            <LimitInput
              label="Model calls"
              unlimitedId={unlimitedId}
              value={settings.review_max_calls ?? 0}
              onChange={(value) =>
                setSettings({
                  ...settings,
                  review_max_calls: Math.round(value),
                })
              }
            />
            <LimitInput
              label="Minutes"
              unlimitedId={unlimitedId}
              value={settings.review_max_minutes ?? 0}
              onChange={(value) =>
                setSettings({
                  ...settings,
                  review_max_minutes: Math.round(value),
                })
              }
            />
          </div>
          <p id={unlimitedId} className="ui-muted mt-2">
            0 = no limit
          </p>
        </div>
        <Fold
          id="review-reader"
          variant="row"
          title="Document read limits"
          detail={
            changedReads &&
            `${reads} per call · ${validationReads} for validation`
          }
        >
          <div className="space-y-2">
            <p className="ui-muted">
              Each page, image or text range counts as one read.
            </p>
            <div className="grid gap-3 sm:grid-cols-2">
              {READ_LIMITS.map(({ key, label, usual }) => (
                <Field
                  key={key}
                  label={label}
                  help={`1–512 reads. Default ${usual}.`}
                >
                  {(field) => (
                    <NumberField
                      id={field.id}
                      aria-describedby={field.describedBy}
                      min={1}
                      max={512}
                      value={settings[key] ?? usual}
                      onChange={(value) =>
                        setSettings({ ...settings, [key]: value })
                      }
                      className="w-full"
                    />
                  )}
                </Field>
              ))}
            </div>
          </div>
        </Fold>
      </div>
    </>
  );
}
