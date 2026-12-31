import { moduleName, moduleDescription } from "./harnessCopy";
// Module selection grouped by kind, with the capability bundles above the
// fine-grained rows and the session's unavailability reasons inline. Follows
// ArtifactContextEditor: presets first, then an exact allowlist.

import { memo, useMemo } from "react";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import SegmentedControl from "../../ui/SegmentedControl";
import Switch from "../../ui/Switch";
import Tag from "../../ui/Tag";
import type {
  HarnessModule,
  ModuleAvailability,
} from "../../lib/workbench/harnessTypes";
import {
  activeBundle,
  applyBundle,
  availabilityFor,
  groupModules,
  moduleBundles,
  toggleModule,
} from "./harnessHelpers";

interface Props {
  catalog: HarnessModule[];
  selected: string[];
  readOnly: boolean;
  availability: ModuleAvailability[] | undefined;
  busy: boolean;
  onChange: (next: string[]) => void;
  /** Offered beside an execution module that only needs file changes allowed. */
  onSwitchToEdit?: () => void;
  conversationMode: "inspect" | "edit";
}

function HarnessModulesEditor({
  catalog,
  selected,
  readOnly,
  availability,
  busy,
  onChange,
  onSwitchToEdit,
  conversationMode,
}: Props) {
  const groups = useMemo(() => groupModules(catalog), [catalog]);
  const bundles = useMemo(() => moduleBundles(catalog), [catalog]);
  const active = useMemo(
    () => activeBundle(selected, bundles, catalog),
    [selected, bundles, catalog],
  );

  return (
    <div className="space-y-4">
      <SegmentedControl
        label="Sources and tools"
        value={active ?? ""}
        disabled={readOnly || busy}
        options={bundles.map((bundle) => ({
          value: bundle.id,
          label: bundle.label,
        }))}
        onChange={(id) => {
          const bundle = bundles.find((item) => item.id === id);
          if (bundle) onChange(applyBundle(bundle, catalog));
        }}
      />

      {groups.map((group) => (
        <section key={group.kind}>
          <SectionHeading level={4} look="label">
            {group.label}
          </SectionHeading>
          <ul className="mt-1 divide-y divide-line border-y border-line">
            {group.modules.map((module) => {
              const enabled = selected.includes(module.id);
              const automatic = module.automatic === true;
              const state = availabilityFor(module.id, availability);
              const needsEdit =
                module.capability === "execute" && conversationMode !== "edit";
              return (
                <li key={module.id} className="flex items-start gap-3 py-2.5">
                  <Switch
                    hideLabel
                    className="shrink-0"
                    checked={enabled || automatic}
                    disabled={readOnly || busy || automatic}
                    label={moduleName(module)}
                    onChange={() =>
                      onChange(toggleModule(selected, module.id, catalog))
                    }
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-ui-body font-medium text-ink">
                        {moduleName(module)}
                      </span>
                      {module.requiresWorkspace && <Tag>Project</Tag>}
                      {automatic && <Tag>Always on</Tag>}
                    </div>
                    <p className="text-ui-meta text-ink-muted">
                      {moduleDescription(module)}
                    </p>
                    {enabled && !state.available && (
                      <Notice
                        tone="warning"
                        className="mt-1.5"
                        action={
                          needsEdit && onSwitchToEdit ? (
                            <Button
                              size="sm"
                              disabled={busy}
                              onClick={onSwitchToEdit}
                            >
                              Allow edits in this conversation
                            </Button>
                          ) : undefined
                        }
                      >
                        <span className="font-medium">
                          In this conversation:
                        </span>{" "}
                        {state.reasons.join(" ")}
                      </Notice>
                    )}
                  </div>
                </li>
              );
            })}
          </ul>
        </section>
      ))}
    </div>
  );
}

export default memo(HarnessModulesEditor);
