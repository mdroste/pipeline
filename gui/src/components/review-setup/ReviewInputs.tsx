import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { inputSlotExtensions } from "../../lib/workflowPlaceholders";
import type { InputSlot } from "../../lib/workflowTypes";
import Button from "../../ui/Button";
import Field from "../../ui/Field";
import Notice from "../../ui/Notice";
import { couldnt } from "../../lib/workbenchError";
export default function ReviewInputs({
  inputSlots,
  inputs,
  setInput,
  disabled = false,
}: {
  inputSlots: InputSlot[];
  inputs: Record<string, string>;
  setInput: (key: string, value: string) => void;
  disabled?: boolean;
}) {
  const [pickerError, setPickerError] = useState<string | null>(null);
  const pickInput = async (slot: InputSlot) => {
    setPickerError(null);
    try {
      const path = await open({
        multiple: false,
        directory: slot.mode === "folder",
        ...(slot.mode === "folder"
          ? {}
          : {
              filters: [
                {
                  name: slot.label || "Input",
                  extensions: inputSlotExtensions(slot),
                },
              ],
            }),
      });
      if (typeof path === "string") setInput(slot.key, path);
    } catch (error) {
      setPickerError(
        couldnt(
          `open the ${slot.mode === "folder" ? "folder" : "file"} picker for “${
            slot.label || slot.key
          }”`,
          error,
        ),
      );
    }
  };

  return (
    <fieldset disabled={disabled} className="min-w-0 space-y-3">
      {inputSlots.map((s) => (
        <Field
          key={s.key}
          label={
            <>
              {s.label || s.key}
              {s.required && <span className="text-danger"> *</span>}
              {s.mode === "folder" && (
                <span className="text-ink-muted"> (folder)</span>
              )}
            </>
          }
        >
          {(field) => (
            <div className="flex gap-2">
              <input
                id={field.id}
                aria-required={s.required || undefined}
                value={inputs[s.key] ?? ""}
                onChange={(e) => setInput(s.key, e.target.value)}
                placeholder={
                  s.mode === "folder" ? "path to a folder" : "path to a file"
                }
                className="ui-input min-w-0 flex-1"
              />
              <Button onClick={() => pickInput(s)}>Browse…</Button>
            </div>
          )}
        </Field>
      ))}
      {pickerError && (
        <Notice variant="inline" tone="error" role="alert">
          {pickerError}
        </Notice>
      )}
    </fieldset>
  );
}
