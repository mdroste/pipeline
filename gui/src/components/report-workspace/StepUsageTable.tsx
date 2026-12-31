/** The Details tab's "Time and usage by step" table. Rows, groups, and
 * totals come from lib/stepUsageTable; this component only lays them out. */
import EmptyState from "../../ui/EmptyState";
import SectionHeading from "../../ui/SectionHeading";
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

/** A dash for what the model service or the saved review did not report. */
const NOT_REPORTED = <span title="Not reported">—</span>;

/** A compact count with the exact number on hover; a dash when unreported.
 * Screen readers hear the exact number instead of the rounded one. */
function Count({ value }: { value?: number }) {
  if (value === undefined) return NOT_REPORTED;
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
  timing,
}: {
  row: UsageCounts & { longContext?: boolean };
  showCacheWrite: boolean;
  /** False for a row that called no model, such as local extraction or a
   * Pipeline check: its usage cells stay empty. */
  usage: boolean;
  /** How the time compares with the review's own, for the total. */
  timing?: string;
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
      <td className="num">
        {!row.seconds ? (
          NOT_REPORTED
        ) : timing ? (
          <Tooltip label={timing}>
            <span tabIndex={0} className="rounded-ui-xs">
              {formatClock(row.seconds)}
            </span>
          </Tooltip>
        ) : (
          formatClock(row.seconds)
        )}
      </td>
      {cells.map(([name, value]) => (
        <td key={name} className="num">
          {usage && <Count value={value} />}
        </td>
      ))}
      <td className="num">
        {usage && <Count value={row.peak} />}
        {row.longContext && (
          <span className="block text-ui-meta font-medium text-warning">
            Long-context API rate
          </span>
        )}
      </td>
      <td className="num">{usage && <Count value={row.output} />}</td>
    </>
  );
}

function ModelCell({ row }: { row: UsageRow }) {
  if (!row.model) return <td />;
  return (
    <td
      className="max-w-60 truncate"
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
        }. The review took ${formatRunDuration(took)}.`
      : undefined;

  return (
    <section aria-labelledby="step-usage-heading" className="mt-9">
      <SectionHeading level={3} id="step-usage-heading">
        Time and usage by step
      </SectionHeading>
      <div className="mt-3 overflow-x-auto">
        <table className="ui-table min-w-[48rem]">
          <thead>
            <tr>
              <th scope="col">Step</th>
              <th scope="col">Model</th>
              <th scope="col" className="num">
                Time
              </th>
              <th scope="col" className="num">
                Requests
              </th>
              <th scope="col" className="num">
                Tools
              </th>
              <th scope="col" className="num">
                Uncached
              </th>
              <th scope="col" className="num">
                Cached
              </th>
              {table.showCacheWrite && (
                <th scope="col" className="num">
                  Cache write
                </th>
              )}
              <th scope="col" className="num">
                <Tooltip label="The largest single request">
                  <span tabIndex={0} className="rounded-ui-xs">
                    Peak input
                  </span>
                </Tooltip>
              </th>
              <th scope="col" className="num">
                Output
              </th>
            </tr>
          </thead>
          {table.groups.length ? (
            table.groups.map((group) => (
              <tbody key={group.id} className="text-ink-muted">
                {labelled && (
                  <tr>
                    <th
                      scope="rowgroup"
                      colSpan={columns}
                      className="pt-4 text-ui-meta font-medium"
                    >
                      {group.label}
                    </th>
                  </tr>
                )}
                {group.rows.map((row) => (
                  <tr key={row.key}>
                    <th scope="row" className="text-ink">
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
                <td colSpan={columns}>
                  <EmptyState
                    compact
                    title="No token usage was reported for this review."
                  />
                </td>
              </tr>
            </tbody>
          )}
          <tfoot className="font-semibold text-ink">
            <tr>
              <th scope="row">Total</th>
              <td />
              <Counts
                row={table.total}
                showCacheWrite={table.showCacheWrite}
                usage
                timing={timing}
              />
            </tr>
          </tfoot>
        </table>
      </div>
      {(table.rowsExceedTotal || !provenance.usage_matches_total) && (
        <p className="mt-2 text-ui-meta text-warning">
          {table.rowsExceedTotal
            ? "Steps reused from an earlier review show what they used there. The total counts only this review."
            : "Totals may include setup that cannot be assigned to a step."}
        </p>
      )}
    </section>
  );
}
