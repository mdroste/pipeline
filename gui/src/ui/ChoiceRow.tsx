import { useId, type ReactNode } from "react";

/** Layout shared by ui/Checkbox and ui/Radio: the native control, then its
 * label and an optional description that the control names as its own. The
 * description sits outside the label, so it never joins the accessible name. */
export default function ChoiceRow({
  id,
  label,
  description,
  hideLabel = false,
  className = "",
  control,
}: {
  id?: string;
  label: ReactNode;
  description?: ReactNode;
  hideLabel?: boolean;
  className?: string;
  control: (ids: { id: string; describedBy?: string }) => ReactNode;
}) {
  const generated = useId();
  const controlId = id ?? generated;
  const descriptionId = description ? `${controlId}-description` : undefined;
  return (
    <div className={`ui-check ${className}`}>
      {control({ id: controlId, describedBy: descriptionId })}
      <span className={hideLabel ? "sr-only" : "ui-choice-copy"}>
        <label htmlFor={controlId} className="ui-choice-label">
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
