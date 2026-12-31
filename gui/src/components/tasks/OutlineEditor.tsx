import { Icon } from "../../ui/icons";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import Field from "../../ui/Field";
import IconButton from "../../ui/IconButton";
import TextField from "../../ui/TextField";
import Tooltip from "../../ui/Tooltip";
import Select from "../../ui/Select";
import CountField from "./CountField";
import SelectField from "./SelectField";
// Structural outline editor for automation chains. Steps are sentences with
// inline editors; add, reorder, nest, and delete without touching JSON. The
// exact definition remains visible in the builder's advanced view.

import { useState } from "react";
import { localDateTime, readLocalDateTime } from "../../lib/localDateTime";
import type { Binding, Chain, Step } from "../../lib/taskTypes";
import {
  allStepIds,
  blankStep,
  describeStep,
  STEP_KIND_LABELS,
} from "./language";
import { BindingPicker, ConditionEditor } from "./ConditionEditor";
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
    <Field label={label}>
      {(field) => (
        <BindingPicker
          id={field.id}
          chain={shared.chain}
          targetStepId={step.id}
          value={value}
          onChange={onChange}
          label={`${label} for ${step.label}`}
        />
      )}
    </Field>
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
      <TextField
        label="Step name"
        value={step.label}
        onChange={(event) => set({ label: event.target.value })}
      />
      {step.kind === "workspace" && (
        <>
          <TextField
            multiline
            label="Prompt"
            rows={3}
            value={step.prompt}
            onChange={(event) => set({ prompt: event.target.value })}
            placeholder="What should the assistant do?"
          />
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
          <div className="flex flex-wrap gap-4">
            <TextField
              className="flex-1"
              label="File name"
              value={step.filename}
              onChange={(event) => set({ filename: event.target.value })}
            />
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
              // The step takes the command's name until it is given its own.
              // "Run a check" is what earlier versions called the step.
              ...([STEP_KIND_LABELS.check, "Run a check"].includes(step.label)
                ? { label: `Run ${name}` }
                : {}),
            })
          }
        />
      )}
      {step.kind === "capturedCheck" && (
        <TextField
          label="Saved analysis plan"
          value={step.planId}
          onChange={(event) => set({ planId: event.target.value })}
        />
      )}
      {step.kind === "literatureLookup" && (
        <TextField
          label="Search for"
          value={step.query}
          onChange={(event) => set({ query: event.target.value })}
        />
      )}
      {step.kind === "paperSearch" && (
        <TextField
          label="Search arXiv for"
          maxLength={200}
          value={step.query}
          onChange={(event) => set({ query: event.target.value })}
        />
      )}
      {(step.kind === "paperSearch" || step.kind === "digest") && (
        <CountField
          label="Days to look back"
          min={1}
          max={step.kind === "digest" ? 31 : 90}
          value={step.days ?? 7}
          onChange={(days) => set({ days })}
        />
      )}
      {step.kind === "input" && (
        <TextField
          multiline
          label="Question for you"
          rows={2}
          value={step.prompt}
          onChange={(event) => set({ prompt: event.target.value })}
          placeholder="What should Pipeline ask you?"
        />
      )}
      {step.kind === "delay" && (
        <CountField
          label="Wait (minutes)"
          min={1}
          value={Math.round(step.seconds / 60)}
          onChange={(minutes) => set({ seconds: minutes * 60 })}
        />
      )}
      {step.kind === "until" && (
        <TextField
          label="Wait until"
          type="datetime-local"
          value={localDateTime(new Date(step.at * 1000))}
          onChange={(event) => {
            const at = readLocalDateTime(event.target);
            if (at !== null) set({ at });
          }}
        />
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
          <CountField
            label="Maximum repetitions"
            min={1}
            max={32}
            value={step.maxIterations}
            onChange={(maxIterations) => set({ maxIterations })}
          />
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
          <CountField
            label="Maximum items"
            min={1}
            max={64}
            value={step.maxItems}
            onChange={(maxItems) => set({ maxItems })}
          />
        </>
      )}
      {step.kind === "chain" && (
        <TextField
          label="Group name"
          value={step.chain.name}
          onChange={(event) =>
            set({ chain: { ...step.chain, name: event.target.value } })
          }
        />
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
          <Button
            size="sm"
            onClick={() => onChange({ ...step, elseSteps: [] })}
          >
            + Otherwise branch
          </Button>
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
                  size="sm"
                  label={`Remove branch ${index + 1}`}
                  onClick={() =>
                    onChange({
                      ...step,
                      branches: step.branches.filter((_, i) => i !== index),
                    })
                  }
                >
                  <Icon name="close" />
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
          <Button
            size="sm"
            onClick={() =>
              onChange({ ...step, branches: [...step.branches, []] })
            }
          >
            + Branch
          </Button>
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
                <IconButton
                  size="sm"
                  label={`Move ${step.label} up`}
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
                  <Icon name="arrow-up" />
                </IconButton>
                <IconButton
                  size="sm"
                  label={`Move ${step.label} down`}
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
                  <Icon name="arrow-down" />
                </IconButton>
                <IconButton
                  size="sm"
                  label={`Remove ${step.label}`}
                  onClick={() => onChange(steps.filter((_, i) => i !== index))}
                >
                  <Icon name="close" />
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
