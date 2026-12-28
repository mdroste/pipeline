/** Saved templates and the automation's definition, under Advanced in setup. */
import { taskClient } from "../../lib/taskClient";
import type { Chain } from "../../lib/taskTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import SelectField from "./SelectField";

const MAX_IMPORT_BYTES = 262144;

export interface SavedTemplate {
  id: string;
  chain: Chain;
}

export default function TemplateTools({
  chain,
  saved,
  chosen,
  onChoose,
  saveDisabled,
  onSave,
  onImport,
  onImportProblem,
  onNotice,
  onError,
}: {
  chain: Chain;
  saved: SavedTemplate[];
  /** The saved template the setup started from, or "". */
  chosen: string;
  /** Only a standalone editor needs its own template picker. */
  onChoose?: (template: SavedTemplate) => void;
  saveDisabled: boolean;
  onSave: () => void;
  onImport: (chain: Chain) => void;
  /** Called with "" when another file is chosen. */
  onImportProblem: (message: string) => void;
  onNotice: (message: string) => void;
  onError: (message: string) => void;
}) {
  const definition = JSON.stringify(chain, null, 2);
  return (
    <>
      <div className="automation-step-row">
        {onChoose && (
          <SelectField
            label="My templates"
            placeholder={
              saved.length ? "Choose a template" : "No saved templates yet"
            }
            disabled={!saved.length}
            value={chosen}
            onChange={(id) => {
              const item = saved.find((v) => v.id === id);
              if (item) onChoose(item);
            }}
            options={saved.map((item) => ({
              value: item.id,
              label: item.chain.name,
            }))}
          />
        )}
        <div className="self-end">
          <Button size="sm" disabled={saveDisabled} onClick={onSave}>
            Save as template
          </Button>
        </div>
      </div>
      <pre className="task-code" aria-label="Automation definition">
        {definition}
      </pre>
      <div className="task-actions">
        <Button
          size="sm"
          onClick={() =>
            void navigator.clipboard
              ?.writeText(definition)
              .then(() => onNotice("Definition copied."))
              .catch(() => onError("Couldn't copy the definition."))
          }
        >
          Copy definition
        </Button>
        <label className="ui-button ui-button--sm task-import">
          Import automation…
          <input
            type="file"
            accept=".json,application/json"
            onChange={(e) => {
              const file = e.target.files?.[0];
              if (!file) return;
              onImportProblem("");
              if (file.size > MAX_IMPORT_BYTES) {
                onImportProblem("This automation file is larger than 256 KB.");
                e.target.value = "";
                return;
              }
              void file
                .text()
                .then(taskClient.validate)
                .then(onImport)
                .catch((err) => onError(workbenchErrorMessage(err)));
              e.target.value = "";
            }}
          />
        </label>
      </div>
    </>
  );
}
