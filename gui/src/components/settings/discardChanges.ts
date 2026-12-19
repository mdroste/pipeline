import { confirmDialog } from "../DialogService";

/**
 * The one question before unsaved settings are lost, whether the researcher
 * leaves Settings or moves to another section of it.
 */
export function confirmDiscardSettings(): Promise<boolean> {
  return confirmDialog(
    "Some settings changes haven’t been saved. If you leave now, they’re lost.",
    {
      title: "Discard unsaved changes?",
      confirmLabel: "Discard changes",
      cancelLabel: "Keep editing",
      destructive: true,
    },
  );
}
