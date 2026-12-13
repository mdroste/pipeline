import { useId } from "react";
import { providerAvailability } from "../../lib/connections";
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

import { selectClass, inputClass, SectionHeader, Field } from "./controls";
import { SettingRow } from "./SaveState";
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
  const backupStatus = (status: "ready" | "unknown") =>
    backupOptions.find(
      (provider) =>
        providerAvailability(provider, settings, dependencies) === status,
    );
  const backupChoice = backupStatus("ready") ?? backupStatus("unknown");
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
        description="Reviews use the default model unless a stage or review-design step overrides it."
      />
      <div className="space-y-0">
        <section className="space-y-5">
          <div className="divide-y divide-gray-200 dark:divide-neutral-800">
            <div>
              <ModelStage
                title="Parallel steps"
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
                  label="Parallel steps"
                  help="Parallel steps use the default review model. Add a model for a second opinion on each step."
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
            </div>
            <details
              className="settings-stage-exceptions py-3"
              open={exceptionCount > 0}
            >
              <summary className="cursor-pointer text-sm text-gray-800 dark:text-neutral-200">
                <span className="font-medium">Stage exceptions</span>
                <span className="ml-2 text-xs text-gray-500 dark:text-neutral-400">
                  {exceptionCount === 0 ? "None" : `${exceptionCount} set`}
                </span>
              </summary>
              <div>
                <ModelStage
                  title="Document bundle preparation"
                  inherited={
                    !settings.default_orientation_agent
                      ? inheritsDefault
                      : undefined
                  }
                  agents={[orientationAgent]}
                  models={settings.default_orientation_model_overrides}
                  efforts={settings.default_orientation_effort_overrides}
                  settings={settings}
                  catalogs={catalogs}
                >
                  <AgentDefaultsControl
                    agents={[orientationAgent]}
                    modelOverrides={
                      settings.default_orientation_model_overrides
                    }
                    effortOverrides={
                      settings.default_orientation_effort_overrides
                    }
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
                    label="Document bundle preparation"
                    help="Reads the inputs and selects the specialist reviewers."
                    onChange={(next) =>
                      setSettings({
                        ...settings,
                        default_orientation_agent: next.agents[0],
                        default_orientation_model_overrides:
                          next.modelOverrides,
                        default_orientation_effort_overrides:
                          next.effortOverrides,
                      })
                    }
                  />
                </ModelStage>
              </div>
              <div>
                <ModelStage
                  title="Combine results"
                  inherited={
                    !settings.default_merge_agent
                      ? `Same as sequential steps: ${sequentialSummary}`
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
                      label: "Same as sequential steps",
                      onSelect: () =>
                        setSettings({
                          ...settings,
                          default_merge_agent: "",
                          default_merge_model_overrides: {},
                          default_merge_effort_overrides: {},
                        }),
                    }}
                    label="Combine results"
                    help="Choose one model to combine results when a parallel step uses more than one provider."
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
              </div>
              <div>
                <ModelStage
                  title="Sequential steps"
                  inherited={
                    !settings.default_sequential_agent
                      ? inheritsDefault
                      : undefined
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
                    effortOverrides={
                      settings.default_sequential_effort_overrides
                    }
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
                    label="Sequential steps"
                    help="Choose one model for steps that run one at a time."
                    onChange={(next) =>
                      setSettings({
                        ...settings,
                        default_sequential_agent: next.agents[0],
                        default_sequential_model_overrides: next.modelOverrides,
                        default_sequential_effort_overrides:
                          next.effortOverrides,
                      })
                    }
                  />
                </ModelStage>
              </div>
            </details>
            <div
              id="usage-limit-fallback"
              tabIndex={-1}
              className="settings-anchor py-3"
            >
              <label className="flex items-start gap-2.5 text-sm text-gray-800 dark:text-neutral-200">
                <input
                  aria-label="Enable usage-limit fallback"
                  type="checkbox"
                  checked={Boolean(usageLimitFallbackAgent)}
                  disabled={!usageLimitFallbackAgent && !backupChoice}
                  onChange={(event) =>
                    setSettings({
                      ...settings,
                      usage_limit_fallback_agent: event.target.checked
                        ? (backupChoice ?? "")
                        : "",
                    })
                  }
                  className="mt-0.5 rounded border-gray-300 accent-gray-900 dark:border-neutral-700 dark:accent-neutral-200"
                />
                <span>
                  <span className="font-medium">
                    Continue after an account usage limit
                  </span>
                  <span className="mt-0.5 block text-xs leading-5 text-gray-500 dark:text-neutral-400">
                    If you reach a usage or credit limit, Pipeline retries the
                    call with your backup provider. Temporary rate limits use
                    Step retries instead.
                    {!usageLimitFallbackAgent &&
                      !backupChoice &&
                      " Connect a second provider to use a backup."}
                  </span>
                </span>
              </label>
              {usageLimitFallbackAgent && (
                <div className="mt-4 pl-6">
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
                    help="Pipeline tries this provider once for the call that reached the limit."
                    onChange={(next) =>
                      setSettings({
                        ...settings,
                        usage_limit_fallback_agent: next.agents[0],
                        usage_limit_fallback_model_overrides:
                          next.modelOverrides,
                        usage_limit_fallback_effort_overrides:
                          next.effortOverrides,
                      })
                    }
                  />
                </div>
              )}
            </div>
          </div>
        </section>
      </div>
    </>
  );
}

function LimitInput({
  label,
  description,
  value,
  onChange,
}: {
  label: string;
  description: string;
  value: number;
  onChange: (value: number) => void;
}) {
  const descriptionId = useId();
  return (
    <label className="flex flex-col gap-1 text-ui-label text-gray-600 dark:text-neutral-400">
      {label}
      <DecimalField
        aria-label={`Review limit: ${label}`}
        aria-describedby={descriptionId}
        min={0}
        value={value}
        onChange={(next) => onChange(next > 0 ? next : 0)}
        className={inputClass}
      />
      <span id={descriptionId}>{description} 0 = no limit.</span>
    </label>
  );
}

export function WorkflowSection({
  settings,
  setSettings,
}: {
  settings: Settings;
  setSettings: (s: Settings) => void;
}) {
  return (
    <>
      <SectionHeader title="Execution" />
      <div>
        <SettingRow label="Model calls at once" description="Per review.">
          <div className="flex items-center gap-3">
            <input
              aria-label="Model calls at once"
              type="range"
              min={1}
              max={20}
              value={settings.max_workers}
              onChange={(e) =>
                setSettings({
                  ...settings,
                  max_workers: parseInt(e.target.value, 10),
                })
              }
              className="flex-1 accent-gray-900 dark:accent-gray-300"
            />
            <span className="w-6 text-center font-mono text-sm text-gray-700 dark:text-neutral-300">
              {settings.max_workers}
            </span>
          </div>
        </SettingRow>

        <SettingRow
          label="Step time limit"
          description="Time limit per model call, including document preparation. Set the PDF-reading limit under PDF extraction."
        >
          <select
            aria-label="Step time limit"
            value={settings.step_timeout_secs}
            onChange={(e) =>
              setSettings({
                ...settings,
                step_timeout_secs: parseInt(e.target.value, 10),
              })
            }
            className={selectClass}
          >
            <option value={600}>10 minutes</option>
            <option value={1200}>20 minutes</option>
            <option value={1800}>30 minutes</option>
            <option value={2700}>45 minutes (default)</option>
            <option value={3600}>60 minutes</option>
            <option value={7200}>120 minutes</option>
          </select>
        </SettingRow>

        <SettingRow label="Step retries" description="0 disables retries.">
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
              className="flex-1 accent-gray-900 dark:accent-gray-300"
            />
            <span className="w-6 text-center font-mono text-sm text-gray-700 dark:text-neutral-300">
              {settings.max_retries}
            </span>
          </div>
        </SettingRow>

        <SettingRow
          label="Reviews at once"
          description="Higher values can reach provider limits sooner."
        >
          <select
            id="max-concurrent-reviews"
            aria-label="Reviews at once"
            value={settings.max_concurrent_reviews ?? 2}
            onChange={(e) =>
              setSettings({
                ...settings,
                max_concurrent_reviews: parseInt(e.target.value, 10),
              })
            }
            className={selectClass}
          >
            <option value={1}>1 (one at a time)</option>
            <option value={2}>2 (default)</option>
            <option value={3}>3</option>
            <option value={4}>4</option>
          </select>
        </SettingRow>

        <div className="pt-3">
          <Field
            label="Review limits"
            help="At a limit, running steps finish and Pipeline saves a partial report. No new steps start."
          >
            <div id="review-limits" className="grid gap-2 sm:grid-cols-3">
              <LimitInput
                label="Cost (USD)"
                description="API use at list prices; excludes subscriptions."
                value={settings.review_max_cost_usd ?? 0}
                onChange={(value) =>
                  setSettings({ ...settings, review_max_cost_usd: value })
                }
              />
              <LimitInput
                label="Model calls"
                description="Applies to subscriptions too."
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
                description="Applies to subscriptions too."
                value={settings.review_max_minutes ?? 0}
                onChange={(value) =>
                  setSettings({
                    ...settings,
                    review_max_minutes: Math.round(value),
                  })
                }
              />
            </div>
          </Field>
        </div>
        <div className="pt-3" id="review-reader">
          <Field
            label="Document read limits"
            help="Each page, image or text range counts as one read. Each validation batch gets a fresh allowance. Image size and provider limits still apply. Claude Code uses its own reader."
          >
            <div className="grid gap-3 sm:grid-cols-2">
              {(
                [
                  ["review_max_reads", "Reads per call", 128],
                  [
                    "review_validation_max_reads",
                    "Reads per validation call",
                    256,
                  ],
                ] as const
              ).map(([key, label, fallback]) => (
                <label
                  key={key}
                  className="flex flex-col gap-1 text-ui-label text-gray-600 dark:text-neutral-400"
                >
                  {label}
                  <DecimalField
                    aria-label={label}
                    min={1}
                    max={512}
                    value={settings[key] ?? fallback}
                    onChange={(value) =>
                      setSettings({
                        ...settings,
                        [key]: Math.max(1, Math.min(512, Math.round(value))),
                      })
                    }
                    className={inputClass}
                  />
                  <span>1–512 reads. Default {fallback}.</span>
                </label>
              ))}
            </div>
          </Field>
        </div>
      </div>
    </>
  );
}
