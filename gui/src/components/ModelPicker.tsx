import { useRef, useState } from "react";
import Popover from "../ui/Popover";
import { Icon } from "../ui/icons";
import WorkspaceModelList from "./WorkspaceModelList";
import type { ModelCatalog } from "../lib/reviewModelTypes";
import { localModelLabel } from "../lib/localModels";
import { PROVIDER_LABELS, type Provider } from "../lib/providers";

/** The compact catalog presenter shared by settings, reviews and comparisons. */
export default function ModelPicker({
  label,
  value,
  catalog,
  automaticLabel = "Automatic",
  disabled = false,
  onChange,
  prefix = "",
  automaticValue = "",
  savedLabel,
}: {
  savedLabel?: string;
  label: string;
  value: string;
  catalog?: ModelCatalog;
  automaticLabel?: string;
  disabled?: boolean;
  onChange: (value: string) => void;
  prefix?: string;
  automaticValue?: string;
}) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const model =
    value === automaticValue
      ? ""
      : value.startsWith(prefix)
        ? value.slice(prefix.length)
        : value;
  const options = (catalog?.models ?? []).filter((item) => !item.deprecated);
  const selected = options.find((item) => item.id === model);
  const unknown = !!model && !!catalog && !selected;
  return (
    <>
      <button
        ref={trigger}
        type="button"
        role="combobox"
        aria-label={label}
        aria-haspopup="listbox"
        aria-expanded={open}
        disabled={disabled}
        onClick={() => setOpen(!open)}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            setOpen(true);
          }
        }}
        className="ui-select-trigger flex min-w-0 w-full items-center justify-between gap-2"
      >
        <span className="truncate">
          {selected?.display_name ||
            savedLabel ||
            localModelLabel(model) ||
            automaticLabel}
          {unknown && !savedLabel ? " · Unavailable" : ""}
        </span>
        <Icon name="chevron-down" className="h-3.5 w-3.5 shrink-0" />
      </button>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={trigger}
        label={label}
        width={360}
      >
        <WorkspaceModelList
          models={options.map((item) => ({
            id: item.id,
            model: item.id,
            displayName: item.display_name || item.id,
            description: item.description,
            isDefault: item.is_default,
            defaultReasoningEffort: item.default_effort || "",
            supportedReasoningEfforts: [],
          }))}
          model={model}
          savedModelLabel={savedLabel}
          automaticLabel={automaticLabel}
          provider={
            PROVIDER_LABELS[catalog?.provider as Provider] || "selected"
          }
          disabled={disabled}
          unknownModel={unknown}
          onChange={(next) => {
            onChange(next ? prefix + next : automaticValue);
            setOpen(false);
            trigger.current?.focus();
          }}
        />
      </Popover>
    </>
  );
}
