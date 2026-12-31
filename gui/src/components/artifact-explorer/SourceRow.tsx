// One row of a sources list, with the count of what it opens.
export default function SourceRow({
  selected,
  label,
  count,
  onClick,
}: {
  selected: boolean;
  label: string;
  count?: number;
  onClick: () => void;
}) {
  return (
    <li>
      <button
        type="button"
        onClick={onClick}
        aria-current={selected ? "page" : undefined}
        className={`flex w-full items-baseline gap-2 rounded-ui-xs px-2 py-1.5 text-left text-ui-label transition-colors ${
          selected ? "ui-selected" : "text-ink-muted hover:bg-hover"
        }`}
      >
        <span className="min-w-0 flex-1 truncate" title={label}>
          {label}
        </span>
        {count !== undefined && (
          <span className="shrink-0 text-ui-meta font-normal tabular-nums text-ink-muted">
            {count}
          </span>
        )}
      </button>
    </li>
  );
}
