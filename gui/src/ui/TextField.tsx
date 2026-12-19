import {
  useId,
  type InputHTMLAttributes,
  type ReactNode,
  type Ref,
  type TextareaHTMLAttributes,
} from "react";

interface FieldParts {
  label: ReactNode;
  /** One line under the control on what to enter. */
  help?: ReactNode;
  /** What is wrong and how to fix it; marks the control invalid. */
  error?: ReactNode;
  /** Keep the label for screen readers only, as in a search box. */
  hideLabel?: boolean;
  /** Classes for the wrapper; inputClassName styles the control itself. */
  className?: string;
  inputClassName?: string;
}
type Omitted = keyof FieldParts | "children";
export type TextFieldProps =
  | (FieldParts &
      Omit<InputHTMLAttributes<HTMLInputElement>, Omitted> & {
        multiline?: false;
        ref?: Ref<HTMLInputElement>;
      })
  | (FieldParts &
      Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, Omitted> & {
        multiline: true;
        ref?: Ref<HTMLTextAreaElement>;
      });

/**
 * The one labeled text input or text area (`multiline`), on .ui-input with
 * .ui-field-label, .ui-field-help and .ui-field-error. It links the help and
 * the error to the control through aria-describedby and sets aria-invalid
 * while there is an error. Other props, and the ref, go to the control.
 */
export default function TextField(props: TextFieldProps) {
  const {
    label,
    help,
    error,
    hideLabel,
    className = "",
    inputClassName = "",
    multiline,
    id,
    ...control
  } = props;
  const generated = useId();
  const controlId = id ?? generated;
  const helpId = help ? `${controlId}-help` : undefined;
  const errorId = error ? `${controlId}-error` : undefined;
  const shared = {
    id: controlId,
    "aria-describedby":
      [control["aria-describedby"], helpId, errorId]
        .filter(Boolean)
        .join(" ") || undefined,
    "aria-invalid": error ? true : control["aria-invalid"],
    className: `ui-input ui-field-control ${inputClassName}`,
  };
  return (
    <div className={`ui-field ${className}`}>
      <label
        htmlFor={controlId}
        className={hideLabel ? "sr-only" : "ui-field-label"}
      >
        {label}
      </label>
      {multiline ? (
        <textarea
          {...(control as TextareaHTMLAttributes<HTMLTextAreaElement>)}
          {...shared}
        />
      ) : (
        <input
          {...(control as InputHTMLAttributes<HTMLInputElement>)}
          {...shared}
        />
      )}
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
