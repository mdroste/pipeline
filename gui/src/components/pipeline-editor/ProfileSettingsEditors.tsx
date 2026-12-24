import { Icon } from "../../ui/icons";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import Select from "../../ui/Select";
import { memo, useId, useState } from "react";
import {
  workflowProfileClient,
  type CalibrationDraft,
} from "../../lib/workflowProfileClient";
import type { InputSlot, VarSpec } from "../../lib/workflowTypes";
import useDraftText from "../../hooks/useDraftText";
import Dialog from "../../ui/Dialog";
import Checkbox from "../../ui/Checkbox";
import { workbenchErrorMessage } from "../../lib/workbenchError";

function CalibrateSection({
  onAppend,
  profileId,
}: {
  onAppend: (stepId: string, text: string) => void;
  /** The workflow open in the designer, whose saved rejections are used. */
  profileId?: string;
}) {
  const [draft, setDraft] = useState<CalibrationDraft | null>(null);
  const [text, setText] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const textareaId = useId();
  const closeDraft = () => setDraft(null);

  const run = async () => {
    setLoading(true);
    setError(null);
    try {
      const d = await workflowProfileClient.calibration(profileId);
      setDraft(d);
      setText(d.addendum);
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      setLoading(false);
    }
  };

  return (
    <div>
      <label className="text-sm font-medium text-ink">
        Calibrate from feedback
      </label>
      <p className="text-xs text-ink-muted mt-0.5 mb-2 leading-relaxed">
        Use rejections saved in earlier reports to draft an instruction for the
        synthesis step. Dismissing a project finding leaves review instructions
        unchanged.
      </p>
      <Button size="sm" onClick={run} disabled={loading}>
        {loading ? "Drafting…" : "Draft from my rejected findings"}
      </Button>
      {error && <p className="text-xs text-danger mt-1.5">{error}</p>}

      <Dialog
        open={draft !== null}
        onClose={closeDraft}
        closeOnBackdrop
        title="Calibration draft"
        description={
          draft && (
            <>
              From {draft.rejected_count} rejected issue
              {draft.rejected_count === 1 ? "" : "s"}. Will be appended to step{" "}
              <span className="font-medium">{draft.target_label}</span>. Edit
              before applying.
            </>
          )
        }
        footer={
          <>
            <p className="mr-auto text-ui-meta text-ink-muted">
              Save the workflow to keep this change.
            </p>
            <Button onClick={closeDraft}>Cancel</Button>
            <Button
              variant="primary"
              onClick={() => {
                if (draft && text.trim())
                  onAppend(draft.target_step_id, text.trim());
                setDraft(null);
              }}
              disabled={!text.trim()}
            >
              Append &amp; keep
            </Button>
          </>
        }
      >
        <label htmlFor={textareaId} className="sr-only">
          Calibration instruction
        </label>
        <textarea
          id={textareaId}
          data-autofocus
          value={text}
          onChange={(e) => setText(e.target.value)}
          rows={6}
          className="ui-input w-full"
        />
      </Dialog>
    </div>
  );
}

// A comma-separated list keeps its raw text while it is edited, so separators
// and spaces inside items survive; the parsed list is committed on blur or
// Enter.
function CommaListInput({
  values,
  parse,
  onCommit,
  ...inputProps
}: {
  values: string[];
  parse: (item: string) => string;
  onCommit: (values: string[]) => void;
  "aria-label": string;
  placeholder: string;
  className: string;
}) {
  const draft = useDraftText(values.join(", "), (text) =>
    onCommit(text.split(",").map(parse).filter(Boolean)),
  );
  return <input {...inputProps} {...draft} />;
}

/** `${prefix}1`, `${prefix}2`, … : the first one no other row uses. */
function unusedKey(prefix: string, keys: string[]) {
  let number = 1;
  while (keys.includes(`${prefix}${number}`)) number += 1;
  return `${prefix}${number}`;
}

/**
 * A key field that commits on blur or Enter, so a half-typed key never
 * renames anything. A blank key or one another row uses is refused.
 */
function KeyInput({
  value,
  others,
  onCommit,
  ...inputProps
}: {
  value: string;
  others: string[];
  onCommit: (key: string) => void;
  "aria-label": string;
  className: string;
}) {
  const [error, setError] = useState("");
  const errorId = useId();
  const draft = useDraftText(
    value,
    (key) => {
      if (!key) setError("Enter a key.");
      else if (others.includes(key)) setError(`“${key}” is already used.`);
      else onCommit(key);
    },
    { normalize: (text) => text.replace(/[^a-zA-Z0-9_]/g, "") },
  );
  return (
    <>
      <input
        {...inputProps}
        {...draft}
        onChange={(event) => {
          setError("");
          draft.onChange(event);
        }}
        placeholder="key"
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? errorId : undefined}
      />
      {error && (
        <span id={errorId} role="alert" className="text-ui-meta text-danger">
          {error}
        </span>
      )}
    </>
  );
}

const trimItem = (item: string) => item.trim();
const extensionItem = (item: string) =>
  item.trim().toLowerCase().replace(/^\./, "");

// --- Extra named inputs (profile-level) ---
//
// Additional inputs beyond the primary one; each is extracted at run time and
// available for selection by each step. When text is selected, {input:key}
// resolves to the step-private staged path.

function ExtraInputsEditor({
  slots,
  onChange,
}: {
  slots: InputSlot[];
  onChange: (s: InputSlot[]) => void;
}) {
  const update = (i: number, patch: Partial<InputSlot>) =>
    onChange(slots.map((s, j) => (j === i ? { ...s, ...patch } : s)));
  const remove = (i: number) => onChange(slots.filter((_, j) => j !== i));
  const add = () =>
    onChange([
      ...slots,
      {
        key: unusedKey(
          "input",
          slots.map((slot) => slot.key),
        ),
        label: "",
        mode: "document",
        required: false,
      },
    ]);

  const inputClass =
    "py-1 px-2 border border-line-strong rounded text-xs text-ink bg-raised";

  return (
    <div>
      <label className="block text-ui-label font-medium text-ink mb-1">
        Extra inputs
      </label>
      <p className="text-ui-meta text-ink-muted mb-2 leading-relaxed">
        Additional files/folders Start review asks for. A step can select the
        extracted text, original source, or both; selected text is available as{" "}
        <code className="font-mono">{"{input:key}"}</code>. Useful for a
        response letter, rubric, or prior report alongside the main input.
      </p>
      <div className="space-y-2">
        {slots.map((s, i) => (
          <div
            key={i}
            className="flex flex-wrap items-center gap-1.5 p-2 border border-line rounded"
          >
            <KeyInput
              aria-label={`Extra input ${i + 1} key`}
              value={s.key}
              others={slots.filter((_, j) => j !== i).map((o) => o.key)}
              onCommit={(key) => update(i, { key })}
              className={`${inputClass} w-24 font-mono`}
            />
            <input
              aria-label={`Extra input ${i + 1} label`}
              value={s.label ?? ""}
              onChange={(e) => update(i, { label: e.target.value })}
              placeholder="label"
              className={`${inputClass} flex-1 min-w-[6rem]`}
            />
            <Select
              size="sm"
              label={`Extra input ${i + 1} mode`}
              value={s.mode ?? "document"}
              onChange={(mode) => update(i, { mode })}
              options={[
                { value: "document", label: "document" },
                { value: "folder", label: "folder" },
              ]}
            />
            <Checkbox
              label="Required"
              aria-label={`Require extra input ${s.label || s.key || i + 1}`}
              checked={!!s.required}
              onChange={(checked) => update(i, { required: checked })}
            />
            <CommaListInput
              aria-label={`Allowed extensions for ${s.label || s.key || i + 1}`}
              values={s.extensions ?? []}
              parse={extensionItem}
              onCommit={(extensions) => update(i, { extensions })}
              placeholder="extensions: pdf, docx"
              className={`${inputClass} min-w-[10rem] flex-1`}
            />
            <input
              type="number"
              min={0}
              aria-label={`Maximum bytes for ${s.label || s.key || i + 1}`}
              value={s.max_bytes || ""}
              onChange={(e) =>
                update(i, { max_bytes: Number(e.target.value) || 0 })
              }
              placeholder="max bytes"
              className={`${inputClass} w-28`}
            />
            <Select
              size="sm"
              label={`Sensitivity for ${s.label || s.key || i + 1}`}
              value={s.sensitivity ?? ""}
              onChange={(sensitivity) =>
                update(i, {
                  sensitivity: sensitivity as InputSlot["sensitivity"],
                })
              }
              options={[
                { value: "", label: "internal" },
                { value: "public", label: "public" },
                { value: "confidential", label: "confidential" },
                { value: "secret", label: "secret" },
              ]}
            />
            <IconButton
              type="button"
              onClick={() => remove(i)}
              label={`Remove extra input ${s.label || s.key || i + 1}`}
            >
              <Icon name="close" className="h-4 w-4" />
            </IconButton>
          </div>
        ))}
      </div>
      <Button size="sm" onClick={add} className="mt-2">
        <Icon name="plus" className="h-3.5 w-3.5" />
        Add input
      </Button>
    </div>
  );
}

// --- Run-time variables (profile-level) ---
//
// Declared variables turn a profile into a template: the Run action prompts for
// values, and steps reference them as {var:key}.

function VariablesEditor({
  variables,
  onChange,
}: {
  variables: VarSpec[];
  onChange: (v: VarSpec[]) => void;
}) {
  const update = (i: number, patch: Partial<VarSpec>) =>
    onChange(variables.map((v, j) => (j === i ? { ...v, ...patch } : v)));
  const remove = (i: number) => onChange(variables.filter((_, j) => j !== i));
  const add = () =>
    onChange([
      ...variables,
      {
        key: unusedKey(
          "var",
          variables.map((variable) => variable.key),
        ),
        label: "",
        kind: "text",
        default: "",
      },
    ]);

  const inputClass =
    "py-1 px-2 border border-line-strong rounded text-xs text-ink bg-raised";

  return (
    <div>
      <label className="text-sm font-medium text-ink">Variables</label>
      <p className="text-xs text-ink-muted mt-0.5 mb-2">
        Values Start review asks for, substituted into prompts as{" "}
        <code className="font-mono">{"{var:key}"}</code>.
      </p>
      <div className="space-y-2">
        {variables.map((v, i) => (
          <div
            key={i}
            className="flex flex-wrap items-center gap-1.5 p-2 border border-line rounded"
          >
            <KeyInput
              aria-label={`Variable ${i + 1} key`}
              value={v.key}
              others={variables.filter((_, j) => j !== i).map((o) => o.key)}
              onCommit={(key) => update(i, { key })}
              className={`${inputClass} w-24 font-mono`}
            />
            <input
              aria-label={`Variable ${i + 1} label`}
              value={v.label ?? ""}
              onChange={(e) => update(i, { label: e.target.value })}
              placeholder="label"
              className={`${inputClass} flex-1 min-w-[6rem]`}
            />
            <Select
              size="sm"
              label={`Variable ${i + 1} type`}
              value={v.kind ?? "text"}
              onChange={(kind) => update(i, { kind })}
              options={[
                { value: "text", label: "text" },
                { value: "choice", label: "choice" },
                { value: "file", label: "file" },
              ]}
            />
            <input
              aria-label={`Variable ${i + 1} default`}
              value={v.default ?? ""}
              onChange={(e) => update(i, { default: e.target.value })}
              placeholder="default"
              className={`${inputClass} w-24`}
            />
            <Checkbox
              label="Required"
              checked={!!v.required}
              onChange={(checked) => update(i, { required: checked })}
            />
            <Checkbox
              label="Secret"
              checked={!!v.secret}
              disabled={v.kind === "file"}
              onChange={(checked) => update(i, { secret: checked })}
            />
            <IconButton
              type="button"
              onClick={() => remove(i)}
              label={`Remove variable ${v.label || v.key || i + 1}`}
            >
              <Icon name="close" className="h-4 w-4" />
            </IconButton>
            {v.kind === "choice" && (
              <CommaListInput
                aria-label={`Variable ${v.label || v.key || i + 1} choices`}
                values={v.choices ?? []}
                parse={trimItem}
                onCommit={(choices) => update(i, { choices })}
                placeholder="choices, comma-separated"
                className={`${inputClass} w-full`}
              />
            )}
            <div className="grid w-full grid-cols-[6rem_6rem_1fr] gap-1.5">
              <input
                type="number"
                min={0}
                aria-label={`Minimum length for ${v.label || v.key || i + 1}`}
                value={v.validation?.min_length ?? ""}
                onChange={(e) =>
                  update(i, {
                    validation: {
                      ...v.validation,
                      min_length:
                        e.target.value === ""
                          ? undefined
                          : Number(e.target.value),
                    },
                  })
                }
                placeholder="min length"
                className={inputClass}
              />
              <input
                type="number"
                min={0}
                aria-label={`Maximum length for ${v.label || v.key || i + 1}`}
                value={v.validation?.max_length ?? ""}
                onChange={(e) =>
                  update(i, {
                    validation: {
                      ...v.validation,
                      max_length:
                        e.target.value === ""
                          ? undefined
                          : Number(e.target.value),
                    },
                  })
                }
                placeholder="max length"
                className={inputClass}
              />
              <input
                aria-label={`Validation pattern for ${v.label || v.key || i + 1}`}
                value={v.validation?.pattern ?? ""}
                onChange={(e) =>
                  update(i, {
                    validation: { ...v.validation, pattern: e.target.value },
                  })
                }
                placeholder="optional regular expression"
                className={`${inputClass} font-mono`}
              />
            </div>
          </div>
        ))}
      </div>
      <Button size="sm" onClick={add} className="mt-2">
        <Icon name="plus" className="h-3.5 w-3.5" />
        Add variable
      </Button>
    </div>
  );
}

// --- Artifact access and advanced execution rules ---

export const MemoizedCalibrateSection = memo(CalibrateSection);
export const MemoizedExtraInputsEditor = memo(ExtraInputsEditor);
export const MemoizedVariablesEditor = memo(VariablesEditor);
