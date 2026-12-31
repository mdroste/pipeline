import { moduleName, moduleDescription } from "./harness-editor/harnessCopy";
import { hasSwitch, modulesForCopy } from "./harness-editor/harnessHelpers";
import { useState } from "react";
import Button from "../ui/Button";
import Checkbox from "../ui/Checkbox";
import Fold from "../ui/Fold";
import TextField from "../ui/TextField";
import type {
  EffectiveHarness,
  HarnessCatalog,
} from "../lib/workbench/harnessTypes";

/** Quick edits create an explicit copy, so another conversation's preset is safe. */
export default function WorkspaceAssistantPresetForm({
  effective,
  catalog,
  disabled,
  onSave,
}: {
  effective: EffectiveHarness;
  catalog: HarnessCatalog;
  disabled: boolean;
  onSave: (name: string, instructions: string, modules: string[]) => void;
}) {
  const [name, setName] = useState(`${effective.preset.name} (custom)`);
  const [instructions, setInstructions] = useState(
    effective.preset.instructions,
  );
  const [modules, setModules] = useState(() =>
    modulesForCopy(catalog, effective.preset),
  );
  return (
    <Fold title="Create a customized profile">
      <fieldset disabled={disabled} className="space-y-3.5">
        <TextField
          multiline
          label="Additional instructions"
          rows={6}
          value={instructions}
          onChange={(event) => setInstructions(event.target.value)}
        />
        <div className="space-y-2">
          {catalog.modules.filter(hasSwitch).map((module) => {
            const availability = effective.moduleAvailability?.find(
              (item) => item.id === module.id,
            );
            return (
              <Checkbox
                key={module.id}
                label={moduleName(module)}
                description={
                  availability && !availability.available
                    ? `Unavailable: ${availability.reasons.join(" ")}`
                    : moduleDescription(module)
                }
                checked={modules.includes(module.id)}
                onChange={(checked) =>
                  setModules((value) =>
                    checked
                      ? [...value, module.id]
                      : value.filter((id) => id !== module.id),
                  )
                }
              />
            );
          })}
        </div>
        <TextField
          label="Name for your copy"
          value={name}
          onChange={(event) => setName(event.target.value)}
        />
        <Button
          size="sm"
          variant="primary"
          disabled={disabled || !name.trim()}
          onClick={() => onSave(name.trim(), instructions, modules)}
        >
          Save as new profile
        </Button>
      </fieldset>
    </Fold>
  );
}
