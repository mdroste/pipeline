import { Icon } from "../../ui/icons";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import IconButton from "../../ui/IconButton";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import Tooltip from "../../ui/Tooltip";
// Access settings as an inheritance table: one row per value, one column per
// scope. The winning cell is filled and bold. A cell with no value of its own
// shows the one it inherits; "Inherit" removes an override rather than copying
// the parent's value.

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
  inheritedValue,
  scopeValue,
  winningScope,
} from "./harnessHelpers";

interface Props {
  effective: EffectiveHarness;
  globalBody: Record<string, unknown>;
  /** Null when the conversation is unfiled. */
  workspaceBody: Record<string, unknown> | null;
  conversationOverrides: Record<string, unknown>;
  busy: boolean;
  onSet: (
    scope: Exclude<AccessScope, "builtIn">,
    key: AccessKey,
    value: string | number | boolean | undefined,
  ) => void;
}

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
    <TextField
      label={label}
      hideLabel
      inputClassName="min-h-[var(--ui-control-height-sm)] px-1.5 py-0.5 text-ui-label"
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
  inherited,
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
  /** What applies here while the scope sets nothing. */
  inherited: unknown;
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
          {formatAccessValue(row, value ?? inherited)}
        </span>
      );
    if (value === undefined) {
      return (
        <span className="flex flex-wrap items-center gap-1 text-ink-muted">
          {formatAccessValue(row, inherited)}
          <Button
            variant="quiet"
            size="sm"
            disabled={busy}
            aria-label={`Set ${row.label} for ${scopeLabel}`}
            onClick={() => onSet(scope, row.key, effectiveValue)}
            className="opacity-0 focus-visible:opacity-100 group-focus-within:opacity-100 group-hover:opacity-100 [@media(hover:none)]:opacity-100"
          >
            Set
          </Button>
        </span>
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
          onClick={() => onSet(scope, row.key, undefined)}
        >
          <Icon name="close" />
        </IconButton>
      </span>
    );
  })();
  return (
    <td
      data-winning={winning || undefined}
      className={`group ${winning ? "bg-selection-soft font-semibold" : ""}`}
    >
      {winning && <span className="sr-only">In effect: </span>}
      {body}
    </td>
  );
}

function HarnessAccessTable({
  effective,
  globalBody,
  workspaceBody,
  conversationOverrides,
  busy,
  onSet,
}: Props) {
  const bodies = {
    global: globalBody,
    workspace: workspaceBody,
    conversation: conversationOverrides,
  };
  return (
    <div className="space-y-3">
      <p className="text-ui-meta text-ink-muted">
        The rightmost setting wins. Leave a cell empty to inherit.
      </p>
      <div className="overflow-x-auto">
        <table className="ui-table min-w-[40rem]">
          <thead>
            <tr>
              <th scope="col">Setting</th>
              {ACCESS_SCOPES.map((scope) => (
                <th key={scope.id} scope="col">
                  {scope.label}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {ACCESS_ROWS.map((row) => {
              const winner = row.locked
                ? "builtIn"
                : winningScope(effective, row.key);
              const effectiveValue = effectiveAccessValue(effective, row.key);
              return (
                <tr key={row.key}>
                  <th scope="row">
                    <div className="font-medium text-ink">{row.label}</div>
                    {row.description && (
                      <div className="text-ui-meta text-ink-muted">
                        {row.description}
                      </div>
                    )}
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
                      inherited={inheritedValue(row.key, scope.id, bodies)}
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
        Access changes apply to your next message.
      </p>
    </div>
  );
}

export default memo(HarnessAccessTable);
