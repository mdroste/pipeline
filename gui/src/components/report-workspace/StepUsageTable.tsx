/** The Details tab's "Time and usage by step" table. Rows, groups, and
 * totals come from lib/stepUsageTable; this component only lays them out. */
import Tooltip from "../../ui/Tooltip";
import { formatRunDuration, type RunProvenance } from "../../lib/runProvenance";
import { formatClock } from "../../lib/format";
import type { PipelineReport } from "../../lib/reviewTypes";
import {
  buildUsageTable,
  compactCount,
  type UsageCounts,
  type UsageRow,
} from "../../lib/stepUsageTable";

const HEAD = "px-3 py-2 font-medium whitespace-nowrap";
const NUM = "px-3 py-2 text-right tabular-nums whitespace-nowrap";

/** A compact count with the exact number on hover; a dash when unreported.
 * Screen readers hear the exact number instead of the rounded one. */
function Count({ value }: { value?: number }) {
  if (value === undefined) return <>—</>;
  const compact = compactCount(value);
  const exact = value.toLocaleString();
  if (compact === exact) return <span title={exact}>{compact}</span>;
  return (
    <>
      <span aria-hidden="true" title={exact}>
        {compact}
      </span>
      <span className="sr-only">{exact}</span>
    </>
  );
}

function Counts({
  row,
  showCacheWrite,
  usage,
}: {
  row: UsageCounts & { longContext?: boolean };
  showCacheWrite: boolean;
  /** False for a row that called no model, such as local extraction or a
   * Pipeline check: its usage cells stay empty. */
  usage: boolean;
}) {
  const cells: [string, number | undefined][] = [
    ["requests", row.requests],
    ["tools", row.tools],
    ["uncached", row.uncached],
    ["cached", row.cached],
    ...(showCacheWrite
      ? [["cache write", row.cacheWrite] as [string, number | undefined]]
      : []),
  ];
  return (
    <>
      <td className={NUM}>{row.seconds ? formatClock(row.seconds) : "—"}</td>
      {cells.map(([name, value]) => (
        <td key={name} className={NUM}>
          {usage && <Count value={value} />}
        </td>
      ))}
      <td className={NUM}>
        {usage && <Count value={row.peak} />}
        {row.longContext && (
          <span className="block text-ui-meta font-medium text-warning">
            Long-context API rate
          </span>
        )}
      </td>
      <td className={NUM}>{usage && <Count value={row.output} />}</td>
    </>
  );
}

function ModelCell({ row }: { row: UsageRow }) {
  if (!row.model) return <td className="px-3 py-2" />;
  return (
    <td
      className="max-w-60 truncate px-3 py-2"
      title={[row.model, row.provider].filter(Boolean).join(" · ")}
    >
      {[row.model, row.provider].filter(Boolean).join(" · ")}
    </td>
  );
}

export default function StepUsageTable({
  provenance,
  report,
}: {
  provenance: RunProvenance;
  report?: PipelineReport;
}) {
  const table = buildUsageTable(provenance, report);
  const columns = table.showCacheWrite ? 10 : 9;
  const labelled = table.groups.length > 1;
  const took = provenance.duration_secs;
  const timing =
    table.modelSeconds && took
      ? `Model calls ran for ${formatRunDuration(table.modelSeconds)} in total${
          table.modelSeconds > took ? ", mostly in parallel" : ""
        }; the review took ${formatRunDuration(took)}.`
      : "";
  const input = table.showCacheWrite
    ? "Uncached, cached, and cache-write tokens make up the total input."
    : "Uncached plus cached is the total input.";

  return (
    <section aria-labelledby="step-usage-heading" className="mt-9">
      <h3
        id="step-usage-heading"
        className="text-ui-body font-semibold text-ink"
      >
        Time and usage by step
      </h3>
      <p className="mt-1 text-ui-meta text-ink-muted">
        {timing} {input}
      </p>
      <div className="mt-3 overflow-x-auto">
        <table className="w-full min-w-[48rem] border-collapse text-left text-ui-label">
          <thead className="border-b border-line text-ui-meta text-ink-muted">
            <tr>
              <th scope="col" className={HEAD}>
                Step
              </th>
              <th scope="col" className={HEAD}>
                Model
              </th>
              <th scope="col" className={`${HEAD} text-right`}>
                Time
              </th>
              <th scope="col" className={`${HEAD} text-right`}>
                Requests
              </th>
              <th scope="col" className={`${HEAD} text-right`}>
                Tools
              </th>
              <th scope="col" className={`${HEAD} text-right`}>
                Uncached
              </th>
              <th scope="col" className={`${HEAD} text-right`}>
                Cached
              </th>
              {table.showCacheWrite && (
                <th scope="col" className={`${HEAD} text-right`}>
                  Cache write
                </th>
              )}
              <th scope="col" className={`${HEAD} text-right`}>
                <Tooltip label="The largest single request">
                  <span tabIndex={0} className="rounded-sm">
                    Peak input
                  </span>
                </Tooltip>
              </th>
              <th scope="col" className={`${HEAD} text-right`}>
                Output
              </th>
            </tr>
          </thead>
          {table.groups.length ? (
            table.groups.map((group, index) => (
              <tbody
                key={group.id}
                className={`text-ink-muted ${index ? "border-t border-line" : ""}`}
              >
                {labelled && (
                  <tr>
                    <th
                      scope="rowgroup"
                      colSpan={columns}
                      className="px-3 pb-1 pt-3 text-left text-ui-meta font-medium text-ink-muted"
                    >
                      {group.label}
                    </th>
                  </tr>
                )}
                {group.rows.map((row, rowIndex) => (
                  <tr
                    key={row.key}
                    className={`hover:bg-sunken ${rowIndex ? "border-t border-line" : ""}`}
                  >
                    <th scope="row" className="px-3 py-2 font-normal text-ink">
                      {row.label}
                    </th>
                    <ModelCell row={row} />
                    <Counts
                      row={row}
                      showCacheWrite={table.showCacheWrite}
                      usage={!!row.model}
                    />
                  </tr>
                ))}
              </tbody>
            ))
          ) : (
            <tbody>
              <tr>
                <td
                  colSpan={columns}
                  className="px-3 py-5 text-center text-ink-muted"
                >
                  No token usage was reported for this review.
                </td>
              </tr>
            </tbody>
          )}
          <tfoot className="border-t border-line font-semibold text-ink">
            <tr>
              <th scope="row" className="px-3 py-2">
                Total
              </th>
              <td className="px-3 py-2" />
              <Counts
                row={table.total}
                showCacheWrite={table.showCacheWrite}
                usage
              />
            </tr>
          </tfoot>
        </table>
      </div>
      <p className="mt-2 text-ui-meta text-ink-muted">
        Hover a number for the exact count. A dash means the model service or
        the saved review did not report it.
        {!provenance.usage_matches_total &&
          " Totals may include setup and reused results that cannot be assigned to a step."}
      </p>
    </section>
  );
}
