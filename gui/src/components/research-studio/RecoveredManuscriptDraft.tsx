import { Button, Fold, TextField } from "../../ui";

export default function RecoveredManuscriptDraft({
  text,
  onUse,
  onKeep,
}: {
  text: string;
  onUse: () => void;
  onKeep: () => void;
}) {
  return (
    <Fold
      variant="row"
      className="shrink-0 px-3"
      title="Recover an earlier manuscript draft"
    >
      <div className="space-y-2">
        <p>
          Two older editors kept different text. The shared draft is open. This
          is the earlier copy.
        </p>
        <TextField
          multiline
          label="Earlier manuscript draft"
          hideLabel
          rows={6}
          readOnly
          value={text}
        />
        <div className="flex flex-wrap gap-2">
          <Button onClick={onUse}>Use this text as the shared draft</Button>
          <Button onClick={onKeep}>Keep the shared draft</Button>
        </div>
      </div>
    </Fold>
  );
}
