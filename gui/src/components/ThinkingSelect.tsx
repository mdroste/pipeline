/** The one control for how much a model thinks. Settings, New review,
 * conversations, Compare and the Workflow designer all use it, so the levels
 * have the same names and order everywhere. Each keeps its own saved choice. */
import { thinkingOptions, type ThinkingLevel } from "../lib/thinkingLevels";
import Select from "../ui/Select";
import "./WorkspaceModelPicker.css";

export interface ThinkingProps {
  /** Empty leaves the level to `unset`. */
  value: string;
  levels: readonly (string | ThinkingLevel)[];
  /** What an unset level means here; null when one has to be named. */
  unset: { label: string; description?: string } | null;
  /** False until the model's own levels are known. */
  loaded?: boolean;
  /** For a visible label's `htmlFor`. */
  id?: string;
  /** The accessible name, where a screen has several. */
  label?: string;
  disabled?: boolean;
  onChange: (value: string) => void;
}

export default function ThinkingSelect({
  id,
  value,
  levels,
  unset,
  loaded,
  label = "Thinking",
  disabled,
  size,
  className,
  onChange,
}: ThinkingProps & { size?: "sm" | "md"; className?: string }) {
  return (
    <Select
      id={id}
      label={label}
      size={size}
      className={className}
      value={value}
      disabled={disabled}
      onChange={onChange}
      options={thinkingOptions({
        value,
        levels: levels.map((item) =>
          typeof item === "string" ? { level: item } : item,
        ),
        unset,
        loaded,
      })}
    />
  );
}

/** Thinking under the model list of a menu. */
export function ThinkingRow({
  muted = false,
  ...thinking
}: ThinkingProps & {
  /** Part of a group with its own heading. */
  muted?: boolean;
}) {
  return (
    <div className="workspace-model-thinking">
      <span
        className={`text-ui-label ${muted ? "text-ink-muted" : "font-medium"}`}
      >
        Thinking
      </span>
      <ThinkingSelect {...thinking} size="sm" className="max-w-3/4" />
    </div>
  );
}
