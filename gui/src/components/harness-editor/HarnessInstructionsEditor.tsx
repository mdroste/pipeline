import {
  isApiProvider,
  type ConversationProvider,
} from "../../lib/workspaceProviders";
import { basePromptOwner } from "./harnessCopy";
// Preset instruction editor: insertable built-in blocks, advisory lint, and a
// collapsed preview of the assembled developer instructions when the preset
// is the one in use. Mirrors PromptEditor's chip + lint layout.

import { memo, useId, useMemo, useRef, useState } from "react";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import Tooltip from "../../ui/Tooltip";
import NativePromptViewer from "./NativePromptViewer";
import type {
  EffectiveHarness,
  InstructionSection,
} from "../../lib/workbench/harnessTypes";
import {
  byteLength,
  instructionSections,
  lintHarnessInstructions,
} from "./harnessHelpers";

interface Props {
  runtime?: ConversationProvider;
  value: string;
  baseInstructions: string | null;
  onBaseChange: (next: string | null) => void;
  onChange: (next: string) => void;
  readOnly: boolean;
  busy?: boolean;
  promptLayers?: InstructionSection[];
  blocks: Array<{ id: string; label: string; text: string }>;
  /** Effective harness for this conversation; used only when `inUse`. */
  effective: EffectiveHarness | null;
  inUse: boolean;
}

function HarnessInstructionsEditor({
  runtime = "codex",
  value,
  baseInstructions,
  onBaseChange,
  onChange,
  readOnly,
  busy = false,
  promptLayers,
  blocks,
  effective,
  inUse,
}: Props) {
  const owner = basePromptOwner(runtime);
  const provider = owner ?? "Pipeline";
  const [viewNative, setViewNative] = useState(
    readOnly && baseInstructions === null,
  );
  const baseLint =
    baseInstructions === null ? [] : lintHarnessInstructions(baseInstructions);
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const baseLabelId = useId();
  const lint = useMemo(() => lintHarnessInstructions(value), [value]);
  const bytes = useMemo(() => byteLength(value), [value]);

  const insertBlock = (text: string) => {
    const ta = textareaRef.current;
    const start = ta?.selectionStart ?? value.length;
    const end = ta?.selectionEnd ?? value.length;
    const before = value.slice(0, start);
    const token = `${before && !before.endsWith("\n") ? "\n\n" : ""}${text}\n`;
    onChange(before + token + value.slice(end));
    // Restore focus + caret after the inserted block on the next tick;
    // otherwise React's controlled re-render snaps the selection to 0.
    requestAnimationFrame(() => {
      const node = textareaRef.current;
      if (!node) return;
      node.focus();
      const pos = start + token.length;
      node.setSelectionRange(pos, pos);
    });
  };

  return (
    <div className="space-y-3 text-ink">
      <div>
        <p id={baseLabelId} className="ui-field-label">
          Base prompt
        </p>
        <Select
          labelledBy={baseLabelId}
          className="mt-1 w-full"
          value={baseInstructions === null ? "default" : "replace"}
          disabled={readOnly || busy}
          options={[
            { value: "default", label: `Use ${provider} default` },
            { value: "replace", label: "Replace base prompt" },
          ]}
          onChange={(mode) => {
            if ((mode === "default") !== (baseInstructions === null))
              onBaseChange(mode === "default" ? null : "");
          }}
        />
      </div>
      {baseInstructions !== null && (
        <>
          <p className="text-xs text-ink-muted">
            This text replaces{" "}
            {owner
              ? `${owner}’s built-in base prompt`
              : "Pipeline’s one-line base prompt"}
            . Pipeline’s supplemental instructions and the runtime’s tools and
            permissions still apply.
          </p>
          {readOnly ? (
            <pre
              aria-label="Replacement base prompt"
              className="max-h-80 overflow-auto whitespace-pre-wrap rounded border border-line bg-sunken p-3 text-xs leading-relaxed"
            >
              {baseInstructions}
            </pre>
          ) : (
            <TextField
              multiline
              label="Replacement base prompt"
              hideLabel
              value={baseInstructions}
              disabled={busy}
              onChange={(event) => onBaseChange(event.target.value)}
              inputClassName="min-h-64 leading-relaxed"
              help={`${Math.round((byteLength(baseInstructions) / 1024) * 10) / 10} KiB · maximum 256 KiB`}
              error={
                baseInstructions.trim()
                  ? undefined
                  : `Enter a replacement prompt or choose Use ${provider} default.`
              }
            />
          )}
          {readOnly && (
            <p className="text-ui-meta text-ink-muted">
              {Math.round((byteLength(baseInstructions) / 1024) * 10) / 10} KiB
              · maximum 256 KiB
            </p>
          )}
          {baseLint.map((hit) => (
            <p key={hit.message} className="text-xs text-warning">
              {hit.message}
            </p>
          ))}
        </>
      )}
      <details
        open={viewNative}
        onToggle={(event) => setViewNative(event.currentTarget.open)}
        className="rounded-lg border border-line text-xs"
      >
        <summary className="cursor-pointer px-3 py-2 font-semibold">
          View {provider} default prompt
        </summary>
        {viewNative && (
          <div className="border-t border-line p-3">
            {isApiProvider(runtime) ? (
              <p>
                API and local models have no base prompt of their own. Unless a
                profile replaces it, Pipeline’s asks them to look before they
                answer, change only what you asked for, check their work, and
                never invent a source or a result. A local model that reads
                little at once gets a shorter version.
              </p>
            ) : runtime === "claude" || runtime === "claude-code-api" ? (
              <p>
                Claude Code supplies its own native base prompt. Pipeline does
                not retrieve or display that prompt. The instructions below are
                added to it.
              </p>
            ) : (
              <NativePromptViewer
                busy={busy}
                onUseTemplate={readOnly ? undefined : onBaseChange}
              />
            )}
          </div>
        )}
      </details>
      <h3 className="text-xs font-semibold">Additional instructions</h3>
      <p className="text-xs text-ink-muted">
        Add instructions for every message that uses this profile.
      </p>
      {!readOnly && blocks.length > 0 && (
        <div className="mb-2 flex flex-wrap items-center gap-1.5 text-ui-meta">
          <span className="mr-1 text-ink-muted">Insert built-in block:</span>
          {blocks.map((block) => (
            <Tooltip key={block.id} label={block.text}>
              <Button
                size="sm"
                disabled={busy}
                onClick={() => insertBlock(block.text)}
              >
                {block.label}
              </Button>
            </Tooltip>
          ))}
        </div>
      )}
      {readOnly ? (
        <pre
          aria-label="Additional instructions"
          className="min-h-[8rem] flex-1 overflow-auto whitespace-pre-wrap rounded-lg border border-line bg-sunken p-4 text-xs leading-relaxed text-ink"
        >
          {value.trim() || "This profile adds no supplemental instructions."}
        </pre>
      ) : (
        <textarea
          ref={textareaRef}
          aria-label="Additional instructions"
          value={value}
          disabled={busy}
          onChange={(event) => onChange(event.target.value)}
          spellCheck
          className="ui-input min-h-[8rem] w-full flex-1 resize-none p-4 leading-relaxed"
        />
      )}
      <div className="mt-1 text-ui-meta text-ink-muted">
        {Math.round((bytes / 1024) * 10) / 10} KiB
      </div>
      {lint.length > 0 && (
        <ul className="mt-2 space-y-1">
          {lint.map((hit) => (
            <li key={hit.message}>
              <Notice tone={hit.level === "error" ? "error" : "warning"}>
                {hit.message}
              </Notice>
            </li>
          ))}
        </ul>
      )}
      <details className="mt-3 rounded-lg border border-line">
        <summary className="cursor-pointer px-3 py-2 text-ui-label font-semibold">
          Pipeline instructions for this conversation
        </summary>
        <div className="space-y-2 border-t border-line p-3">
          {(inUse && effective
            ? instructionSections(effective)
            : (promptLayers ?? [])
          ).map((section) => (
            <section
              key={section.id}
              className="rounded border border-line bg-surface"
            >
              <h4 className="ui-section-label border-b border-line px-2 py-1">
                {section.label}
              </h4>
              <pre className="max-h-40 overflow-auto whitespace-pre-wrap p-2 text-ui-meta text-ink">
                {section.text}
              </pre>
            </section>
          ))}
          {!inUse && (
            <p className="text-xs text-ink-muted">
              Use this profile in the conversation to preview its supplemental
              instructions with the recipe and context.
            </p>
          )}
        </div>
      </details>
    </div>
  );
}

export default memo(HarnessInstructionsEditor);
