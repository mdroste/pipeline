import type { AfterFailure } from "../../lib/taskTypes";
import SelectField from "./SelectField";

/** What a schedule does when one of its runs needs you. */
export default function AfterFailureField({
  value,
  onChange,
}: {
  value: AfterFailure;
  onChange: (value: AfterFailure) => void;
}) {
  return (
    <SelectField<AfterFailure>
      label="If a run fails"
      value={value}
      onChange={onChange}
      options={[
        { value: "wait", label: "Wait for me" },
        { value: "continue", label: "Start the next run anyway" },
      ]}
    />
  );
}
