import Button from "../ui/Button";

/** Plain text only: the note is author input, not generated report markup. */
export default function AuthorNoteSummary({
  note,
  batchCount = 1,
  onEdit,
}: {
  note?: string | null;
  batchCount?: number;
  onEdit?: () => void;
}) {
  if (!note) return null;
  return (
    <section
      aria-label="Additional instructions"
      className="rounded-ui-md border border-line bg-sunken p-4"
    >
      <div className="flex items-center justify-between gap-3">
        <h2 className="text-sm font-medium text-ink">
          Additional instructions
        </h2>
        {onEdit && (
          <Button size="sm" variant="link" onClick={onEdit}>
            Edit
          </Button>
        )}
      </div>
      <p className="mt-3 whitespace-pre-wrap break-words text-sm leading-6 text-ink">
        {note}
      </p>
      <p className="mt-3 text-xs leading-5 text-ink-muted">
        {batchCount > 1
          ? `Shared with every review agent for all ${batchCount} documents.`
          : "Sent to every reviewer."}
      </p>
    </section>
  );
}
