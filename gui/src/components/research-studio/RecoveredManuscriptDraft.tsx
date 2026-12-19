import Button from "../../ui/Button";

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
    <details className="p-3 text-sm">
      <summary>Recover an earlier manuscript draft</summary>
      <p>
        Two older editors retained different text. The shared draft is open;
        this earlier copy is preserved below.
      </p>
      <textarea
        aria-label="Earlier manuscript draft"
        className="ui-input w-full"
        readOnly
        value={text}
      />
      <div className="mt-2 flex flex-wrap gap-2">
        <Button onClick={onUse}>Use this text as the shared draft</Button>
        <Button onClick={onKeep}>Keep the shared draft</Button>
      </div>
    </details>
  );
}
