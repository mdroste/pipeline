// Both edit readers keep a conflicting draft open until the author chooses
// to retry it or explicitly returns to the saved decisions.
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import { confirmDialog } from "../DialogService";
import type useFindingNotes from "../report-workspace/useFindingNotes";

export default function DecisionNotice({
  notes,
}: {
  notes: ReturnType<typeof useFindingNotes>;
}) {
  const { error } = notes;
  if (!error) return null;
  const reload = async () => {
    if (
      (await confirmDialog(
        "Your unsaved decisions and wording on this report will be lost.",
        {
          title: "Discard unsaved decisions?",
          confirmLabel: "Discard and reload",
          destructive: true,
        },
      )) &&
      notes.isCurrent()
    )
      notes.discardAndReload();
  };
  return (
    <Notice
      tone="error"
      role="alert"
      className="mb-4"
      title={
        error.operation === "load"
          ? "Couldn't load your decisions."
          : "Couldn't save your decisions."
      }
      action={
        <>
          <Button size="sm" onClick={notes.retry}>
            Retry
          </Button>
          {error.operation === "save" && (
            <Button size="sm" variant="quiet" onClick={reload}>
              Reload saved decisions
            </Button>
          )}
        </>
      }
    >
      {error.message}
    </Notice>
  );
}
