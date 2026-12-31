import { Icon } from "../../ui/icons";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
// Typed pickers for chain bindings and conditions. Conditions read back as a
// sentence; the raw definition stays visible in the builder's advanced view.

import { useMemo } from "react";
import useDraftText from "../../hooks/useDraftText";
import type {
  Binding,
  Chain,
  Condition,
  Json,
  Step,
} from "../../lib/taskTypes";
import { describeCondition, OUTPUT_FIELDS, stepsBefore } from "./language";

interface OutputOption {
  value: string;
  label: string;
  binding: Binding;
}

function outputOptions(chain: Chain, targetStepId: string | null) {
  const prior = targetStepId
    ? stepsBefore(chain, targetStepId)
    : allSteps(chain.steps);
  const options: OutputOption[] = [];
  for (const step of prior) {
    const fields = OUTPUT_FIELDS[step.kind];
    if (!fields) continue;
    for (const field of fields) {
      options.push({
        value: `output:${step.id}:${field.pointer}`,
        label: `${step.label}: ${field.label}`,
        binding: {
          kind: "output",
          step: step.id,
          ...(field.pointer ? { pointer: field.pointer } : {}),
        },
      });
    }
  }
  return options;
}

function allSteps(steps: Step[], into: Step[] = []): Step[] {
  for (const step of steps) {
    into.push(step);
    if (step.kind === "if") {
      allSteps(step.thenSteps, into);
      allSteps(step.elseSteps ?? [], into);
    } else if (
      step.kind === "repeat" ||
      step.kind === "while" ||
      step.kind === "forEach"
    )
      allSteps(step.steps, into);
    else if (step.kind === "parallel")
      step.branches.forEach((branch) => allSteps(branch, into));
    else if (step.kind === "chain") allSteps(step.chain.steps, into);
  }
  return into;
}

function bindingKey(binding: Binding): string {
  if (binding.kind === "output")
    return `output:${binding.step}:${binding.pointer ?? ""}`;
  if (binding.kind === "input") return "input";
  if (binding.kind === "firstAvailable") return "first";
  return "literal";
}

export function BindingPicker({
  id,
  chain,
  targetStepId,
  value,
  onChange,
  label,
}: {
  /** For the visible label over it, when it has one. */
  id?: string;
  chain: Chain;
  targetStepId: string | null;
  value: Binding;
  onChange: (binding: Binding) => void;
  label: string;
}) {
  const options = useMemo(
    () => outputOptions(chain, targetStepId),
    [chain, targetStepId],
  );
  const key = bindingKey(value);
  const known = options.some((option) => option.value === key);
  return (
    <div className="task-binding">
      <Select
        id={id}
        size="sm"
        className="max-w-60"
        label={label}
        value={known ? key : key.startsWith("output:") ? "output-custom" : key}
        onChange={(next) => {
          if (next === "input") onChange({ kind: "input", key: "value" });
          else if (next === "literal")
            onChange({ kind: "literal", value: { path: "" } });
          else if (next === "first")
            onChange({
              kind: "firstAvailable",
              values: [
                options[0]?.binding ?? { kind: "input", key: "value" },
                options[1]?.binding ?? { kind: "input", key: "value" },
              ],
            });
          else {
            const option = options.find((o) => o.value === next);
            if (option) onChange(option.binding);
          }
        }}
        options={[
          ...options.map((option) => ({
            value: option.value,
            label: option.label,
          })),
          ...(!known && key.startsWith("output:")
            ? [
                {
                  value: "output-custom",
                  label: `Exact reference (${key.slice(7)})`,
                },
              ]
            : []),
          { value: "input", label: "A named input…" },
          { value: "literal", label: "A file path…" },
          { value: "first", label: "First available of…" },
        ]}
      />
      {value.kind === "input" && (
        <TextField
          label={`${label} input name`}
          hideLabel
          className="max-w-60"
          value={value.key}
          onChange={(event) =>
            onChange({ kind: "input", key: event.target.value })
          }
          placeholder="Input name"
        />
      )}
      {value.kind === "literal" && (
        <TextField
          label={`${label} file path`}
          hideLabel
          className="max-w-60"
          value={
            value.value &&
            typeof value.value === "object" &&
            "path" in value.value
              ? String((value.value as { path: unknown }).path)
              : JSON.stringify(value.value)
          }
          onChange={(event) =>
            onChange({ kind: "literal", value: { path: event.target.value } })
          }
          placeholder="paper/main.tex"
        />
      )}
      {value.kind === "firstAvailable" && (
        <div className="task-binding-list">
          {value.values.map((inner, index) => (
            <div key={index} className="task-binding-list-row">
              <BindingPicker
                chain={chain}
                targetStepId={targetStepId}
                value={inner}
                onChange={(next) => {
                  const values = [...value.values];
                  values[index] = next;
                  onChange({ kind: "firstAvailable", values });
                }}
                label={`${label} choice ${index + 1}`}
              />
              {value.values.length > 2 && (
                <IconButton
                  size="sm"
                  label={`Remove ${label} choice ${index + 1}`}
                  onClick={() =>
                    onChange({
                      kind: "firstAvailable",
                      values: value.values.filter((_, i) => i !== index),
                    })
                  }
                >
                  <Icon name="close" />
                </IconButton>
              )}
            </div>
          ))}
          <Button
            size="sm"
            className="justify-self-start"
            onClick={() =>
              onChange({
                kind: "firstAvailable",
                values: [
                  ...value.values,
                  options[0]?.binding ?? { kind: "input", key: "value" },
                ],
              })
            }
          >
            + Fallback
          </Button>
        </div>
      )}
    </div>
  );
}

// --- Condition model -------------------------------------------------------

type Comparison = "isTrue" | "isFalse" | "equals" | "below" | "exists";

interface Leaf {
  negate: boolean;
  binding: Binding;
  comparison: Comparison;
  value: string;
}

interface EditableModel {
  combine: "all" | "any";
  leaves: Leaf[];
}

// "equals" text is a plain string unless it reads as a JSON number, boolean,
// null, quoted string, object or array. A string that would read as one of
// those displays quoted, so text and value round-trip exactly.
const JSON_LITERAL =
  /^(-?\d+(\.\d+)?([eE][+-]?\d+)?|true|false|null|".*"|\{.*\}|\[.*\])$/s;

function parseEqualsText(text: string): Json {
  const trimmed = text.trim();
  if (!JSON_LITERAL.test(trimmed)) return text;
  try {
    return JSON.parse(trimmed) as Json;
  } catch {
    return text;
  }
}

function equalsText(value: Json): string {
  if (typeof value === "string" && parseEqualsText(value) === value)
    return value;
  return JSON.stringify(value);
}

function leafFromCondition(condition: Condition): Leaf | null {
  let negate = false;
  let inner = condition;
  if (inner.op === "not") {
    negate = true;
    inner = inner.condition;
    if (inner.op === "not") return null;
  }
  if (inner.op === "equals") {
    if (inner.right === true)
      return { negate, binding: inner.left, comparison: "isTrue", value: "" };
    if (inner.right === false)
      return { negate, binding: inner.left, comparison: "isFalse", value: "" };
    return {
      negate,
      binding: inner.left,
      comparison: "equals",
      value: equalsText(inner.right),
    };
  }
  if (inner.op === "lessThan")
    return {
      negate,
      binding: inner.left,
      comparison: "below",
      value: String(inner.right),
    };
  if (inner.op === "exists")
    return { negate, binding: inner.value, comparison: "exists", value: "" };
  return null;
}

export function modelFromCondition(condition: Condition): EditableModel | null {
  const single = leafFromCondition(condition);
  if (single) return { combine: "all", leaves: [single] };
  if (condition.op === "all" || condition.op === "any") {
    const leaves = condition.conditions.map(leafFromCondition);
    if (leaves.every((leaf): leaf is Leaf => leaf !== null))
      return { combine: condition.op, leaves };
  }
  return null;
}

function leafToCondition(leaf: Leaf): Condition {
  const parsed =
    leaf.comparison === "equals" ? parseEqualsText(leaf.value) : leaf.value;
  const inner: Condition =
    leaf.comparison === "isTrue"
      ? { op: "equals", left: leaf.binding, right: true }
      : leaf.comparison === "isFalse"
        ? { op: "equals", left: leaf.binding, right: false }
        : leaf.comparison === "equals"
          ? { op: "equals", left: leaf.binding, right: parsed }
          : leaf.comparison === "below"
            ? {
                op: "lessThan",
                left: leaf.binding,
                right: Number(leaf.value) || 0,
              }
            : { op: "exists", value: leaf.binding };
  return leaf.negate ? { op: "not", condition: inner } : inner;
}

export function modelToCondition(model: EditableModel): Condition {
  if (model.leaves.length === 1 && model.combine === "all")
    return leafToCondition(model.leaves[0]);
  return {
    op: model.combine,
    conditions: model.leaves.map(leafToCondition),
  };
}

/** Keeps typed text local; the condition updates on blur or Enter. */
function LeafValueInput({
  leaf,
  label,
  onCommit,
}: {
  leaf: Leaf;
  label: string;
  onCommit: (value: string) => void;
}) {
  const below = leaf.comparison === "below";
  const draft = useDraftText(leaf.value, (text) => {
    // A threshold must be a finite number; anything else reverts.
    if (below && (!text.trim() || !Number.isFinite(Number(text)))) return;
    onCommit(below ? String(Number(text)) : text);
  });
  return (
    <TextField
      label={label}
      hideLabel
      className="max-w-60"
      inputMode={below ? "decimal" : undefined}
      placeholder={below ? "1" : "value"}
      {...draft}
    />
  );
}

export function ConditionEditor({
  chain,
  targetStepId,
  value,
  onChange,
  label,
}: {
  chain: Chain;
  targetStepId: string | null;
  value: Condition;
  onChange: (condition: Condition) => void;
  label: string;
}) {
  const model = modelFromCondition(value);
  if (!model) {
    // Structures beyond the picker (nested groups) stay intact; edit as JSON.
    return (
      <p className="ui-muted">
        {describeCondition(chain, value)}. To change it, choose Copy definition,
        edit it in a .json file, then choose Import definition….
      </p>
    );
  }
  const update = (next: EditableModel) => onChange(modelToCondition(next));
  return (
    <div className="task-condition" role="group" aria-label={label}>
      <p className="task-condition-sentence">
        {describeCondition(chain, value)}
      </p>
      {model.leaves.map((leaf, index) => (
        <div key={index} className="task-condition-row">
          {index > 0 && (
            <Select<"all" | "any">
              size="sm"
              className="max-w-60"
              label="Combine conditions"
              value={model.combine}
              onChange={(combine) => update({ ...model, combine })}
              options={[
                { value: "all", label: "and" },
                { value: "any", label: "or" },
              ]}
            />
          )}
          <BindingPicker
            chain={chain}
            targetStepId={targetStepId}
            value={leaf.binding}
            onChange={(binding) =>
              update({
                ...model,
                leaves: model.leaves.map((l, i) =>
                  i === index ? { ...l, binding } : l,
                ),
              })
            }
            label={`${label} value ${index + 1}`}
          />
          <Select
            size="sm"
            className="max-w-60"
            label={`${label} comparison ${index + 1}`}
            value={leaf.negate ? `not-${leaf.comparison}` : leaf.comparison}
            onChange={(raw) => {
              const negate = raw.startsWith("not-");
              const comparison = raw.replace(/^not-/, "") as Comparison;
              update({
                ...model,
                leaves: model.leaves.map((l, i) =>
                  i === index ? { ...l, negate, comparison } : l,
                ),
              });
            }}
            options={[
              { value: "isTrue", label: "is true" },
              { value: "isFalse", label: "is false" },
              { value: "equals", label: "equals" },
              { value: "below", label: "is below" },
              { value: "exists", label: "exists" },
              { value: "not-exists", label: "does not exist" },
            ]}
          />
          {(leaf.comparison === "equals" || leaf.comparison === "below") && (
            <LeafValueInput
              key={leaf.comparison}
              leaf={leaf}
              label={`${label} comparison value ${index + 1}`}
              onCommit={(value) =>
                update({
                  ...model,
                  leaves: model.leaves.map((l, i) =>
                    i === index ? { ...l, value } : l,
                  ),
                })
              }
            />
          )}
          {model.leaves.length > 1 && (
            <IconButton
              size="sm"
              label={`Remove condition ${index + 1}`}
              onClick={() =>
                update({
                  ...model,
                  leaves: model.leaves.filter((_, i) => i !== index),
                })
              }
            >
              <Icon name="close" />
            </IconButton>
          )}
        </div>
      ))}
      <Button
        size="sm"
        className="justify-self-start"
        onClick={() =>
          update({
            ...model,
            leaves: [
              ...model.leaves,
              {
                negate: false,
                binding:
                  outputOptions(chain, targetStepId)[0]?.binding ??
                  ({ kind: "input", key: "value" } as Binding),
                comparison: "exists",
                value: "",
              },
            ],
          })
        }
      >
        + Condition
      </Button>
    </div>
  );
}
