// Applied criteria stay visible outside the popover, including on an empty
// result. Search stays in the same input while its debounced request runs.
import { useRef, useState } from "react";
import {
  AUTOMATION_STATUS_GROUPS,
  AUTOMATION_TYPES,
} from "../../lib/automationClient";
import type { AutomationView } from "../../lib/router";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import Popover from "../../ui/Popover";
import Select from "../../ui/Select";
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
        <input
          ref={input}
          className="ui-input"
          aria-label={search}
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
            <div key={key} className="grid min-w-0 gap-1">
              {name}
              <Select
                label={name}
                size="sm"
                value={filters[key]}
                onChange={(value) => update(key, value)}
                options={[
                  { value: "", label: all },
                  ...options.map(({ id, label }) => ({ value: id, label })),
                ]}
              />
            </div>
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
