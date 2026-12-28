import { useRef, useState, type ReactNode } from "react";
import { providerAvailability } from "../../lib/connections";
import {
  reviewModelText,
  unsetModelOption,
  withoutDefaultModel,
} from "../../lib/modelChoice";
import { PROVIDER_LABELS, type Provider } from "../../lib/providers";
import { needsThinking, thinkingLevels } from "../../lib/reviewThinking";
import type {
  ModelCatalog,
  ReviewModelChoice,
} from "../../lib/reviewModelTypes";
import type { DepsReport, Settings } from "../../lib/settingsTypes";
import { Icon } from "../../ui/icons";
import { moveFocusInList } from "../../ui/listKeys";
import Popover from "../../ui/Popover";
import SegmentedControl from "../../ui/SegmentedControl";
import Tooltip from "../../ui/Tooltip";

const OPTION = '[role="option"]:not([aria-disabled="true"])';
const DEFAULT = "default";

export interface ModelSource {
  settings: Settings;
  catalogs: Record<string, ModelCatalog>;
  providers: readonly Provider[];
  dependencies?: DepsReport | null;
}

interface Option {
  model: string;
  label: string;
  disabled?: boolean;
}

/** The models of one provider; the first leaves the choice to it. */
function providerOptions(
  provider: Provider,
  value: ReviewModelChoice | null,
  { settings, catalogs }: ModelSource,
): Option[] {
  const catalog = catalogs[provider];
  const models = catalog?.models ?? [];
  const saved = value?.provider === provider ? value.model : "";
  return [
    {
      model: "",
      label: unsetModelOption(
        withoutDefaultModel(settings),
        provider,
        catalog,
        !catalog,
      ),
    },
    ...models.map((entry) => ({
      model: entry.id,
      label: entry.display_name || entry.id,
      disabled: entry.deprecated,
    })),
    ...(saved && !models.some((entry) => entry.id === saved)
      ? [
          {
            model: saved,
            label: catalog ? `${saved} (saved, not available)` : saved,
          },
        ]
      : []),
  ];
}

/** One model and its thinking level behind one control: the models of every
 *  connected provider, then the levels of the chosen one. With no `value` it
 *  picks a model to add. */
export default function ModelPicker({
  value,
  review = null,
  source,
  label,
  variant = "field",
  disabled = false,
  column,
  columnDetail,
  children,
  onChange,
}: {
  value: ReviewModelChoice | null;
  /** The review model, when `value` is an added one. */
  review?: ReviewModelChoice | null;
  source: ModelSource;
  label: string;
  variant?: "field" | "column" | "add";
  disabled?: boolean;
  /** This control's column, so focus can move to it. */
  column?: number;
  /** Distinguishes columns with the same displayed model name. */
  columnDetail?: string;
  children?: ReactNode;
  onChange: (choice: ReviewModelChoice) => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const { settings, catalogs, dependencies } = source;
  const text = value && reviewModelText(settings, value, catalogs);
  const levels = value ? thinkingLevels(value, catalogs[value.provider]) : [];
  const close = () => {
    setOpen(false);
    trigger.current?.focus();
  };
  const providers = [
    ...new Set([...source.providers, ...(value ? [value.provider] : [])]),
  ] as Provider[];
  const missing = (provider: Provider) =>
    provider !== value?.provider &&
    providerAvailability(provider, settings, dependencies) === "missing";
  const choose = (provider: Provider, model: string) => {
    onChange({ provider, model, effort: value?.effort ?? "" });
    // The menu stays open when the new model has a thinking level to set.
    if (
      !value ||
      !thinkingLevels({ provider, model }, catalogs[provider]).length
    )
      close();
  };
  return (
    <>
      <Tooltip
        label={
          text && variant === "column" && text.full !== text.name
            ? text.full
            : null
        }
      >
        <button
          ref={trigger}
          type="button"
          className={
            variant === "field"
              ? "ui-select-trigger review-model-field"
              : variant === "column"
                ? "review-grid-model"
                : "review-add-model"
          }
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-label={
            !text
              ? undefined
              : columnDetail
                ? `${text.full} · ${columnDetail}`
                : `${label}: ${[text.full, text.thinking].filter(Boolean).join(" · ")}`
          }
          data-model-column={column}
          disabled={disabled}
          onClick={() => setOpen(!open)}
        >
          {variant === "field" && text ? (
            <>
              <span>
                {[text.full, text.thinking].filter(Boolean).join(" · ")}
              </span>
              <Icon name="chevron-down" className="h-3.5 w-3.5" />
            </>
          ) : variant === "column" && text ? (
            <>
              <span>{text.name}</span>
              {(columnDetail || text.thinking) && (
                <small>{columnDetail || text.thinking}</small>
              )}
            </>
          ) : (
            children
          )}
        </button>
      </Tooltip>
      <Popover
        open={open && !disabled}
        onClose={() => setOpen(false)}
        anchorRef={trigger}
        label={label}
        align={variant === "add" ? "start" : "end"}
        offset={4}
        width={336}
      >
        <div
          role="listbox"
          aria-label="Model"
          className="review-model-options"
          onKeyDown={(event) => {
            if (event.key === "Enter" || event.key === " ") {
              event.preventDefault();
              (document.activeElement as HTMLElement | null)?.click();
            } else moveFocusInList(event, OPTION);
          }}
        >
          {providers.map((provider, index) => (
            <div
              key={provider}
              role="group"
              aria-label={PROVIDER_LABELS[provider] ?? provider}
            >
              <p className="review-model-group" aria-hidden="true">
                {PROVIDER_LABELS[provider] ?? provider}
                {missing(provider) && <span>Not connected</span>}
              </p>
              {!missing(provider) &&
                providerOptions(provider, value, source).map((option) => {
                  const selected =
                    value?.provider === provider &&
                    value.model === option.model;
                  const first = !value && index === 0 && !option.model;
                  return (
                    <div
                      key={option.model}
                      role="option"
                      tabIndex={-1}
                      aria-selected={selected}
                      aria-disabled={option.disabled || undefined}
                      data-label={option.label}
                      data-autofocus={selected || first ? "" : undefined}
                      className="ui-dropdown-item review-model-option"
                      onClick={() => {
                        if (!option.disabled) choose(provider, option.model);
                      }}
                    >
                      <span>{option.label}</span>
                      {selected && <Icon name="check" className="h-4 w-4" />}
                    </div>
                  );
                })}
            </div>
          ))}
        </div>
        {value && levels.length > 0 && (
          <div className="review-model-thinking">
            <span aria-hidden="true">Thinking</span>
            <SegmentedControl
              label="Thinking"
              value={value.effort || DEFAULT}
              options={[
                ...(needsThinking(value, review)
                  ? []
                  : [{ value: DEFAULT, label: "Default" }]),
                ...levels.map((level) => ({
                  value: level,
                  label: level.charAt(0).toUpperCase() + level.slice(1),
                })),
              ]}
              onChange={(level) =>
                onChange({ ...value, effort: level === DEFAULT ? "" : level })
              }
            />
          </div>
        )}
      </Popover>
    </>
  );
}
