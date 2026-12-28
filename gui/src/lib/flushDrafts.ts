// Native exit does not reliably unload the webview. Editors synchronously
// retain their current drafts here before quit or an update can destroy it.
import { retainReportDrafts } from "./reportDraftRecovery";
import { retainFileDrafts } from "./sharedFileDrafts";

export const DRAFT_FLUSH_EVENT = "pipeline:flush-drafts";

export function flushDrafts() {
  const retained = window.dispatchEvent(
    new Event(DRAFT_FLUSH_EVENT, { cancelable: true }),
  );
  // A wording field may just have handed the report its last paragraph.
  const files = retainFileDrafts();
  if (!retainReportDrafts() || !retained || files.length)
    throw new Error(
      "Drafts could not be retained. Save your files before closing Pipeline." +
        (files.length
          ? ` Unsaved files include ${files.slice(0, 3).join(", ")}.`
          : ""),
    );
}
