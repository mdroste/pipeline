import {
  moduleName,
  harnessDiagnostic,
  systemPromptSource,
} from "./harnessCopy";
import { conversationProvider } from "../../lib/workspaceProviders";
// Read-only view of what the next answer will actually use: the assembled
// instructions as labelled host-owned bands, tools, and provenance.

import { memo } from "react";
import { Fact, Facts } from "../../ui/Facts";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import Tag from "../../ui/Tag";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";
import type {
  EffectiveHarness,
  HarnessCatalog,
} from "../../lib/workbench/harnessTypes";
import {
  compactAccessSummary,
  compactHash,
  instructionSections,
} from "./harnessHelpers";

interface Props {
  effective: EffectiveHarness;
  catalog: HarnessCatalog;
  snapshot: ConversationSnapshot;
}

function HarnessPreviewPanel({ effective, catalog, snapshot }: Props) {
  const name = (id: string) => {
    const module = catalog.modules.find((module) => module.id === id);
    return module ? moduleName(module) : id;
  };
  const facts: Array<[string, string]> = [
    ["Assistant profile", effective.preset.name],
    [
      "Base prompt",
      systemPromptSource(
        effective.preset,
        conversationProvider(snapshot.session.overrides.runtime),
      ),
    ],
    ["Access", compactAccessSummary(effective)],
    ["Tools", String(effective.dynamicTools.length)],
    [
      "Sources included",
      effective.contextPreview
        ? `${Math.round(effective.contextPreview.length / 1024)} KiB${effective.contextTruncated ? ", shortened to fit" : ""}`
        : "None",
    ],
  ];
  return (
    <div className="space-y-4">
      <Facts>
        {facts.map(([label, value]) => (
          <Fact key={label} label={label}>
            {value}
          </Fact>
        ))}
      </Facts>
      <Fold title="Details">
        <Facts>
          <Fact label="Permission profile">
            <span className="font-mono">{effective.permissionProfile}</span>
          </Fact>
          <Fact label="Settings ID">
            <span className="font-mono">
              {compactHash(effective.fingerprint)}
            </span>
          </Fact>
        </Facts>
      </Fold>
      <section>
        <SectionHeading level={3} look="label">
          Tool groups
        </SectionHeading>
        <div className="mt-1 flex flex-wrap gap-1">
          {effective.enabledModules.map((id) => (
            <Tag key={id} className="text-ink">
              {name(id)}
            </Tag>
          ))}
          {effective.unavailableModules.map((id) => (
            <Tag key={id}>{name(id)} · unavailable</Tag>
          ))}
          {effective.enabledModules.length +
            effective.unavailableModules.length ===
            0 && <span className="text-ui-meta text-ink-muted">None</span>}
        </div>
      </section>
      {effective.diagnostics.map((item) => (
        <Notice key={item} tone="warning">
          {harnessDiagnostic(item)}
        </Notice>
      ))}
      <section className="space-y-2">
        <SectionHeading level={3} look="label">
          Instructions, in the order sent
        </SectionHeading>
        {instructionSections(effective).map((section) => (
          <article key={section.id} className="border-t border-line pt-2">
            <h4 className="text-ui-label font-medium text-ink">
              {section.label}
            </h4>
            <pre className="mt-1 max-h-64 overflow-auto whitespace-pre-wrap text-ui-meta leading-relaxed text-ink">
              {section.text}
            </pre>
          </article>
        ))}
      </section>
      <section className="text-ui-meta text-ink-muted">
        <SectionHeading level={3} look="label">
          Other instruction sources
        </SectionHeading>
        <p className="mt-1">
          {snapshot.activeBinding?.instructionSources.length
            ? snapshot.activeBinding.instructionSources.join(", ")
            : "None reported by this conversation."}
        </p>
      </section>
    </div>
  );
}

export default memo(HarnessPreviewPanel);
