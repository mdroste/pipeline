import { confirmDialog } from "./DialogService";

/**
 * The one question before unsaved edits are lost, wherever they are. `what`
 * names them, as in "this workflow" or "your notes on this report". Pass a
 * note only for something the researcher could not guess, such as text that
 * can't be read back from its file.
 */
export function confirmDiscard(what: string, note?: string): Promise<boolean> {
  return confirmDialog(
    `Your changes to ${what} haven’t been saved.${note ? ` ${note}` : ""}`,
    {
      title: "Discard unsaved changes?",
      confirmLabel: "Discard changes",
      cancelLabel: "Keep editing",
      destructive: true,
    },
  );
}
