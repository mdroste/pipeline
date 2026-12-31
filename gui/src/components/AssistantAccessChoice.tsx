import { useId } from "react";
import {
  FILE_CHANGES_ALLOWED,
  FILE_CHANGES_CHOICES,
  READ_ONLY_MEANING,
  type AccessMode,
} from "../lib/assistantAccess";
import { muted } from "../ui/classes";
import Notice from "../ui/Notice";
import Radio from "../ui/Radio";

export type AssistantAccess = AccessMode;

export const isAssistantAccess = (value: unknown): value is AssistantAccess =>
  value === "inspect" || value === "edit";

const descriptions: Record<AssistantAccess, string> = {
  inspect: READ_ONLY_MEANING,
  edit: "Assistants can create and change files here.",
};

/**
 * Whether assistants may change a project's files, for its conversations. A
 * conversation can still choose a level of its own with Access below its
 * message box.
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
    <fieldset className="space-y-1.5 text-ui-meta" disabled={disabled}>
      <legend className="mb-1">{FILE_CHANGES_ALLOWED}</legend>
      {FILE_CHANGES_CHOICES.map((choice) => (
        <Radio<AssistantAccess>
          key={choice.value}
          name={group}
          value={choice.value}
          checked={value === choice.value}
          onChange={onChange}
          label={choice.label}
          description={descriptions[choice.value]}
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
