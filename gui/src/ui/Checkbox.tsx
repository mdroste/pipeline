import {
  useEffect,
  useRef,
  type ChangeEvent,
  type InputHTMLAttributes,
  type ReactNode,
  type Ref,
} from "react";
import ChoiceRow from "./ChoiceRow";

/**
 * The one checkbox: a native box in the app's neutral action color, its
 * label, and an optional description. Use it to pick items or to agree to
 * one condition in a form. A setting that takes effect at once is a Switch.
 * `indeterminate` shows a mixed state, such as "some rows selected".
 */
export default function Checkbox({
  label,
  description,
  hideLabel,
  indeterminate = false,
  onChange,
  id,
  className,
  ref,
  ...rest
}: Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "type" | "onChange" | "children"
> & {
  label: ReactNode;
  description?: ReactNode;
  /** Keep the label for screen readers only, as in a table's row checkbox. */
  hideLabel?: boolean;
  indeterminate?: boolean;
  onChange?: (checked: boolean, event: ChangeEvent<HTMLInputElement>) => void;
  ref?: Ref<HTMLInputElement>;
}) {
  const box = useRef<HTMLInputElement | null>(null);
  useEffect(() => {
    if (box.current) box.current.indeterminate = indeterminate;
  }, [indeterminate]);
  return (
    <ChoiceRow
      id={id}
      label={label}
      description={description}
      hideLabel={hideLabel}
      className={className}
      control={({ id: controlId, describedBy }) => (
        <input
          {...rest}
          ref={(node) => {
            box.current = node;
            if (typeof ref === "function") ref(node);
            else if (ref) ref.current = node;
          }}
          id={controlId}
          type="checkbox"
          aria-describedby={
            [describedBy, rest["aria-describedby"]].filter(Boolean).join(" ") ||
            undefined
          }
          aria-checked={indeterminate ? "mixed" : undefined}
          onChange={(event) => onChange?.(event.target.checked, event)}
          className="ui-check-input"
        />
      )}
    />
  );
}
