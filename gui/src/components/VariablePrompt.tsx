import { useId, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import ReviewInputs from "./review-setup/ReviewInputs";
import type { VarSpec, InputSlot } from "../lib/workflowTypes";
import Button from "../ui/Button";
import Dialog from "../ui/Dialog";
import Notice from "../ui/Notice";
import Select from "../ui/Select";
import ReportIssueLink from "./ReportIssueLink";
import { workbenchErrorMessage } from "../lib/workbenchError";

interface Props {
  variables: VarSpec[];
  inputSlots?: InputSlot[];
  /** Values submitted before, restored when a refused launch reopens them. */
  initialValues?: Record<string, string>;
  initialInputs?: Record<string, string>;
  /** Why the last launch with these options failed. */
  error?: string | null;
  onSubmit: (
    values: Record<string, string>,
    inputs: Record<string, string>,
  ) => void;
  onCancel: () => void;
}

const characters = (count: number) =>
  `${count} character${count === 1 ? "" : "s"}`;

/** The backend's rules for a variable value, checked here so a value is
 *  corrected in the dialog instead of failing the launch. The backend stays
 *  authoritative: a pattern this browser cannot read is left to it. */
function variableError(variable: VarSpec, value: string): string | null {
  if (!value) return null;
  const { min_length, max_length, pattern } = variable.validation ?? {};
  const length = Array.from(value).length;
  if (min_length != null && length < min_length)
    return `Enter at least ${characters(min_length)}.`;
  if (max_length != null && length > max_length)
    return `Enter no more than ${characters(max_length)}.`;
  if (pattern) {
    let expression: RegExp | null = null;
    try {
      expression = new RegExp(pattern, "u");
    } catch {
      expression = null;
    }
    if (expression && !expression.test(value))
      return "This value does not match the format the review requires.";
  }
  return null;
}

const isChoice = (variable: VarSpec) =>
  variable.kind === "choice" && !!variable.choices?.length;

// A choice list shows only its options, so a value outside them (including
// no default) starts unselected rather than silently showing the first one.
function initialValue(variable: VarSpec): string {
  const value = variable.default ?? "";
  return isChoice(variable) && !variable.choices?.includes(value) ? "" : value;
}

/** Modal shown before a run when the active profile declares variables and/or
 *  extra named inputs. Variables are pre-filled with defaults and submitted as
 *  {var:key}; input slots collect file/folder paths exposed as {input:key}. */
export default function VariablePrompt({
  variables,
  inputSlots = [],
  initialValues,
  initialInputs,
  error: launchError,
  onSubmit,
  onCancel,
}: Props) {
  const idPrefix = useId();
  const [values, setValues] = useState<Record<string, string>>(() =>
    Object.fromEntries(
      variables.map((v) => [v.key, initialValues?.[v.key] ?? initialValue(v)]),
    ),
  );
  const [inputs, setInputs] = useState<Record<string, string>>(() => ({
    ...initialInputs,
  }));
  const [pickerError, setPickerError] = useState<string | null>(null);

  const set = (key: string, val: string) =>
    setValues((prev) => ({ ...prev, [key]: val }));
  const setInput = (key: string, val: string) =>
    setInputs((prev) => ({ ...prev, [key]: val }));

  const pickFile = async (variable: VarSpec) => {
    setPickerError(null);
    try {
      const path = await open({ multiple: false, directory: false });
      if (typeof path === "string") set(variable.key, path);
    } catch (error) {
      const message = workbenchErrorMessage(error);
      setPickerError(
        `Couldn't open the file picker for “${variable.label || variable.key}”: ${message}`,
      );
    }
  };

  const missingRequired =
    inputSlots.some((s) => s.required && !inputs[s.key]?.trim()) ||
    variables.some(
      (variable) => variable.required && !(values[variable.key] ?? "").trim(),
    );
  const errors = Object.fromEntries(
    variables.map((v) => [v.key, variableError(v, values[v.key] ?? "")]),
  );
  const invalid = Object.values(errors).some(Boolean);

  return (
    <Dialog
      open
      onClose={onCancel}
      title="Report options"
      description="This review asks for a few values before it starts."
      bodyClassName="space-y-3"
      footer={
        <>
          <Button
            onClick={onCancel}
            data-autofocus={
              variables.length === 0 && inputSlots.length === 0
                ? true
                : undefined
            }
          >
            Cancel
          </Button>
          <Button
            variant="primary"
            onClick={() => onSubmit(values, inputs)}
            disabled={missingRequired || invalid}
          >
            Continue
          </Button>
        </>
      }
    >
      {launchError && (
        <Notice tone="error" role="alert" className="break-words">
          {launchError}
          <ReportIssueLink />
        </Notice>
      )}
      {pickerError && (
        <Notice tone="error" role="alert">
          {pickerError}
          <ReportIssueLink />
        </Notice>
      )}
      {variables.map((v) => {
        const error = errors[v.key];
        const errorId = `${idPrefix}-variable-${v.key}-error`;
        const errorProps = {
          "aria-invalid": error ? true : undefined,
          "aria-describedby": error ? errorId : undefined,
        };
        return (
          <div key={v.key}>
            <label
              id={`${idPrefix}-variable-${v.key}-label`}
              htmlFor={`${idPrefix}-variable-${v.key}`}
              className="ui-field-label mb-1"
            >
              {v.label || v.key}
              {v.required && <span className="text-danger"> *</span>}
            </label>
            {isChoice(v) && v.choices ? (
              <Select
                id={`${idPrefix}-variable-${v.key}`}
                labelledBy={`${idPrefix}-variable-${v.key}-label`}
                describedBy={error ? errorId : undefined}
                value={
                  v.choices.includes(values[v.key] ?? "")
                    ? (values[v.key] ?? "")
                    : ""
                }
                options={v.choices.map((c) => ({ value: c, label: c }))}
                onChange={(next) => set(v.key, next)}
                className="w-full"
              />
            ) : v.kind === "file" ? (
              <div className="flex gap-2">
                <input
                  id={`${idPrefix}-variable-${v.key}`}
                  value={values[v.key] ?? ""}
                  onChange={(e) => set(v.key, e.target.value)}
                  {...errorProps}
                  placeholder="path to a file"
                  className="ui-input min-w-0 flex-1"
                />
                <Button onClick={() => pickFile(v)} className="shrink-0">
                  Browse…
                </Button>
              </div>
            ) : (
              <input
                id={`${idPrefix}-variable-${v.key}`}
                type={v.secret ? "password" : "text"}
                aria-required={v.required || undefined}
                value={values[v.key] ?? ""}
                onChange={(e) => set(v.key, e.target.value)}
                {...errorProps}
                className="ui-input w-full"
              />
            )}
            {error && (
              <p id={errorId} className="ui-field-error">
                {error}
              </p>
            )}
          </div>
        );
      })}

      {inputSlots.length > 0 && (
        <ReviewInputs
          inputSlots={inputSlots}
          inputs={inputs}
          setInput={setInput}
        />
      )}
    </Dialog>
  );
}
