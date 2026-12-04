import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import { memo, useId, useState } from "react";
import {
  workflowProfileClient,
  type CalibrationDraft,
} from "../../lib/workflowProfileClient";
import type { InputSlot, VarSpec } from "../../lib/workflowTypes";
import useDraftText from "../../hooks/useDraftText";
import useModalDialog from "../../hooks/useModalDialog";

function CalibrateSection({
  onAppend,
}: {
  onAppend: (stepId: string, text: string) => void;
}) {
  const [draft, setDraft] = useState<CalibrationDraft | null>(null);
  const [text, setText] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const titleId = useId();
  const descriptionId = useId();
  const textareaId = useId();
  const closeDraft = () => setDraft(null);
  const dialogRef = useModalDialog<HTMLDivElement>(closeDraft, draft !== null);

  const run = async () => {
    setLoading(true);
    setError(null);
    try {
      const d = await workflowProfileClient.calibration();
      setDraft(d);
      setText(d.addendum);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  };

  return (
    <div>
      <label className="text-sm font-medium text-gray-700 dark:text-gray-300">
        Calibrate from feedback
      </label>
      <p className="text-xs text-gray-500 dark:text-gray-400 mt-0.5 mb-2 leading-relaxed">
        Use rejected findings to draft an instruction for the synthesis step.
      </p>
      <button
        type="button"
        onClick={run}
        disabled={loading}
        className="text-ui-label px-3 py-1.5 rounded-lg border border-gray-300 dark:border-gray-600 text-gray-700 dark:text-gray-300 hover:bg-gray-50 dark:hover:bg-gray-800 disabled:opacity-50"
      >
        {loading ? "Drafting…" : "Draft from my rejected findings"}
      </button>
      {error && <p className="text-xs text-danger mt-1.5">{error}</p>}

      {draft && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/40"
          onMouseDown={(event) => {
            // Close only on a press that starts on the backdrop itself — a
            // click handler would also fire when a text-selection drag that
            // began in the textarea is released over the backdrop, discarding
            // the draft.
            if (event.target === event.currentTarget) setDraft(null);
          }}
        >
          <div
            ref={dialogRef}
            role="dialog"
            aria-modal="true"
            aria-labelledby={titleId}
            aria-describedby={descriptionId}
            tabIndex={-1}
            className="w-full max-w-lg rounded-xl bg-white dark:bg-gray-900 border border-gray-200 dark:border-gray-700 shadow-xl p-5"
          >
            <h3
              id={titleId}
              className="text-base font-semibold text-gray-900 dark:text-gray-100 mb-1"
            >
              Calibration draft
            </h3>
            <p
              id={descriptionId}
              className="text-xs text-gray-500 dark:text-gray-400 mb-3"
            >
              From {draft.rejected_count} rejected issue
              {draft.rejected_count === 1 ? "" : "s"}. Will be appended to step{" "}
              <span className="font-medium">{draft.target_label}</span>. Edit
              before applying.
            </p>
            <label htmlFor={textareaId} className="sr-only">
              Calibration instruction
            </label>
            <textarea
              id={textareaId}
              data-autofocus
              value={text}
              onChange={(e) => setText(e.target.value)}
              rows={6}
              className="w-full py-2 px-3 border border-gray-300 dark:border-gray-600 rounded-lg text-sm bg-white dark:bg-gray-800 text-gray-900 dark:text-gray-200"
            />
            <div className="flex justify-end gap-2 mt-4">
              <button
                type="button"
                onClick={() => setDraft(null)}
                className="px-4 py-2 text-sm rounded-lg border border-gray-300 dark:border-gray-600 text-gray-700 dark:text-gray-300 hover:bg-gray-50 dark:hover:bg-gray-800"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => {
                  if (text.trim()) onAppend(draft.target_step_id, text.trim());
                  setDraft(null);
                }}
                disabled={!text.trim()}
                className="ui-button ui-button--primary"
              >
                Append &amp; keep
              </button>
            </div>
            <p className="text-ui-meta text-gray-600 dark:text-gray-400 mt-2">
              Save the review design to keep this change.
            </p>
          </div>
        </div>
      )}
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
    "py-1 px-2 border border-gray-300 dark:border-gray-600 rounded text-xs text-gray-900 bg-white dark:bg-gray-800 dark:text-gray-200 focus:outline-none focus:ring-1 focus:ring-gray-400";

  return (
    <div>
      <label className="block text-ui-label font-medium text-gray-700 dark:text-gray-300 mb-1">
        Extra inputs
      </label>
      <p className="text-ui-meta text-gray-500 dark:text-gray-400 mb-2 leading-relaxed">
        Additional files/folders Start review asks for. A step can select the
        extracted text, original source, or both; selected text is available as{" "}
        <code className="font-mono">{"{input:key}"}</code>. Useful for a
        response letter, rubric, or prior report alongside the main input.
      </p>
      <div className="space-y-2">
        {slots.map((s, i) => (
          <div
            key={i}
            className="flex flex-wrap items-center gap-1.5 p-2 border border-gray-200 dark:border-gray-700 rounded"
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
            <select
              aria-label={`Extra input ${i + 1} mode`}
              value={s.mode ?? "document"}
              onChange={(e) => update(i, { mode: e.target.value })}
              className={inputClass}
            >
              <option value="document">document</option>
              <option value="folder">folder</option>
            </select>
            <label className="flex items-center gap-1 text-ui-label text-gray-500">
              <input
                type="checkbox"
                aria-label={`Require extra input ${s.label || s.key || i + 1}`}
                checked={!!s.required}
                onChange={(e) => update(i, { required: e.target.checked })}
              />
              required
            </label>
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
            <select
              aria-label={`Sensitivity for ${s.label || s.key || i + 1}`}
              value={s.sensitivity ?? ""}
              onChange={(e) =>
                update(i, {
                  sensitivity: e.target.value as InputSlot["sensitivity"],
                })
              }
              className={inputClass}
            >
              <option value="">internal</option>
              <option value="public">public</option>
              <option value="confidential">confidential</option>
              <option value="secret">secret</option>
            </select>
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
      <button
        type="button"
        onClick={add}
        className="mt-2 text-ui-label text-gray-600 dark:text-gray-300 hover:text-gray-900 dark:hover:text-gray-100 border border-dashed border-gray-300 dark:border-gray-600 rounded px-2 py-1"
      >
        + Add input
      </button>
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
    "py-1 px-2 border border-gray-300 dark:border-gray-600 rounded text-xs text-gray-900 bg-white dark:bg-gray-800 dark:text-gray-200 focus:outline-none focus:ring-1 focus:ring-gray-400";

  return (
    <div>
      <label className="text-sm font-medium text-gray-700 dark:text-gray-300">
        Variables
      </label>
      <p className="text-xs text-gray-500 dark:text-gray-400 mt-0.5 mb-2">
        Values Start review asks for, substituted into prompts as{" "}
        <code className="font-mono">{"{var:key}"}</code>.
      </p>
      <div className="space-y-2">
        {variables.map((v, i) => (
          <div
            key={i}
            className="flex flex-wrap items-center gap-1.5 p-2 border border-gray-200 dark:border-gray-700 rounded"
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
            <select
              aria-label={`Variable ${i + 1} type`}
              value={v.kind ?? "text"}
              onChange={(e) => update(i, { kind: e.target.value })}
              className={inputClass}
            >
              <option value="text">text</option>
              <option value="choice">choice</option>
              <option value="file">file</option>
            </select>
            <input
              aria-label={`Variable ${i + 1} default`}
              value={v.default ?? ""}
              onChange={(e) => update(i, { default: e.target.value })}
              placeholder="default"
              className={`${inputClass} w-24`}
            />
            <label className="flex items-center gap-1 text-ui-label text-gray-500">
              <input
                type="checkbox"
                checked={!!v.required}
                onChange={(e) => update(i, { required: e.target.checked })}
              />
              required
            </label>
            <label className="flex items-center gap-1 text-ui-label text-gray-500">
              <input
                type="checkbox"
                checked={!!v.secret}
                disabled={v.kind === "file"}
                onChange={(e) => update(i, { secret: e.target.checked })}
              />
              secret
            </label>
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
      <button
        type="button"
        onClick={add}
        className="mt-2 text-ui-label text-gray-600 dark:text-gray-300 hover:text-gray-900 dark:hover:text-gray-100 border border-dashed border-gray-300 dark:border-gray-600 rounded px-2 py-1"
      >
        + Add variable
      </button>
    </div>
  );
}

// --- Artifact access and advanced execution rules ---

export const MemoizedCalibrateSection = memo(CalibrateSection);
export const MemoizedExtraInputsEditor = memo(ExtraInputsEditor);
export const MemoizedVariablesEditor = memo(VariablesEditor);
