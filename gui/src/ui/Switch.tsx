import { useId, type ReactNode } from "react";

/**
 * The one on/off control for a setting that takes effect at once, drawn with
 * the shared .ui-toggle track. Settings pages keep the row wrapper in
 * components/settings/controls.tsx (Toggle), which draws the same switch;
 * use this one everywhere else. "inline" puts the label after the switch;
 * "row" puts the label and description at the left and the switch at the
 * right, like a settings row. Choosing items or agreeing to a condition in a
 * form that is submitted later is a Checkbox instead.
 */
export default function Switch({
  label,
  description,
  checked,
  onChange,
  disabled = false,
  hideLabel = false,
  layout = "inline",
  id,
  className = "",
}: {
  label: ReactNode;
  description?: ReactNode;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  /** Keep the label for screen readers only. */
  hideLabel?: boolean;
  layout?: "inline" | "row";
  id?: string;
  className?: string;
}) {
  const generated = useId();
  const switchId = id ?? generated;
  const descriptionId = `${switchId}-description`;
  return (
    <div
      className={`ui-switch ${layout === "row" ? "ui-switch--row" : ""} ${className}`}
    >
      <button
        id={switchId}
        type="button"
        role="switch"
        aria-checked={checked}
        aria-describedby={description ? descriptionId : undefined}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className="ui-toggle"
      >
        <span aria-hidden="true" className="ui-toggle-track">
          <span className="ui-toggle-thumb" />
        </span>
      </button>
      <span className={hideLabel ? "sr-only" : "ui-choice-copy"}>
        <label htmlFor={switchId} className="ui-choice-label">
          {label}
        </label>
        {description && (
          <span id={descriptionId} className="ui-choice-description">
            {description}
          </span>
        )}
      </span>
    </div>
  );
}
