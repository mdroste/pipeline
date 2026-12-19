import Select, { type SelectOption } from "../ui/Select";
import "./FindingFilter.css";

/** A selected value can be a long report title. Keep the field name visible. */
export default function FindingFilter({
  label,
  value,
  onChange,
  options,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  options: SelectOption[];
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1 text-ui-meta text-ink-muted">
      <span>{label}</span>
      <Select
        label={`Finding ${label.toLowerCase()} filter`}
        className="w-full"
        value={value}
        onChange={onChange}
        options={options}
      />
    </div>
  );
}
