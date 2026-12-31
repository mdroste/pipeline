import Button from "../ui/Button";
import Notice from "../ui/Notice";

/** Where one save stands. */
export interface SaveState {
  dirty?: boolean;
  pending?: boolean;
  error?: string | null;
  saved?: boolean;
}

/**
 * How a save went, beside the control it belongs to: unsaved changes, saving,
 * saved, or why it failed with Retry. This only draws. Settings and a project's
 * settings each own what they save and when.
 */
export default function SaveFeedback({
  dirty,
  pending,
  error,
  saved,
  retry,
}: SaveState & { retry?: () => void }) {
  if (error)
    return (
      <Notice
        variant="inline"
        tone="error"
        role="alert"
        className="mt-2"
        action={
          retry && (
            <Button size="sm" onClick={retry}>
              Retry
            </Button>
          )
        }
      >
        {error}
      </Notice>
    );
  if (!dirty && !pending && !saved) return null;
  return (
    <p role="status" className="mt-2 text-ui-meta text-ink-muted">
      {pending ? "Saving…" : dirty ? "Unsaved changes" : "Saved"}
    </p>
  );
}
