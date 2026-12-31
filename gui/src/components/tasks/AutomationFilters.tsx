// Applied criteria stay visible outside the popover, including on an empty
// result. Search stays in the same input while its debounced request runs.
import { useRef, useState } from "react";
import {
  AUTOMATION_STATUS_GROUPS,
  AUTOMATION_TYPES,
} from "../../lib/automationClient";
import type { AutomationView } from "../../lib/router";
import Button from "../../ui/Button";
import Field from "../../ui/Field";
import { Icon } from "../../ui/icons";
import Popover from "../../ui/Popover";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import type { Filters } from "./useAutomationFilters";

export default function AutomationFilters({
  view,
  projects,
  filters,
  update,
  clear,
}: {
  view: AutomationView;
  projects: { id: string; name: string }[];
  filters: Filters;
  update: (key: keyof Filters, value: string) => void;
  clear: () => void;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const schedules = view === "scheduled";
  const search = schedules ? "Search schedules" : "Search automations";
  const label = schedules ? "Filter schedules" : "Filter automations";
  const fields = [
    {
      key: "project",
      name: "Project",
      all: "All projects",
      options: projects.map(({ id, name }) => ({ id, label: name })),
    },
    {
      key: "kind",
      name: "Automation type",
      all: "All types",
      options: AUTOMATION_TYPES,
    },
    {
      key: "state",
      name: "Automation status",
      all: "All statuses",
      options: schedules
        ? [
            { id: "enabled", label: "Enabled" },
            { id: "paused", label: "Paused" },
          ]
        : AUTOMATION_STATUS_GROUPS[view],
    },
  ] as const;
  const choices = fields.filter((item) => !schedules || item.key !== "kind");
  const applied = choices.filter((item) => filters[item.key]);
  const reset = (
    <Button
      size="sm"
      variant="link"
      onClick={() => {
        clear();
        input.current?.focus();
      }}
    >
      Clear filters
    </Button>
  );
  return (
    <>
      <div className="task-filter-tools" role="search" aria-label={label}>
        <TextField
          ref={input}
          label={search}
          hideLabel
          className="min-w-0 max-w-80 flex-[1_1_10rem]"
          inputClassName="ui-input--sm"
          placeholder={search + "…"}
          value={filters.query}
          onChange={(e) => update("query", e.target.value)}
        />
        <Button
          size="sm"
          ref={button}
          aria-haspopup="dialog"
          aria-expanded={open}
          onClick={() => setOpen((value) => !value)}
        >
          Filters <Icon name="chevron-down" size="sm" />
        </Button>
        <Popover
          open={open}
          anchorRef={button}
          onClose={() => setOpen(false)}
          label={label}
          width={272}
          align="end"
          className="grid gap-3 p-3 text-ui-label"
        >
          {choices.map(({ key, name, all, options }) => (
            <Field key={key} label={name}>
              {(field) => (
                <Select
                  id={field.id}
                  label={name}
                  labelledBy={field.labelId}
                  size="sm"
                  className="ui-field-control"
                  value={filters[key]}
                  onChange={(value) => update(key, value)}
                  options={[
                    { value: "", label: all },
                    ...options.map(({ id, label }) => ({ value: id, label })),
                  ]}
                />
              )}
            </Field>
          ))}
        </Popover>
        {filters.query && !applied.length && reset}
      </div>
      {applied.length > 0 && (
        <div className="task-filter-summary">
          {applied.map(({ key, name, options }) => {
            const value =
              options.find((item) => item.id === filters[key])?.label ??
              filters[key];
            return (
              <Button
                key={key}
                size="sm"
                className="max-w-full"
                aria-label={`Remove ${name.toLowerCase()} filter, ${value}`}
                onClick={() => {
                  update(key, "");
                  button.current?.focus();
                }}
              >
                <span className="truncate">{value}</span>{" "}
                <Icon name="close" size="sm" />
              </Button>
            );
          })}
          {reset}
        </div>
      )}
    </>
  );
}
