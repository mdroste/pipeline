import { useId } from "react";
export default function CollectionToolbar({
  label,
  query,
  onQuery,
  filter,
  onFilter,
  filters,
  count,
  more,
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
  onAdd: () => void;
}) {
  const id = useId();
  return (
    <div
      className="flex flex-wrap items-center gap-2"
      role="group"
      aria-label={`${label} controls`}
    >
      <input
        type="search"
        className="ui-input min-w-0 flex-1"
        aria-label={`Search ${label.toLowerCase()}`}
        placeholder={`Search ${label.toLowerCase()}…`}
        value={query}
        onChange={(e) => onQuery(e.target.value)}
      />
      <label htmlFor={id} className="sr-only">
        {label} filter
      </label>
      <select
        id={id}
        className="ui-input !w-auto"
        value={filter}
        onChange={(e) => onFilter(e.target.value)}
      >
        {filters.map((f) => (
          <option key={f.value} value={f.value}>
            {f.label}
          </option>
        ))}
      </select>
      <span className="text-ui-meta text-ink-muted" role="status">
        {count}
        {more ? "+" : ""} {count === 1 ? "item" : "items"}
      </span>
      <button className="ui-button" onClick={onAdd}>
        Add {label === "Notes" ? "note" : "action item"}
      </button>
    </div>
  );
}
