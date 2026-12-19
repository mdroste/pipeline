import { moduleName, moduleDescription } from "./harnessCopy";
// Module selection grouped by kind, with capability bundle chips above the
// fine-grained rows and the session's unavailability reasons inline. Follows
// ArtifactContextEditor: preset chips first, then an exact allowlist.

import { memo, useMemo } from "react";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Switch from "../../ui/Switch";
import Tag from "../../ui/Tag";
import Tooltip from "../../ui/Tooltip";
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
  /** Offered beside an execution module that only needs Allow edits. */
  onSwitchToEdit?: () => void;
  conversationMode: "inspect" | "edit";
}

// A capability group is a choice among chips: the chosen one takes the
// selection fill and indicator border (ui/foundations.css, "selected").
const chipClass = (active: boolean) =>
  `rounded-full border px-2.5 py-1 text-ui-meta font-medium transition-colors disabled:opacity-50 ${
    active
      ? "border-selection-indicator bg-selection-soft text-ink"
      : "border-line-strong bg-raised text-ink hover:border-ink-muted"
  }`;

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
      <p className="text-xs text-ink-muted">
        Choose the sources and tools this profile can use.
      </p>

      <div>
        <div className="ui-section-label mb-1.5">Capabilities</div>
        <div className="flex flex-wrap gap-1.5">
          {bundles.map((bundle) => (
            <Tooltip key={bundle.id} label={bundle.description}>
              <button
                type="button"
                aria-pressed={active === bundle.id}
                disabled={readOnly || busy}
                onClick={() => onChange(applyBundle(bundle, catalog))}
                className={chipClass(active === bundle.id)}
              >
                {bundle.label}
              </button>
            </Tooltip>
          ))}
        </div>
        <p className="mt-1 text-ui-meta text-ink-muted">
          Choose a group of sources, tools, and research panels, or switch them
          individually below.
        </p>
      </div>

      {groups.map((group) => (
        <section
          key={group.kind}
          className="rounded-xl border border-line bg-surface"
        >
          <header className="border-b border-line px-3 py-2">
            <h4 className="text-xs font-semibold text-ink">{group.label}</h4>
            <p className="text-ui-meta text-ink-muted">{group.hint}</p>
          </header>
          <ul className="divide-y divide-line">
            {group.modules.map((module) => {
              const enabled = selected.includes(module.id);
              const automatic = module.automatic === true;
              const state = availabilityFor(module.id, availability);
              const needsEdit =
                module.capability === "execute" && conversationMode !== "edit";
              return (
                <li
                  key={module.id}
                  className="flex items-start gap-3 px-3 py-2.5"
                >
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
                      <span className="text-sm font-medium text-ink">
                        {moduleName(module)}
                      </span>
                      <Tag className="font-mono">{module.capability}</Tag>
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
