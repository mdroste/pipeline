import { useRef, useState, type ReactNode } from "react";
import {
  providerAvailability,
  reviewConnectionId,
} from "../../lib/connections";
import {
  connectionPresentation,
  missingConnectionState,
} from "../../lib/connectionStatus";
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
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import Popover from "../../ui/Popover";
import Tooltip from "../../ui/Tooltip";
import { ThinkingRow } from "../ThinkingSelect";
import {
  automaticModel,
  ModelRows,
  type ModelGroup,
  type ModelRow,
} from "../WorkspaceModelList";

export interface ModelSource {
  settings: Settings;
  catalogs: Record<string, ModelCatalog>;
  providers: readonly Provider[];
  dependencies?: DepsReport | null;
}

const providerLabel = (provider: Provider) =>
  PROVIDER_LABELS[provider] ?? provider;

/** The models of one provider; the first leaves the choice to it. */
function providerRows(
  provider: Provider,
  value: ReviewModelChoice | null,
  { settings, catalogs }: ModelSource,
): ModelRow[] {
  const catalog = catalogs[provider];
  const models = catalog?.models ?? [];
  const saved = value?.provider === provider ? value.model : "";
  return [
    {
      value: "",
      label: unsetModelOption(
        withoutDefaultModel(settings),
        provider,
        catalog,
        !catalog,
      ),
      description: automaticModel(providerLabel(provider)),
    },
    ...models.map((entry) => ({
      value: entry.id,
      label: entry.display_name || entry.id,
      description: entry.description,
      disabled: entry.deprecated,
    })),
    ...(saved && !models.some((entry) => entry.id === saved)
      ? [
          {
            value: saved,
            label: saved,
            ...(catalog
              ? {
                  tag: "Unavailable",
                  description: "No longer offered. Choose another model.",
                }
              : {}),
          },
        ]
      : []),
  ];
}

/** One of a review's models and its thinking level behind one control: the
 *  models of every connected provider, then the levels of the chosen one.
 *  With no `value` it picks a model to add. */
export default function ReviewModelPicker({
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
  /** With a value: a full-width field, or the head of a grid column. */
  variant?: "field" | "column";
  disabled?: boolean;
  /** This control's column, so focus can move to it. */
  column?: number;
  /** Distinguishes columns with the same displayed model name. */
  columnDetail?: string;
  /** The button's label when it picks a model to add. */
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
  const groups: ModelGroup[] = providers.map((provider) => ({
    id: provider,
    label: providerLabel(provider),
    ...(missing(provider)
      ? {
          note: connectionPresentation(
            missingConnectionState(
              reviewConnectionId(settings, provider),
              settings,
              dependencies,
            ),
          ).label,
          rows: [],
        }
      : { rows: providerRows(provider, value, source) }),
  }));
  const choose = (model: string, group: string) => {
    const provider = group as Provider;
    onChange({ provider, model, effort: value?.effort ?? "" });
    // The menu stays open when the new model has a thinking level to set.
    if (
      !value ||
      !thinkingLevels({ provider, model }, catalogs[provider]).length
    )
      close();
  };
  const control = {
    ref: trigger,
    "aria-haspopup": "dialog",
    "aria-expanded": open,
    disabled,
    onClick: () => setOpen(!open),
  } as const;
  return (
    <>
      {!text ? (
        <Button
          {...control}
          data-add-model=""
          size="sm"
          variant="quiet"
          className="mt-1 -ml-2"
        >
          {children}
        </Button>
      ) : (
        <Tooltip
          label={
            variant === "column" && text.full !== text.name ? text.full : null
          }
        >
          <button
            {...control}
            type="button"
            className={
              variant === "field"
                ? "ui-select-trigger flex w-full min-w-0 items-center justify-between gap-2 text-left"
                : "review-grid-model"
            }
            aria-label={
              columnDetail
                ? `${text.full} · ${columnDetail}`
                : `${label}: ${[text.full, text.thinking].filter(Boolean).join(" · ")}`
            }
            data-model-column={column}
          >
            {variant === "field" ? (
              <>
                <span className="min-w-0 truncate">
                  {[text.full, text.thinking].filter(Boolean).join(" · ")}
                </span>
                <Icon
                  size="sm"
                  name="chevron-down"
                  className="shrink-0 text-ink-muted"
                />
              </>
            ) : (
              <>
                <span>{text.name}</span>
                {(columnDetail || text.thinking) && (
                  <small>{columnDetail || text.thinking}</small>
                )}
              </>
            )}
          </button>
        </Tooltip>
      )}
      <Popover
        open={open && !disabled}
        onClose={() => setOpen(false)}
        anchorRef={trigger}
        label={label}
        align={value ? "end" : "start"}
        offset={4}
        width={360}
      >
        <ModelRows
          groups={groups}
          selected={value && { group: value.provider, value: value.model }}
          onChange={choose}
        />
        {value && levels.length > 0 && (
          <div className="border-t border-line px-3 py-2.5">
            <ThinkingRow
              value={value.effort}
              levels={levels}
              loaded={!!catalogs[value.provider]}
              unset={needsThinking(value, review) ? null : { label: "Default" }}
              onChange={(effort) => onChange({ ...value, effort })}
            />
          </div>
        )}
      </Popover>
    </>
  );
}
