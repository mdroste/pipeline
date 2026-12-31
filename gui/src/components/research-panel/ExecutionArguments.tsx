import { useState } from "react";
import { readArgvText } from "../../lib/argvText";
import { Button, Fold, TextField } from "../../ui";

/** Each field is one argument; spaces and Windows paths need no shell quoting. */
export default function ExecutionArguments({
  value,
  onChange,
}: {
  value: string;
  onChange: (value: string) => void;
}) {
  const args = readArgvText(value);
  // Text that is not a list has no fields to edit, so it opens as JSON, and
  // stays open while it is being corrected.
  const [asJson, setAsJson] = useState(false);
  const set = (index: number, value: string) =>
    onChange(
      JSON.stringify((args ?? []).map((arg, i) => (i === index ? value : arg))),
    );
  return (
    <div className="space-y-2">
      {args?.map((arg, index) => (
        <div className="flex items-end gap-2" key={index}>
          <TextField
            label={index === 0 ? "Program" : `Argument ${index}`}
            className="min-w-0 flex-1"
            value={arg}
            spellCheck={false}
            onChange={(event) => set(index, event.target.value)}
          />
          {index > 0 && (
            <Button
              aria-label={`Remove argument ${index}`}
              onClick={() =>
                onChange(JSON.stringify(args.filter((_, i) => i !== index)))
              }
            >
              Remove
            </Button>
          )}
        </div>
      ))}
      {args && (
        <Button onClick={() => onChange(JSON.stringify([...args, ""]))}>
          Add argument
        </Button>
      )}
      <Fold title="Edit as JSON" open={asJson || !args} onToggle={setAsJson}>
        <TextField
          multiline
          label="Arguments as JSON"
          hideLabel
          value={value}
          onChange={(event) => onChange(event.target.value)}
          rows={3}
          spellCheck={false}
        />
      </Fold>
    </div>
  );
}
