import {
  moduleName,
  harnessDiagnostic,
  systemPromptSource,
} from "./harnessCopy";
import { conversationProvider } from "../../lib/workspaceProviders";
// Read-only view of what the next reply will actually use: the assembled
// developer instructions as labelled host-owned bands, tools, and provenance.

import { memo } from "react";
import Notice from "../../ui/Notice";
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
    ["Permission profile", effective.permissionProfile],
    ["Available tools", String(effective.dynamicTools.length)],
    [
      "Context",
      effective.contextPreview
        ? `${Math.round(effective.contextPreview.length / 1024)} KiB${effective.contextTruncated ? " · truncated at budget" : ""}`
        : "none",
    ],
  ];
  return (
    <div className="space-y-4">
      <p className="text-xs text-ink-muted">
        Settings and instructions for your next message.
      </p>
      <dl className="grid grid-cols-2 gap-x-4 gap-y-1 rounded-xl border border-line bg-surface p-3 text-xs sm:grid-cols-3">
        {facts.map(([label, value]) => (
          <div key={label} className="min-w-0">
            <dt className="ui-section-label">{label}</dt>
            <dd className="truncate text-ink" title={value}>
              {value}
            </dd>
          </div>
        ))}
      </dl>
      <details className="text-xs text-ink-muted">
        <summary className="cursor-pointer">Details</summary>
        <p className="mt-1">
          Settings ID:{" "}
          <span className="font-mono">
            {compactHash(effective.fingerprint)}
          </span>
        </p>
      </details>
      <section>
        <h3 className="ui-section-label">Modules</h3>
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
            0 && (
            <span className="text-ui-meta text-ink-muted">
              No research modules selected.
            </span>
          )}
        </div>
      </section>
      {effective.diagnostics.map((item) => (
        <Notice key={item} tone="warning">
          {harnessDiagnostic(item)}
        </Notice>
      ))}
      <section className="space-y-2">
        <h3 className="ui-section-label">Developer instructions, in order</h3>
        {instructionSections(effective).map((section) => (
          <article
            key={section.id}
            className="rounded-xl border border-line bg-surface"
          >
            <h4 className="border-b border-line px-3 py-1.5 text-ui-meta font-semibold text-ink">
              {section.label}
            </h4>
            <pre className="max-h-64 overflow-auto whitespace-pre-wrap p-3 text-ui-meta leading-relaxed text-ink">
              {section.text}
            </pre>
          </article>
        ))}
      </section>
      <section className="text-ui-meta text-ink-muted">
        <h3 className="ui-section-label">Other instruction sources</h3>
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
