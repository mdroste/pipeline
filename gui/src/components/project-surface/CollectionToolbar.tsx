import type { ReactNode } from "react";
import { Button, Select, TextField } from "../../ui";
export default function CollectionToolbar({
  label,
  query,
  onQuery,
  filter,
  onFilter,
  filters,
  count,
  more,
  action,
  onAdd,
}: {
  label: string;
  query: string;
  onQuery: (value: string) => void;
  filter: string;
  onFilter: (value: string) => void;
  filters: Array<{ value: string; label: string }>;
  count: number;
  more?: boolean;
  /** A quieter action for the whole list, before Add. */
  action?: ReactNode;
  onAdd: () => void;
}) {
  return (
    <div
      className="flex flex-wrap items-center gap-2"
      role="group"
      aria-label={`${label} controls`}
    >
      <TextField
        hideLabel
        type="search"
        className="min-w-0 flex-1"
        label={`Search ${label.toLowerCase()}`}
        placeholder={`Search ${label.toLowerCase()}…`}
        value={query}
        onChange={(e) => onQuery(e.target.value)}
      />
      <Select
        label={`${label} filter`}
        value={filter}
        onChange={onFilter}
        options={filters}
      />
      <span className="text-ui-meta text-ink-muted" role="status">
        {count}
        {more ? "+" : ""} {count === 1 ? "item" : "items"}
      </span>
      {action}
      <Button onClick={onAdd}>
        Add {label === "Notes" ? "note" : "action item"}
      </Button>
    </div>
  );
}
