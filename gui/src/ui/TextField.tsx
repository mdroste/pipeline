import type {
  InputHTMLAttributes,
  ReactNode,
  Ref,
  TextareaHTMLAttributes,
} from "react";
import Field from "./Field";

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
 * The one labeled text input or text area (`multiline`): Field around an
 * .ui-input. The help and the error describe the control, and an error marks
 * it invalid. Other props, and the ref, go to the control.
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
  return (
    <Field
      label={label}
      help={help}
      error={error}
      hideLabel={hideLabel}
      id={id}
      className={className}
    >
      {(field) => {
        const shared = {
          id: field.id,
          "aria-describedby":
            [control["aria-describedby"], field.describedBy]
              .filter(Boolean)
              .join(" ") || undefined,
          "aria-invalid": field.invalid ?? control["aria-invalid"],
          className: `ui-input ui-field-control ${inputClassName}`,
        };
        return multiline ? (
          <textarea
            {...(control as TextareaHTMLAttributes<HTMLTextAreaElement>)}
            {...shared}
          />
        ) : (
          <input
            {...(control as InputHTMLAttributes<HTMLInputElement>)}
            {...shared}
          />
        );
      }}
    </Field>
  );
}
