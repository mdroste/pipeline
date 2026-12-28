// Overview's short summary of response coverage: referee comments with no
// reply first, each a way into the Responses view, which holds the full list
// and the replies. Read from the response records and the edits applied for
// them; nothing here is typed in.

import {
  COVERAGE_LABEL,
  type ResponseCoverage,
} from "../../../lib/project-map/responses";
import type { OverviewAction } from "../../../lib/project-overview/types";
import {
  OverviewLine,
  OverviewSection,
  SECTION_ROWS,
} from "../overview/OverviewSection";

export default function OverviewResponses({
  coverage,
  onAction,
}: {
  coverage: ResponseCoverage;
  onAction: (action: OverviewAction) => void;
}) {
  const { rows, unanswered } = coverage;
  if (!rows.length) return null;
  const addressed = rows.filter((row) => row.state === "addressed").length;
  // Comments with no reply first, then in the referee's order.
  const shown = [
    ...rows.filter((row) => row.state === "none"),
    ...rows.filter((row) => row.state !== "none"),
  ].slice(0, SECTION_ROWS);
  const open = (id?: string) =>
    onAction({
      kind: "tab",
      label: "Responses",
      tab: "responses",
      targetId: id,
    });
  return (
    <OverviewSection
      title="Responses"
      label="Response coverage"
      meta={`${addressed} of ${rows.length} addressed${
        unanswered ? ` · ${unanswered} with no reply` : ""
      }`}
      seeAll={{ label: "All responses", onClick: () => open() }}
      className="map-responses"
    >
      {shown.map((row) => (
        <OverviewLine
          key={row.id}
          text={
            <>
              <strong>{row.number || "Comment"}</strong> {row.text}
            </>
          }
          title={
            row.landed.length
              ? `${row.text} · Changed ${row.landed.join(", ")}`
              : row.text
          }
          meta={COVERAGE_LABEL[row.state]}
          tone={row.state === "none" ? "attention" : undefined}
          onClick={() => open(row.id)}
        />
      ))}
    </OverviewSection>
  );
}
