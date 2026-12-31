import { useEffect, useId, useState } from "react";
import { useSettingsOperation } from "./SaveState";
import Notice from "../../ui/Notice";

/** What the error adds about decimals, for each step in use. */
const STEP_NOTE: Record<number, string> = {
  1: " without decimals",
  0.1: " with at most one decimal place",
};

/** Keep incomplete input local. Only a committed, valid number reaches autosave. */
export default function ValidatedNumber({
  value,
  onChange,
  label,
  min = 0,
  max = Number.MAX_SAFE_INTEGER,
  step = 1,
}: {
  value: number;
  onChange: (value: number) => void;
  label: string;
  min?: number;
  max?: number;
  step?: number;
}) {
  const [draft, setDraft] = useState(String(value));
  const [error, setError] = useState("");
  const errorId = useId();
  useEffect(() => {
    setDraft(String(value));
  }, [value]);
  useSettingsOperation({ dirty: draft !== String(value) });
  const commit = () => {
    if (draft === String(value)) return;
    const number = Number(draft);
    if (
      !draft.trim() ||
      !Number.isFinite(number) ||
      number < min ||
      number > max ||
      Math.abs((number - min) / step - Math.round((number - min) / step)) > 1e-7
    ) {
      setError(`Enter a number from ${min} to ${max}${STEP_NOTE[step] ?? ""}.`);
      return;
    }
    setError("");
    setDraft(String(number));
    onChange(number);
  };
  return (
    <div>
      <input
        aria-label={label}
        aria-invalid={Boolean(error)}
        aria-describedby={error ? errorId : undefined}
        type="number"
        min={min}
        max={max}
        step={step}
        value={draft}
        onChange={(event) => {
          setDraft(event.target.value);
          setError("");
        }}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") commit();
          if (event.key === "Escape") {
            setDraft(String(value));
            setError("");
          }
        }}
        className="ui-input w-28 max-w-full"
      />
      {error && (
        <Notice
          id={errorId}
          variant="inline"
          tone="error"
          role="alert"
          className="mt-2"
        >
          {error}
        </Notice>
      )}
    </div>
  );
}
