import { Icon } from "../../ui/icons";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import IconButton from "../../ui/IconButton";
import Select from "../../ui/Select";
import Tooltip from "../../ui/Tooltip";
// Access settings as an inheritance table: one row per value, one column per
// scope. The winning cell is highlighted; "Inherit" removes an override rather
// than copying the parent's value.

import { memo, useEffect, useState } from "react";
import ShellSetup from "./ShellSetup";
import {
  conversationProvider,
  isApiProvider,
} from "../../lib/workspaceProviders";
import type { EffectiveHarness } from "../../lib/workbench/harnessTypes";
import {
  ACCESS_ROWS,
  ACCESS_SCOPES,
  type AccessKey,
  type AccessRow,
  type AccessScope,
  effectiveAccessValue,
  formatAccessValue,
  scopeValue,
  winningScope,
} from "./harnessHelpers";

interface Props {
  effective: EffectiveHarness;
  globalBody: Record<string, unknown>;
  /** Null when the conversation is unfiled. */
  workspaceBody: Record<string, unknown> | null;
  workspaceName: string | null;
  conversationOverrides: Record<string, unknown>;
  busy: boolean;
  successor: boolean;
  onSet: (
    scope: Exclude<AccessScope, "builtIn">,
    key: AccessKey,
    value: string | number | boolean | undefined,
  ) => void;
}

const controlClass =
  "ui-input min-h-[var(--ui-control-height-sm)] px-1.5 py-0.5 text-ui-label";

function DomainInput({
  value,
  label,
  disabled,
  save,
}: {
  value: string;
  label: string;
  disabled: boolean;
  save: (value: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  return (
    <input
      className={controlClass}
      aria-label={label}
      value={draft}
      disabled={disabled}
      placeholder="All public sites"
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => {
        if (draft !== value) save(draft);
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
      }}
    />
  );
}

function Cell({
  row,
  scope,
  value,
  winning,
  editable,
  unavailable,
  busy,
  effectiveValue,
  onSet,
}: {
  row: AccessRow;
  scope: AccessScope;
  value: unknown;
  winning: boolean;
  editable: boolean;
  unavailable: string | null;
  busy: boolean;
  effectiveValue: string | number | boolean;
  onSet: Props["onSet"];
}) {
  const scopeLabel = ACCESS_SCOPES.find((item) => item.id === scope)!.label;
  const body = (() => {
    if (scope === "builtIn")
      return (
        <span className="text-ink-muted">{formatAccessValue(row, value)}</span>
      );
    if (unavailable)
      return (
        <Tooltip label={unavailable}>
          <span className="text-ink-muted">
            <span aria-hidden="true">—</span>
            <span className="sr-only">{unavailable}</span>
          </span>
        </Tooltip>
      );
    if (!editable)
      return (
        <span className="text-ink-muted">
          {value === undefined ? "inherits" : formatAccessValue(row, value)}
        </span>
      );
    if (value === undefined) {
      return (
        <Button
          size="sm"
          disabled={busy}
          aria-label={`Override ${row.label} for ${scopeLabel}`}
          onClick={() => onSet(scope, row.key, effectiveValue)}
          className="border-dashed text-ink-muted"
        >
          inherits · set
        </Button>
      );
    }
    const control =
      row.kind === "text" ? (
        <DomainInput
          value={String(value)}
          label={`${row.label} (${scopeLabel})`}
          disabled={busy}
          save={(value) => onSet(scope, row.key, value)}
        />
      ) : row.kind === "boolean" ? (
        <Checkbox
          label={formatAccessValue(row, value)}
          aria-label={`${row.label} (${scopeLabel})`}
          checked={value === true}
          disabled={busy}
          onChange={(checked) => onSet(scope, row.key, checked)}
        />
      ) : (
        <Select
          size="sm"
          label={`${row.label} (${scopeLabel})`}
          value={String(value)}
          disabled={busy}
          options={(row.options ?? []).map((option) => ({
            value: String(option.value),
            label: option.label,
          }))}
          onChange={(next) => {
            const option = row.options?.find(
              (candidate) => String(candidate.value) === next,
            );
            if (option && option.value !== value)
              onSet(scope, row.key, option.value);
          }}
        />
      );
    return (
      <span className="inline-flex items-center gap-1">
        {control}
        <IconButton
          type="button"
          disabled={busy}
          label={`Inherit ${row.label} for ${scopeLabel}`}
          tooltip="Use the setting shown to the left."
          onClick={() => onSet(scope, row.key, undefined)}
        >
          <Icon name="close" className="h-4 w-4" />
        </IconButton>
      </span>
    );
  })();
  return (
    <td
      data-winning={winning || undefined}
      className={`px-2 py-2 align-top ${winning ? "bg-selection-soft shadow-[inset_0_0_0_1px_var(--ui-border-strong)]" : ""}`}
    >
      {winning && <div className="ui-section-label mb-0.5">In effect</div>}
      {body}
    </td>
  );
}

function HarnessAccessTable({
  effective,
  globalBody,
  workspaceBody,
  workspaceName,
  conversationOverrides,
  busy,
  successor,
  onSet,
}: Props) {
  const bodies = {
    global: globalBody,
    workspace: workspaceBody,
    conversation: conversationOverrides,
  };
  return (
    <div className="space-y-3">
      <p className="text-xs text-ink-muted">
        Settings on the right override those on the left. Global applies to all
        conversations; Project applies to{" "}
        {workspaceName ? <strong>{workspaceName}</strong> : "this project"}.
        Choose Inherit to follow the setting to the left, including future
        changes.
      </p>
      <div className="overflow-x-auto rounded-xl border border-line bg-surface">
        <table className="w-full min-w-[40rem] text-left text-xs">
          <thead>
            <tr className="ui-section-label border-b border-line">
              <th scope="col" className="px-3 py-2">
                Setting
              </th>
              {ACCESS_SCOPES.map((scope) => (
                <th key={scope.id} scope="col" className="px-2 py-2">
                  {scope.label}
                </th>
              ))}
            </tr>
          </thead>
          <tbody className="divide-y divide-line">
            {ACCESS_ROWS.map((row) => {
              const winner = row.locked
                ? "builtIn"
                : winningScope(effective, row.key);
              const effectiveValue = effectiveAccessValue(effective, row.key);
              return (
                <tr key={row.key}>
                  <th scope="row" className="px-3 py-2 align-top font-normal">
                    <div className="text-sm font-medium text-ink">
                      {row.label}
                    </div>
                    <div className="text-ui-meta text-ink-muted">
                      {row.description}
                    </div>
                    {row.locked && (
                      <div className="mt-1 text-ui-meta text-warning">
                        {row.locked}
                      </div>
                    )}
                  </th>
                  {ACCESS_SCOPES.map((scope) => (
                    <Cell
                      key={scope.id}
                      row={row}
                      scope={scope.id}
                      value={scopeValue(row.key, scope.id, bodies)}
                      winning={winner === scope.id}
                      editable={!row.locked && scope.id !== "builtIn"}
                      unavailable={
                        scope.id === "workspace" && workspaceBody === null
                          ? "Choose Move to project… in the conversation list to use project defaults."
                          : null
                      }
                      busy={busy}
                      effectiveValue={effectiveValue}
                      onSet={onSet}
                    />
                  ))}
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {isApiProvider(conversationProvider(conversationOverrides.runtime)) && (
        <ShellSetup disabled={busy} />
      )}
      <p className="text-ui-meta text-ink-muted">
        Access changes apply to your next message. Current permissions:{" "}
        <span className="font-mono">{effective.permissionProfile}</span>.
        {successor &&
          " Your next message starts a new assistant session using the saved project context. Earlier messages remain visible."}
      </p>
    </div>
  );
}

export default memo(HarnessAccessTable);
