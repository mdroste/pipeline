/** A ui/Select in a ui/Field, as automation setup lays out every choice. The
 * label names the trigger and opens it when clicked; `id` lands on the
 * trigger, so setup can focus a blocked choice by id. */
import type { ReactNode } from "react";
import Field from "../../ui/Field";
import Select, { type SelectOption } from "../../ui/Select";

export default function SelectField<T extends string>({
  label,
  id,
  value,
  options,
  onChange,
  placeholder,
  describedBy,
  disabled,
  size,
}: {
  label: ReactNode;
  id?: string;
  value: T | "";
  options: SelectOption<T>[];
  onChange: (value: T) => void;
  placeholder?: string;
  describedBy?: string;
  disabled?: boolean;
  size?: "sm" | "md";
}) {
  return (
    <Field label={label} id={id}>
      {(field) => (
        <Select
          id={field.id}
          labelledBy={field.labelId}
          className="w-full"
          value={value}
          options={options}
          onChange={onChange}
          placeholder={placeholder}
          describedBy={describedBy}
          disabled={disabled}
          size={size}
        />
      )}
    </Field>
  );
}
