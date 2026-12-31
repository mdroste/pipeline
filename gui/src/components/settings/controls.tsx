import { SettingsCardId } from "./SaveState";
import { useId } from "react";
import type { ModelCatalog } from "../../lib/reviewModelTypes";
import { plural } from "../../lib/format";
import Card from "../../ui/Card";
import SectionHeading from "../../ui/SectionHeading";
import Select from "../../ui/Select";
import SettingRow from "../../ui/SettingRow";
import Switch from "../../ui/Switch";

export function SettingsCard({
  id,
  children,
}: {
  id: string;
  children: React.ReactNode;
}) {
  return (
    <SettingsCardId.Provider value={id}>
      <Card id={id} tabIndex={-1} className="settings-card settings-anchor">
        {children}
      </Card>
    </SettingsCardId.Provider>
  );
}

export function ProviderHeader({
  name,
  company,
  description,
  children,
}: {
  name: string;
  /** Who runs the provider and issues its keys. */
  company?: string;
  description?: string;
  children?: React.ReactNode;
}) {
  return (
    <header className="settings-provider-header">
      <div className="min-w-0 flex-1">
        <SectionHeading level={2}>
          {name}
          {company && (
            <span className="font-normal text-ink-muted"> · {company}</span>
          )}
        </SectionHeading>
        {description && (
          <p className="settings-section-description">{description}</p>
        )}
      </div>
      {children}
    </header>
  );
}

/** How the models of a typed-in server loaded. Its card's Check connection
 *  loads them again. */
export function CatalogStatus({
  blocked = false,
  catalog,
  loading,
}: {
  blocked?: boolean;
  catalog?: ModelCatalog;
  loading?: boolean;
}) {
  return (
    <div className="mt-1.5 text-ui-meta text-ink-muted">
      {loading
        ? "Loading models…"
        : blocked
          ? "Models load once this is saved."
          : catalog
            ? `${plural(catalog.models.length, "model")}${catalog.stale ? " · list may be out of date" : ""}`
            : "Models not loaded"}
      {catalog?.warning && (
        <span className="block text-warning">{catalog.warning}</span>
      )}
    </div>
  );
}

export const selectClass = "w-full";

export function SectionHeader({
  title,
  description,
  action,
}: {
  title: string;
  description?: string;
  /** A count or a small button at the end of the title's line. */
  action?: React.ReactNode;
}) {
  return (
    <div className="settings-section-header">
      <SectionHeading level={2} action={action}>
        {title}
      </SectionHeading>
      {description && (
        <p className="settings-section-description">{description}</p>
      )}
    </div>
  );
}

/** The on/off control for a setting: a Switch in its row. */
export function Toggle({
  id,
  label,
  description,
  checked,
  onChange,
  disabled = false,
  children,
}: {
  /** A Settings search target. */
  id?: string;
  label: string;
  description?: string;
  checked: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
  /** How saving it went, under the switch. */
  children?: React.ReactNode;
}) {
  const switchId = useId();
  return (
    <SettingRow
      id={id}
      controlId={switchId}
      label={label}
      description={description}
    >
      <Switch
        id={switchId}
        describedBy={description ? `${switchId}-help` : undefined}
        checked={checked}
        disabled={disabled}
        onChange={onChange}
      />
      {children}
    </SettingRow>
  );
}

export interface SettingOption<T extends string | number> {
  value: T;
  label: string;
  description?: string;
  group?: string;
}

/**
 * ui/Select for a settings value, which may be a number. `label` names the
 * control; search results reach it by that name.
 */
export function SettingSelect<T extends string | number>({
  label,
  value,
  options,
  onChange,
  id,
  describedBy,
  disabled,
  className = "w-full",
}: {
  label: string;
  value: T;
  options: readonly SettingOption<T>[];
  onChange: (value: T) => void;
  id?: string;
  describedBy?: string;
  disabled?: boolean;
  className?: string;
}) {
  return (
    <Select
      label={label}
      id={id}
      describedBy={describedBy}
      disabled={disabled}
      className={className}
      value={String(value)}
      options={options.map((option) => ({
        ...option,
        value: String(option.value),
      }))}
      onChange={(next) => {
        const chosen = options.find((option) => String(option.value) === next);
        if (chosen) onChange(chosen.value);
      }}
    />
  );
}
