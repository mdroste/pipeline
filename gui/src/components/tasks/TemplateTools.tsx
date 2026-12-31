/** Saved templates and the automation's definition, at the end of setup. */
import { useRef } from "react";
import { taskClient } from "../../lib/taskClient";
import type { Chain } from "../../lib/taskTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";

const MAX_IMPORT_BYTES = 262144;

export interface SavedTemplate {
  id: string;
  chain: Chain;
}

export default function TemplateTools({
  chain,
  saveDisabled,
  onSave,
  onImport,
  onImportProblem,
  onNotice,
  onError,
}: {
  chain: Chain;
  saveDisabled: boolean;
  onSave: () => void;
  onImport: (chain: Chain) => void;
  /** Called with "" when another file is chosen. */
  onImportProblem: (message: string) => void;
  onNotice: (message: string) => void;
  onError: (message: string) => void;
}) {
  const definition = JSON.stringify(chain, null, 2);
  const file = useRef<HTMLInputElement>(null);
  function read(input: HTMLInputElement) {
    const chosenFile = input.files?.[0];
    // Cleared, so choosing the same file again reads it again.
    input.value = "";
    if (!chosenFile) return;
    onImportProblem("");
    if (chosenFile.size > MAX_IMPORT_BYTES) {
      onImportProblem("This automation file is larger than 256 KB.");
      return;
    }
    void chosenFile
      .text()
      .then(taskClient.validate)
      .then(onImport)
      .catch((err) => onError(workbenchErrorMessage(err)));
  }
  return (
    <>
      <div className="ui-actions">
        <Button size="sm" disabled={saveDisabled} onClick={onSave}>
          Save as template
        </Button>
      </div>
      <pre className="automation-definition" aria-label="Automation definition">
        {definition}
      </pre>
      <div className="ui-actions">
        <Button
          size="sm"
          onClick={() =>
            void navigator.clipboard
              ?.writeText(definition)
              .then(() => onNotice("Definition copied."))
              .catch(() => onError("Couldn’t copy the definition."))
          }
        >
          Copy definition
        </Button>
        <Button size="sm" onClick={() => file.current?.click()}>
          Import definition…
        </Button>
        <input
          ref={file}
          hidden
          type="file"
          accept=".json,application/json"
          aria-label="Definition file"
          onChange={(e) => read(e.target)}
        />
      </div>
    </>
  );
}
