import type { ChangeEvent, InputHTMLAttributes, ReactNode, Ref } from "react";
import ChoiceRow from "./ChoiceRow";

/**
 * One native radio button with its label and optional description. Use a
 * set of them, sharing `name`, inside a <fieldset> with a <legend> when each
 * choice needs a sentence of explanation. Short choices without descriptions
 * are a SegmentedControl; a long list is a Select.
 */
export default function Radio<T extends string = string>({
  label,
  description,
  hideLabel,
  value,
  onChange,
  id,
  className,
  ref,
  ...rest
}: Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "type" | "value" | "onChange" | "children"
> & {
  label: ReactNode;
  description?: ReactNode;
  hideLabel?: boolean;
  value: T;
  /** Called with this radio's value when the researcher chooses it. */
  onChange?: (value: T, event: ChangeEvent<HTMLInputElement>) => void;
  ref?: Ref<HTMLInputElement>;
}) {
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
          ref={ref}
          id={controlId}
          type="radio"
          value={value}
          aria-describedby={
            [describedBy, rest["aria-describedby"]].filter(Boolean).join(" ") ||
            undefined
          }
          onChange={(event) => {
            if (event.target.checked) onChange?.(value, event);
          }}
          className="ui-check-input"
        />
      )}
    />
  );
}
