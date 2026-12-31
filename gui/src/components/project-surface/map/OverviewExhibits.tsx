// Overview's short summary of the paper's tables and figures, shown while one
// needs a look: those first, each a way into its details. The full list, with
// filters, sources and numbers, is the Tables and figures view; there is no
// second one.
import {
  contactSheet,
  exhibitFile,
  exhibitName,
  exhibitSummary,
  fileName,
  needsLook,
  producerOf,
  STATE_LABEL,
  stateTone,
} from "../../../lib/project-map/derive";
import type { ProjectMap } from "../../../lib/project-map/types";
import type { OverviewAction } from "../../../lib/project-overview/types";
import {
  OverviewLine,
  OverviewSection,
  SECTION_ROWS,
} from "../overview/OverviewSection";

export default function OverviewExhibits({
  map,
  onAction,
}: {
  map: ProjectMap;
  onAction: (action: OverviewAction) => void;
}) {
  if (!map.exhibits.some(needsLook)) return null;
  // Paper order, except that one needing a look is never left out.
  const shown = contactSheet(map, SECTION_ROWS);
  const open = (id?: string) =>
    onAction({
      kind: "tab",
      label: "Tables and figures",
      tab: "exhibits",
      targetId: id,
    });
  return (
    <OverviewSection
      title="Tables and figures"
      label="Tables and figures"
      meta={exhibitSummary(map)}
      seeAll={{ label: "All tables and figures", onClick: () => open() }}
      className="map-exhibits"
    >
      {shown.map((exhibit) => {
        const producer = producerOf(exhibit);
        const file = exhibitFile(exhibit);
        const source = producer
          ? `${fileName(producer.script)}:${producer.line}`
          : file
            ? file.path
            : `${fileName(exhibit.path)}:${exhibit.line}`;
        const tone = stateTone(exhibit.state.state);
        return (
          <OverviewLine
            key={exhibit.id}
            icon={exhibit.kind === "figure" ? "image" : "table"}
            text={
              <>
                <strong>{exhibitName(exhibit)}</strong>{" "}
                <span className="ov-line-source">{source}</span>
              </>
            }
            title={exhibit.caption ?? exhibit.label ?? undefined}
            meta={STATE_LABEL[exhibit.state.state]}
            tone={
              tone === "attention" || tone === "error" ? "attention" : undefined
            }
            onClick={() => open(exhibit.id)}
          />
        );
      })}
    </OverviewSection>
  );
}
