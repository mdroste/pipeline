import { useId } from "react";
import { muted } from "../ui/classes";
import Notice from "../ui/Notice";
import Radio from "../ui/Radio";

export type AssistantAccess = "inspect" | "edit";

export const isAssistantAccess = (value: unknown): value is AssistantAccess =>
  value === "inspect" || value === "edit";

const choices: Array<[AssistantAccess, string, string]> = [
  [
    "inspect",
    "Read only",
    "Assistants read files in this folder and explain what they find.",
  ],
  ["edit", "Allow edits", "Assistants can create and change files here."],
];

/**
 * The project's default access for assistant conversations. A conversation
 * can still choose differently with Access below its message box.
 */
export default function AssistantAccessChoice({
  value,
  onChange,
  disabled = false,
  hint,
}: {
  value: AssistantAccess;
  onChange: (value: AssistantAccess) => void;
  disabled?: boolean;
  hint?: string;
}) {
  const group = useId();
  return (
    <fieldset className="space-y-1.5 text-xs" disabled={disabled}>
      <legend className="mb-1">Assistant access</legend>
      {choices.map(([id, label, description]) => (
        <Radio<AssistantAccess>
          key={id}
          name={group}
          value={id}
          checked={value === id}
          onChange={onChange}
          label={label}
          description={description}
        />
      ))}
      {value === "edit" && (
        <Notice role="note" tone="warning">
          Back up this folder before allowing edits.
        </Notice>
      )}
      {hint && <p className={muted}>{hint}</p>}
    </fieldset>
  );
}
