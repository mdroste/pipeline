import { memo, useRef, useState } from "react";
import {
  workflowProfileClient,
  type CalibrationDraft,
} from "../../lib/workflowProfileClient";
import type { InputSlot, VarSpec } from "../../lib/workflowTypes";
import { plural } from "../../lib/format";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import useDraftText from "../../hooks/useDraftText";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import Dialog from "../../ui/Dialog";
import Fold from "../../ui/Fold";
import IconButton from "../../ui/IconButton";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import { Icon } from "../../ui/icons";
import useShownWhenSet from "./useShownWhenSet";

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
    <div className="space-y-2">
      <SectionHeading level={4}>Calibrate from feedback</SectionHeading>
      <Button size="sm" onClick={run} disabled={loading}>
        {loading ? "Drafting…" : "Draft from my rejected findings"}
      </Button>
      {error && (
        <Notice variant="inline" tone="error" role="alert">
          {error}
        </Notice>
      )}

      <Dialog
        open={draft !== null}
        onClose={closeDraft}
        closeOnBackdrop
        title="Calibration draft"
        description={
          draft && (
            <>
              From {plural(draft.rejected_count, "rejected finding")}. Goes at
              the end of the prompt for “{draft.target_label}”.
            </>
          )
        }
        footer={
          <>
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
              Add to prompt
            </Button>
          </>
        }
      >
        <TextField
          label="Calibration instruction"
          hideLabel
          multiline
          data-autofocus
          value={text}
          onChange={(event) => setText(event.target.value)}
          rows={6}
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
  ...field
}: {
  values: string[];
  parse: (item: string) => string;
  onCommit: (values: string[]) => void;
  label: string;
  hideLabel?: boolean;
  placeholder?: string;
}) {
  const draft = useDraftText(values.join(", "), (text) =>
    onCommit(text.split(",").map(parse).filter(Boolean)),
  );
  return <TextField {...field} {...draft} />;
}

/** A number that can be left empty. It commits on blur or Enter, and only when
 *  its text changed, so a stored value is never rounded by being shown. */
function OptionalNumber({
  value,
  onCommit,
  ...field
}: {
  value: string;
  onCommit: (value: number | undefined) => void;
  label: string;
  hideLabel?: boolean;
  step?: "any";
  className?: string;
}) {
  const element = useRef<HTMLInputElement>(null);
  const draft = useDraftText(value, (text) => {
    if (element.current?.validity.badInput) return;
    if (!text.trim()) return onCommit(undefined);
    const parsed = Number(text);
    if (Number.isFinite(parsed)) onCommit(Math.max(0, parsed));
  });
  return (
    <TextField {...field} ref={element} type="number" min={0} {...draft} />
  );
}

/** `${prefix}1`, `${prefix}2`, … : the first one no other row uses. */
function unusedKey(prefix: string, keys: string[]) {
  let number = 1;
  while (keys.includes(`${prefix}${number}`)) number += 1;
  return `${prefix}${number}`;
}

/**
 * A name field that commits on blur or Enter, so a half-typed name never
 * renames anything. A blank name or one another row uses is refused.
 */
function KeyInput({
  label,
  value,
  others,
  onCommit,
}: {
  label: string;
  value: string;
  others: string[];
  onCommit: (key: string) => void;
}) {
  const [error, setError] = useState("");
  const draft = useDraftText(
    value,
    (key) => {
      if (!key) setError("Enter a name.");
      else if (others.includes(key)) setError(`“${key}” is already used.`);
      else onCommit(key);
    },
    { normalize: (text) => text.replace(/[^a-zA-Z0-9_]/g, "") },
  );
  return (
    <TextField
      label={label}
      hideLabel
      inputClassName="font-mono"
      error={error && <span role="alert">{error}</span>}
      {...draft}
      onChange={(event) => {
        setError("");
        draft.onChange(event);
      }}
    />
  );
}

const trimItem = (item: string) => item.trim();
const extensionItem = (item: string) =>
  item.trim().toLowerCase().replace(/^\./, "");
/** Sizes are stored in bytes and entered in MB, 1000 × 1000 as in Finder. */
const MB = 1_000_000;

/** The remove button that ends each row of both tables. */
function RemoveCell({
  label,
  className,
  onRemove,
}: {
  label: string;
  className: string;
  onRemove: () => void;
}) {
  return (
    <td className={`w-10 ${className}`}>
      <IconButton size="sm" onClick={onRemove} label={label}>
        <Icon name="close" />
      </IconButton>
    </td>
  );
}

// --- Extra named inputs (profile-level) ---
//
// Additional inputs beyond the primary one; each is extracted at run time and
// available for selection by each step. When text is selected, {input:name}
// resolves to the step-private staged path.

const SENSITIVITY = [
  { value: "", label: "Internal" },
  { value: "public", label: "Public" },
  { value: "confidential", label: "Confidential" },
  { value: "secret", label: "Secret" },
];

function ExtraInputRow({
  slot,
  number,
  others,
  advanced,
  onUpdate,
  onRemove,
}: {
  slot: InputSlot;
  number: number;
  others: string[];
  advanced: boolean;
  onUpdate: (patch: Partial<InputSlot>) => void;
  onRemove: () => void;
}) {
  const name = slot.label || slot.key || String(number);
  // An empty value means internal; a saved "internal" reads the same.
  const sensitivity =
    slot.sensitivity === "internal" ? "" : (slot.sensitivity ?? "");
  const showsSensitivity = useShownWhenSet(
    advanced,
    sensitivity !== "",
    slot.key,
  );
  const cell = `align-middle ${showsSensitivity ? "border-b-0" : ""}`;
  return (
    <>
      <tr>
        <td className={`w-36 ${cell}`}>
          <KeyInput
            label={`Extra input ${number} name`}
            value={slot.key}
            others={others}
            onCommit={(key) => onUpdate({ key })}
          />
        </td>
        <td className={cell}>
          <TextField
            label={`Extra input ${number} label`}
            hideLabel
            value={slot.label ?? ""}
            onChange={(event) => onUpdate({ label: event.target.value })}
          />
        </td>
        <td className={`w-32 ${cell}`}>
          <Select
            label={`Extra input ${number} kind`}
            className="w-full"
            value={slot.mode ?? "document"}
            onChange={(mode) => onUpdate({ mode })}
            options={[
              { value: "document", label: "Document" },
              { value: "folder", label: "Folder" },
            ]}
          />
        </td>
        <td className={cell}>
          <CommaListInput
            label={`File types for ${name}`}
            hideLabel
            values={slot.extensions ?? []}
            parse={extensionItem}
            onCommit={(extensions) => onUpdate({ extensions })}
            placeholder="pdf, docx"
          />
        </td>
        <td className={`w-32 ${cell}`}>
          <OptionalNumber
            label={`Largest size for ${name}, in MB`}
            hideLabel
            step="any"
            value={slot.max_bytes ? String(slot.max_bytes / MB) : ""}
            onCommit={(size) =>
              onUpdate({ max_bytes: Math.round((size ?? 0) * MB) })
            }
          />
        </td>
        <td className={`w-20 ${cell}`}>
          <Checkbox
            label={`Require extra input ${name}`}
            hideLabel
            checked={!!slot.required}
            onChange={(required) => onUpdate({ required })}
          />
        </td>
        <RemoveCell
          label={`Remove extra input ${name}`}
          className={cell}
          onRemove={onRemove}
        />
      </tr>
      {showsSensitivity && (
        <tr>
          <td colSpan={7} className="py-0">
            <Fold
              variant="row"
              title="Sensitivity"
              detail={
                SENSITIVITY.find((level) => level.value === sensitivity)?.label
              }
            >
              <Select
                size="sm"
                label={`Sensitivity for ${name}`}
                className="w-48"
                value={sensitivity}
                onChange={(next) =>
                  onUpdate({ sensitivity: next as InputSlot["sensitivity"] })
                }
                options={SENSITIVITY}
              />
            </Fold>
          </td>
        </tr>
      )}
    </>
  );
}

function ExtraInputsEditor({
  slots,
  advanced = true,
  onChange,
}: {
  slots: InputSlot[];
  /** The editor's detail level. */
  advanced?: boolean;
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

  return (
    <div className="space-y-2">
      <div className="space-y-1">
        <SectionHeading level={4}>Extra inputs</SectionHeading>
        <p className="text-ui-meta text-ink-muted">
          Each gets its own field in New review. Prompts read its text as{" "}
          <code className="font-mono">{"{input:name}"}</code>.
        </p>
      </div>
      {slots.length > 0 && (
        <div className="overflow-x-auto">
          <table className="ui-table min-w-[42rem]" aria-label="Extra inputs">
            <thead>
              <tr>
                <th scope="col">Name</th>
                <th scope="col">Label</th>
                <th scope="col">Kind</th>
                <th scope="col">File types</th>
                <th scope="col">Largest size (MB)</th>
                <th scope="col">Required</th>
                <th scope="col">
                  <span className="sr-only">Remove</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {slots.map((slot, i) => (
                <ExtraInputRow
                  key={i}
                  slot={slot}
                  number={i + 1}
                  others={slots.filter((_, j) => j !== i).map((o) => o.key)}
                  advanced={advanced}
                  onUpdate={(patch) => update(i, patch)}
                  onRemove={() => remove(i)}
                />
              ))}
            </tbody>
          </table>
        </div>
      )}
      <Button size="sm" onClick={add}>
        <Icon name="plus" />
        Add input
      </Button>
    </div>
  );
}

// --- Run-time variables (profile-level) ---
//
// Declared variables turn a profile into a template: the Run action prompts for
// values, and steps reference them as {var:name}.

/** "At least 2 characters, a pattern", or nothing when any answer is fine. */
function checksDetail(validation: VarSpec["validation"]): string {
  const { min_length: min, max_length: max, pattern } = validation ?? {};
  const parts = [
    min != null && `at least ${plural(min, "character")}`,
    max != null && `at most ${plural(max, "character")}`,
    pattern && "a pattern",
  ].filter(Boolean);
  const text = parts.join(", ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

function OptionRow({
  option,
  number,
  others,
  advanced,
  onUpdate,
  onRemove,
}: {
  option: VarSpec;
  number: number;
  others: string[];
  advanced: boolean;
  onUpdate: (patch: Partial<VarSpec>) => void;
  onRemove: () => void;
}) {
  const name = option.label || option.key || String(number);
  const checks = checksDetail(option.validation);
  const showsChecks = useShownWhenSet(advanced, checks !== "", option.key);
  const choices = option.kind === "choice";
  const cell = `align-middle ${showsChecks || choices ? "border-b-0" : ""}`;
  const validate = (patch: VarSpec["validation"]) =>
    onUpdate({ validation: { ...option.validation, ...patch } });
  return (
    <>
      <tr>
        <td className={`w-36 ${cell}`}>
          <KeyInput
            label={`Option ${number} name`}
            value={option.key}
            others={others}
            onCommit={(key) => onUpdate({ key })}
          />
        </td>
        <td className={cell}>
          <TextField
            label={`Option ${number} label`}
            hideLabel
            value={option.label ?? ""}
            onChange={(event) => onUpdate({ label: event.target.value })}
          />
        </td>
        <td className={`w-28 ${cell}`}>
          <Select
            label={`Option ${number} kind`}
            className="w-full"
            value={option.kind ?? "text"}
            onChange={(kind) => onUpdate({ kind })}
            options={[
              { value: "text", label: "Text" },
              { value: "choice", label: "Choice" },
              { value: "file", label: "File" },
            ]}
          />
        </td>
        <td className={cell}>
          <TextField
            label={`Option ${number} default`}
            hideLabel
            value={option.default ?? ""}
            onChange={(event) => onUpdate({ default: event.target.value })}
          />
        </td>
        <td className={`w-20 ${cell}`}>
          <Checkbox
            label={`Require option ${name}`}
            hideLabel
            checked={!!option.required}
            onChange={(required) => onUpdate({ required })}
          />
        </td>
        <td className={`w-20 ${cell}`}>
          <Checkbox
            label={`Keep option ${name} secret`}
            hideLabel
            checked={!!option.secret}
            disabled={option.kind === "file"}
            onChange={(secret) => onUpdate({ secret })}
          />
        </td>
        <RemoveCell
          label={`Remove option ${name}`}
          className={cell}
          onRemove={onRemove}
        />
      </tr>
      {(showsChecks || choices) && (
        <tr>
          <td colSpan={7} className="pt-0">
            {choices && (
              <CommaListInput
                label={`Choices for ${name}, separated by commas`}
                values={option.choices ?? []}
                parse={trimItem}
                onCommit={(next) => onUpdate({ choices: next })}
              />
            )}
            {showsChecks && (
              <Fold
                variant="row"
                title="Length and pattern"
                detail={checks || "Any answer"}
              >
                <div className="grid grid-cols-[8rem_8rem_1fr] gap-3">
                  <OptionalNumber
                    label="Shortest"
                    value={String(option.validation?.min_length ?? "")}
                    onCommit={(length) =>
                      validate({ min_length: length && Math.round(length) })
                    }
                  />
                  <OptionalNumber
                    label="Longest"
                    value={String(option.validation?.max_length ?? "")}
                    onCommit={(length) =>
                      validate({ max_length: length && Math.round(length) })
                    }
                  />
                  <TextField
                    label="Pattern (regular expression)"
                    inputClassName="font-mono"
                    value={option.validation?.pattern ?? ""}
                    onChange={(event) =>
                      validate({ pattern: event.target.value })
                    }
                  />
                </div>
              </Fold>
            )}
          </td>
        </tr>
      )}
    </>
  );
}

function VariablesEditor({
  variables,
  advanced = true,
  onChange,
}: {
  variables: VarSpec[];
  /** The editor's detail level. */
  advanced?: boolean;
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

  return (
    <div className="space-y-2">
      <div className="space-y-1">
        <SectionHeading level={4}>Review options</SectionHeading>
        <p className="text-ui-meta text-ink-muted">
          Asked for before a review starts. Prompts read each one as{" "}
          <code className="font-mono">{"{var:name}"}</code>.
        </p>
      </div>
      {variables.length > 0 && (
        <div className="overflow-x-auto">
          <table className="ui-table min-w-[42rem]" aria-label="Review options">
            <thead>
              <tr>
                <th scope="col">Name</th>
                <th scope="col">Label</th>
                <th scope="col">Kind</th>
                <th scope="col">Default</th>
                <th scope="col">Required</th>
                <th scope="col">Secret</th>
                <th scope="col">
                  <span className="sr-only">Remove</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {variables.map((option, i) => (
                <OptionRow
                  key={i}
                  option={option}
                  number={i + 1}
                  others={variables
                    .filter((_, j) => j !== i)
                    .map((other) => other.key)}
                  advanced={advanced}
                  onUpdate={(patch) => update(i, patch)}
                  onRemove={() => remove(i)}
                />
              ))}
            </tbody>
          </table>
        </div>
      )}
      <Button size="sm" onClick={add}>
        <Icon name="plus" />
        Add option
      </Button>
    </div>
  );
}

export const MemoizedCalibrateSection = memo(CalibrateSection);
export const MemoizedExtraInputsEditor = memo(ExtraInputsEditor);
export const MemoizedVariablesEditor = memo(VariablesEditor);
