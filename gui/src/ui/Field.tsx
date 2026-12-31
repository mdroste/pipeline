import { useId, type ReactNode } from "react";

/** What a control needs to belong to its field. */
export interface FieldControl {
  id: string;
  /** For a control that takes the id of its label, such as Select. */
  labelId: string;
  /** The help and the error, for aria-describedby. */
  describedBy?: string;
  /** True while there is an error, for aria-invalid. */
  invalid?: true;
}

/**
 * The one labelled field: a label above its control, an optional line of help
 * and an optional error. A text box or text area is TextField, which is this
 * with its control. For anything else the child is a function that hands the
 * control its wiring:
 *
 *   <Field label="Paper">
 *     {(field) => (
 *       <Select id={field.id} labelledBy={field.labelId} ... />
 *     )}
 *   </Field>
 */
export default function Field({
  label,
  help,
  error,
  hideLabel,
  id,
  className = "",
  children,
}: {
  label: ReactNode;
  /** One line under the control on what to enter. */
  help?: ReactNode;
  /** What is wrong and how to fix it. */
  error?: ReactNode;
  /** Keep the label for screen readers only, as in a search box. */
  hideLabel?: boolean;
  /** The control's id, when something else has to find it. */
  id?: string;
  className?: string;
  children: (field: FieldControl) => ReactNode;
}) {
  const generated = useId();
  const controlId = id ?? generated;
  const labelId = `${controlId}-label`;
  const helpId = help ? `${controlId}-help` : undefined;
  const errorId = error ? `${controlId}-error` : undefined;
  return (
    <div className={`ui-field ${className}`}>
      <label
        id={labelId}
        htmlFor={controlId}
        className={hideLabel ? "sr-only" : "ui-field-label"}
      >
        {label}
      </label>
      {children({
        id: controlId,
        labelId,
        describedBy: [helpId, errorId].filter(Boolean).join(" ") || undefined,
        invalid: error ? true : undefined,
      })}
      {help && (
        <p id={helpId} className="ui-field-help">
          {help}
        </p>
      )}
      {error && (
        <p id={errorId} className="ui-field-error">
          {error}
        </p>
      )}
    </div>
  );
}
