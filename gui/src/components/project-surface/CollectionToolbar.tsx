import { useRef, type ReactNode, type Ref } from "react";
import { Button, Select, TextField } from "../../ui";
import "./ProjectCollections.css";

export default function CollectionToolbar({
  label,
  query,
  onQuery,
  filter,
  defaultFilter,
  onFilter,
  filters,
  count,
  more,
  action,
  onAdd,
  addRef,
  composing,
}: {
  label: string;
  query: string;
  onQuery: (value: string) => void;
  filter: string;
  defaultFilter: string;
  onFilter: (value: string) => void;
  filters: Array<{ value: string; label: string }>;
  count: number;
  more?: boolean;
  /** Secondary actions for the list, after Add. */
  action?: ReactNode;
  onAdd: () => void;
  addRef: Ref<HTMLButtonElement>;
  composing: boolean;
}) {
  const search = useRef<HTMLInputElement>(null);
  const filtered = Boolean(query) || filter !== defaultFilter;
  // Announced only once a search or filter has changed the list, not on opening.
  const changed = useRef(false);
  if (filtered) changed.current = true;
  return (
    <div
      className="project-collection-toolbar"
      role="group"
      aria-label={`${label} controls`}
    >
      <TextField
        ref={search}
        hideLabel
        type="search"
        className="min-w-0 flex-[1_1_8rem]"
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
      <span className="sr-only" role="status">
        {changed.current &&
          `${count}${more ? "+" : ""} ${count === 1 && !more ? "item" : "items"}`}
      </span>
      {filtered && (
        <Button
          size="sm"
          variant="link"
          onClick={() => {
            onQuery("");
            onFilter(defaultFilter);
            search.current?.focus();
          }}
        >
          Clear filters
        </Button>
      )}
      <Button ref={addRef} aria-expanded={composing} onClick={onAdd}>
        Add {label === "Notes" ? "note" : "action item"}
      </Button>
      {action}
    </div>
  );
}
