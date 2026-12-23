import { Icon } from "../../ui/icons";
import Checkbox from "../../ui/Checkbox";
import IconButton from "../../ui/IconButton";
import Tooltip from "../../ui/Tooltip";
import Select from "../../ui/Select";
import SelectField from "./SelectField";
// Structural outline editor for automation chains. Steps are sentences with
// inline editors; add, reorder, nest, and delete without touching JSON. The
// exact definition remains visible in the builder's advanced view.

import { useState } from "react";
import {
  localDateTime,
  localDateTimeHint,
  readLocalDateTime,
} from "../../lib/localDateTime";
import type { Binding, Chain, Step } from "../../lib/taskTypes";
import {
  allStepIds,
  blankStep,
  describeStep,
  STEP_KIND_LABELS,
} from "./language";
import { BindingPicker, ConditionEditor } from "./ConditionEditor";
import { NumberField } from "./NumberField";
import { CheckField, ModelFields, type StepPlace } from "./StepChoices";

const ADD_GROUPS: [string, Step["kind"][]][] = [
  [
    "Do",
    [
      "workspace",
      "review",
      "snapshot",
      "check",
      "literatureLookup",
      "paperSearch",
      "digest",
      "deliver",
    ],
  ],
  ["Wait", ["input", "delay", "until"]],
  ["Logic", ["if", "repeat", "while", "parallel", "forEach", "chain"]],
];

export interface ProfileChoice {
  id: string;
  name: string;
}

interface Shared {
  chain: Chain;
  profiles: ProfileChoice[];
  place: StepPlace | null;
  expanded: Set<string>;
  toggle: (id: string, open?: boolean) => void;
}

function AddStepMenu({
  onAdd,
  label,
}: {
  onAdd: (kind: Step["kind"]) => void;
  label: string;
}) {
  return (
    <Select<Step["kind"]>
      size="sm"
      className="task-add-step"
      label={label}
      value=""
      placeholder="+ Add step…"
      onChange={onAdd}
      options={ADD_GROUPS.flatMap(([group, kinds]) =>
        kinds.map((kind) => ({
          value: kind,
          label: STEP_KIND_LABELS[kind],
          group,
        })),
      )}
    />
  );
}

function BindingField({
  shared,
  step,
  label,
  value,
  onChange,
}: {
  shared: Shared;
  step: Step;
  label: string;
  value: Binding;
  onChange: (binding: Binding) => void;
}) {
  return (
    <label className="task-field">
      {label}
      <BindingPicker
        chain={shared.chain}
        targetStepId={step.id}
        value={value}
        onChange={onChange}
        label={`${label} for ${step.label}`}
      />
    </label>
  );
}

function StepEditor({
  shared,
  step,
  onChange,
}: {
  shared: Shared;
  step: Step;
  onChange: (step: Step) => void;
}) {
  const set = (patch: Partial<Step>) => onChange({ ...step, ...patch } as Step);
  return (
    <div className="task-step-editor">
      <label className="task-field">
        Step name
        <input
          className="ui-input"
          value={step.label}
          onChange={(event) => set({ label: event.target.value })}
        />
      </label>
      {step.kind === "workspace" && (
        <>
          <label className="task-field">
            Prompt
            <textarea
              className="ui-input"
              rows={3}
              value={step.prompt}
              onChange={(event) => set({ prompt: event.target.value })}
              placeholder="What should the assistant do? Refer to an earlier step's result with {{output:stepId#/pointer}}."
            />
          </label>
          <ModelFields
            place={shared.place}
            model={step.model ?? ""}
            effort={step.effort ?? ""}
            onChange={(choice) => {
              const { model: _model, effort: _effort, ...rest } = step;
              onChange({ ...rest, ...choice });
            }}
          />
        </>
      )}
      {step.kind === "review" && (
        <>
          <BindingField
            shared={shared}
            step={step}
            label="Review this"
            value={step.input}
            onChange={(input) => set({ input })}
          />
          <SelectField
            label="Workflow"
            placeholder="Select a workflow"
            value={step.profileId}
            onChange={(profileId) => set({ profileId })}
            options={shared.profiles.map((profile) => ({
              value: profile.id,
              label: profile.name,
            }))}
          />
        </>
      )}
      {step.kind === "snapshot" && (
        <>
          <BindingField
            shared={shared}
            step={step}
            label="Save this"
            value={step.input}
            onChange={(input) => set({ input })}
          />
          <div className="task-form-row">
            <label className="task-field">
              File name
              <input
                className="ui-input"
                value={step.filename}
                onChange={(event) => set({ filename: event.target.value })}
              />
            </label>
            <Checkbox
              checked={step.requireChange ?? false}
              onChange={(checked) => set({ requireChange: checked })}
              label="Only if it changed"
            />
          </div>
        </>
      )}
      {step.kind === "deliver" && (
        <BindingField
          shared={shared}
          step={step}
          label="Deliver this"
          value={step.input}
          onChange={(input) => set({ input })}
        />
      )}
      {step.kind === "check" && (
        <CheckField
          place={shared.place}
          value={step.profileId}
          onChange={(profileId, name) =>
            set({
              profileId,
              // The step takes the check's name until it is given its own.
              ...(step.label === STEP_KIND_LABELS.check
                ? { label: `Run ${name}` }
                : {}),
            })
          }
        />
      )}
      {step.kind === "capturedCheck" && (
        <label className="task-field">
          Captured plan id
          <input
            className="ui-input"
            value={step.planId}
            onChange={(event) => set({ planId: event.target.value })}
          />
        </label>
      )}
      {step.kind === "literatureLookup" && (
        <label className="task-field">
          Search for
          <input
            className="ui-input"
            value={step.query}
            onChange={(event) => set({ query: event.target.value })}
          />
        </label>
      )}
      {step.kind === "paperSearch" && (
        <label className="task-field">
          Search arXiv for
          <input
            className="ui-input"
            maxLength={200}
            value={step.query}
            onChange={(event) => set({ query: event.target.value })}
          />
        </label>
      )}
      {(step.kind === "paperSearch" || step.kind === "digest") && (
        <label className="task-field">
          Days to look back
          <input
            className="ui-input"
            type="number"
            min={1}
            max={step.kind === "digest" ? 31 : 90}
            value={step.days ?? 7}
            onChange={(event) =>
              set({ days: Math.max(1, Math.round(Number(event.target.value))) })
            }
          />
        </label>
      )}
      {step.kind === "input" && (
        <label className="task-field">
          Question for you
          <textarea
            className="ui-input"
            rows={2}
            value={step.prompt}
            onChange={(event) => set({ prompt: event.target.value })}
            placeholder="What input should Pipeline wait for?"
          />
        </label>
      )}
      {step.kind === "delay" && (
        <label className="task-field">
          Wait (minutes)
          <NumberField
            min={1}
            value={Math.round(step.seconds / 60)}
            onChange={(minutes) => set({ seconds: minutes * 60 })}
          />
        </label>
      )}
      {step.kind === "until" && (
        <>
          <label className="task-field">
            Wait until
            <input
              className="ui-input"
              type="datetime-local"
              aria-describedby={`${step.id}-until-hint`}
              value={localDateTime(new Date(step.at * 1000))}
              onChange={(event) => {
                const at = readLocalDateTime(event.target);
                if (at !== null) set({ at });
              }}
            />
          </label>
          <p className="task-muted" id={`${step.id}-until-hint`}>
            {localDateTimeHint}
          </p>
        </>
      )}
      {step.kind === "if" && (
        <ConditionEditor
          chain={shared.chain}
          targetStepId={step.id}
          value={step.condition}
          onChange={(condition) => set({ condition })}
          label={`Condition for ${step.label}`}
        />
      )}
      {(step.kind === "repeat" || step.kind === "while") && (
        <>
          <label className="task-field">
            Maximum repetitions
            <NumberField
              min={1}
              max={32}
              value={step.maxIterations}
              onChange={(maxIterations) => set({ maxIterations })}
            />
          </label>
          <ConditionEditor
            chain={shared.chain}
            targetStepId={step.id}
            value={step.kind === "repeat" ? step.until : step.condition}
            onChange={(condition) =>
              step.kind === "repeat"
                ? set({ until: condition })
                : set({ condition })
            }
            label={
              step.kind === "repeat"
                ? `Stop when (for ${step.label})`
                : `Keep going while (for ${step.label})`
            }
          />
        </>
      )}
      {step.kind === "forEach" && (
        <>
          <BindingField
            shared={shared}
            step={step}
            label="For each item in"
            value={step.input}
            onChange={(input) => set({ input })}
          />
          <label className="task-field">
            Maximum items
            <NumberField
              min={1}
              max={64}
              value={step.maxItems}
              onChange={(maxItems) => set({ maxItems })}
            />
          </label>
        </>
      )}
      {step.kind === "chain" && (
        <label className="task-field">
          Group name
          <input
            className="ui-input"
            value={step.chain.name}
            onChange={(event) =>
              set({ chain: { ...step.chain, name: event.target.value } })
            }
          />
        </label>
      )}
    </div>
  );
}

function NestedLists({
  shared,
  step,
  onChange,
}: {
  shared: Shared;
  step: Step;
  onChange: (step: Step) => void;
}) {
  if (step.kind === "if")
    return (
      <>
        <StepList
          shared={shared}
          steps={step.thenSteps}
          onChange={(thenSteps) => onChange({ ...step, thenSteps })}
          label={`Steps when ${step.label} holds`}
        />
        {step.elseSteps ? (
          <>
            <p className="task-branch-label">Otherwise</p>
            <StepList
              shared={shared}
              steps={step.elseSteps}
              onChange={(elseSteps) => onChange({ ...step, elseSteps })}
              label={`Steps otherwise for ${step.label}`}
            />
          </>
        ) : (
          <button
            type="button"
            className="task-condition-add"
            onClick={() => onChange({ ...step, elseSteps: [] })}
          >
            + Otherwise branch
          </button>
        )}
      </>
    );
  if (
    step.kind === "repeat" ||
    step.kind === "while" ||
    step.kind === "forEach"
  )
    return (
      <StepList
        shared={shared}
        steps={step.steps}
        onChange={(steps) => onChange({ ...step, steps })}
        label={`Steps inside ${step.label}`}
      />
    );
  if (step.kind === "parallel")
    return (
      <>
        {step.branches.map((branch, index) => (
          <div key={index} className="task-branch">
            <p className="task-branch-label">
              Branch {index + 1}
              {step.branches.length > 1 && (
                <IconButton
                  type="button"
                  label={`Remove branch ${index + 1}`}
                  onClick={() =>
                    onChange({
                      ...step,
                      branches: step.branches.filter((_, i) => i !== index),
                    })
                  }
                >
                  <Icon name="close" className="h-4 w-4" />
                </IconButton>
              )}
            </p>
            <StepList
              shared={shared}
              steps={branch}
              onChange={(next) =>
                onChange({
                  ...step,
                  branches: step.branches.map((b, i) =>
                    i === index ? next : b,
                  ),
                })
              }
              label={`Steps in branch ${index + 1} of ${step.label}`}
            />
          </div>
        ))}
        {step.branches.length < 8 && (
          <button
            type="button"
            className="task-condition-add"
            onClick={() =>
              onChange({ ...step, branches: [...step.branches, []] })
            }
          >
            + Branch
          </button>
        )}
      </>
    );
  if (step.kind === "chain")
    return (
      <StepList
        shared={shared}
        steps={step.chain.steps}
        onChange={(steps) =>
          onChange({ ...step, chain: { ...step.chain, steps } })
        }
        label={`Steps inside ${step.chain.name}`}
      />
    );
  return null;
}

const CONTAINER_KINDS = new Set<Step["kind"]>([
  "if",
  "repeat",
  "while",
  "parallel",
  "forEach",
  "chain",
]);

function StepList({
  shared,
  steps,
  onChange,
  label,
}: {
  shared: Shared;
  steps: Step[];
  onChange: (steps: Step[]) => void;
  label: string;
}) {
  return (
    <ol className="task-outline task-outline--editable" aria-label={label}>
      {steps.map((step, index) => {
        const open = shared.expanded.has(step.id);
        return (
          <li key={step.id}>
            <div className="task-outline-row">
              <span className="task-step-number">{index + 1}</span>
              <Tooltip label={open ? "Collapse step" : "Edit step"}>
                <button
                  type="button"
                  className="task-outline-sentence"
                  aria-expanded={open}
                  onClick={() => shared.toggle(step.id)}
                >
                  <span className="task-outline-label">{step.label}</span>
                  <small>
                    {describeStep(
                      shared.chain,
                      step,
                      (id) =>
                        shared.profiles.find((profile) => profile.id === id)
                          ?.name ?? id,
                    )}
                  </small>
                </button>
              </Tooltip>
              <span className="task-outline-tools">
                <button
                  className="ui-button ui-button--sm ui-button--quiet"
                  type="button"
                  aria-label={`Move ${step.label} up`}
                  disabled={index === 0}
                  onClick={() => {
                    const next = [...steps];
                    [next[index - 1], next[index]] = [
                      next[index],
                      next[index - 1],
                    ];
                    onChange(next);
                  }}
                >
                  ↑
                </button>
                <button
                  className="ui-button ui-button--sm ui-button--quiet"
                  type="button"
                  aria-label={`Move ${step.label} down`}
                  disabled={index === steps.length - 1}
                  onClick={() => {
                    const next = [...steps];
                    [next[index], next[index + 1]] = [
                      next[index + 1],
                      next[index],
                    ];
                    onChange(next);
                  }}
                >
                  ↓
                </button>
                <IconButton
                  type="button"
                  label={`Remove ${step.label}`}
                  onClick={() => onChange(steps.filter((_, i) => i !== index))}
                >
                  <Icon name="close" className="h-4 w-4" />
                </IconButton>
              </span>
            </div>
            {open && (
              <StepEditor
                shared={shared}
                step={step}
                onChange={(next) =>
                  onChange(steps.map((s, i) => (i === index ? next : s)))
                }
              />
            )}
            {CONTAINER_KINDS.has(step.kind) && (
              <NestedLists
                shared={shared}
                step={step}
                onChange={(next) =>
                  onChange(steps.map((s, i) => (i === index ? next : s)))
                }
              />
            )}
          </li>
        );
      })}
      <li className="task-outline-add">
        <AddStepMenu
          label={`Add to ${label}`}
          onAdd={(kind) => {
            const step = blankStep(kind, allStepIds(shared.chain.steps));
            onChange([...steps, step]);
            shared.toggle(step.id, true);
          }}
        />
      </li>
    </ol>
  );
}

export default function OutlineEditor({
  chain,
  onChange,
  profiles,
  place = null,
}: {
  chain: Chain;
  onChange: (chain: Chain) => void;
  profiles: ProfileChoice[];
  /** The chosen conversation's project and connection. */
  place?: StepPlace | null;
}) {
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const shared: Shared = {
    chain,
    profiles,
    place,
    expanded,
    toggle: (id, open) =>
      setExpanded((current) => {
        const next = new Set(current);
        const shouldOpen = open ?? !next.has(id);
        if (shouldOpen) next.add(id);
        else next.delete(id);
        return next;
      }),
  };
  return (
    <div className="task-outline-editor">
      <StepList
        shared={shared}
        steps={chain.steps}
        onChange={(steps) => onChange({ ...chain, steps })}
        label="Automation steps"
      />
    </div>
  );
}
