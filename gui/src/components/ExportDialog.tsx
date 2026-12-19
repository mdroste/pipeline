import type { ReactNode } from "react";
import Dialog from "../ui/Dialog";

/** The report's Export dialog frame, on the shared modal dialog. */
export default function ExportDialog({
  onClose,
  children,
}: {
  onClose: () => void;
  children: ReactNode;
}) {
  return (
    <Dialog
      open
      onClose={onClose}
      title="Export report"
      size="lg"
      closeButton
      closeLabel="Close export"
    >
      {children}
    </Dialog>
  );
}
