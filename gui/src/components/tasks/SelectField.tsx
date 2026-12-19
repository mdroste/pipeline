/** A ui/Select with its visible label above it, as automation setup lays out
 * every field. The label names the trigger through aria-labelledby and
 * opens it when clicked; `id` lands on the trigger, so setup can focus a
 * blocked choice by id. */
import { useId, type ReactNode } from "react";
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
  className = "task-field",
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
  className?: string;
}) {
  const ownId = useId();
  const triggerId = id ?? `${ownId}-select`;
  const labelId = `${triggerId}-label`;
  return (
    <div className={className}>
      <label id={labelId} htmlFor={triggerId}>
        {label}
      </label>
      <Select
        id={triggerId}
        labelledBy={labelId}
        value={value}
        options={options}
        onChange={onChange}
        placeholder={placeholder}
        describedBy={describedBy}
        disabled={disabled}
        size={size}
      />
    </div>
  );
}
