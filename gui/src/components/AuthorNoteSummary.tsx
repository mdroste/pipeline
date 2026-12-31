import Button from "../ui/Button";
import SectionHeading from "../ui/SectionHeading";
import Well from "../ui/Well";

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
    <section aria-label="Additional instructions">
      <SectionHeading
        level={3}
        action={
          onEdit && (
            <Button size="sm" variant="link" onClick={onEdit}>
              Edit
            </Button>
          )
        }
      >
        Additional instructions
      </SectionHeading>
      <Well className="mt-2">
        <p className="text-ui-label leading-5 break-words whitespace-pre-wrap text-ink">
          {note}
        </p>
      </Well>
      <p className="mt-1 text-ui-meta text-ink-muted">
        {batchCount > 1
          ? `Sent to every reviewer, for all ${batchCount} documents.`
          : "Sent to every reviewer."}
      </p>
    </section>
  );
}
