import type { InputHTMLAttributes } from "react";
import useDraftText from "../hooks/useDraftText";

type Props = Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "type" | "value" | "onChange" | "min" | "max" | "step"
> & {
  value: number;
  onChange: (value: number) => void;
  min: number;
  max?: number;
  /** Counts in parts of one, such as 0.5 for half minutes. */
  step?: number;
};

/**
 * A whole-number input that keeps partial text local while typing and clamps
 * to its range on blur or Enter. Empty or unreadable text reverts. With a
 * `step` it rounds to that instead of to a whole number.
 */
export default function NumberField({
  value,
  onChange,
  min,
  max,
  step,
  className = "",
  ...rest
}: Props) {
  const draft = useDraftText(String(value), (text) => {
    const parsed = Number(text);
    if (!text.trim() || !Number.isFinite(parsed)) return;
    // toFixed drops what 3 * 0.1 leaves behind.
    const rounded = step
      ? Number((Math.round(parsed / step) * step).toFixed(6))
      : Math.round(parsed);
    const next = Math.min(max ?? Infinity, Math.max(min, rounded));
    if (next !== value) onChange(next);
  });
  return (
    <input
      {...rest}
      className={`ui-input ${className}`}
      type="number"
      min={min}
      max={max}
      step={step}
      {...draft}
    />
  );
}
