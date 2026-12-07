import {
  behindPrompt,
  contactSheet,
  coverageSentence,
  exhibitFile,
  exhibitName,
  exhibitSummary,
  fileName,
  mapCounts,
  producerOf,
} from "../../../lib/project-map/derive";
import type { ProjectMap } from "../../../lib/project-map/types";
import type { OverviewAction } from "../../../lib/project-overview/types";
import ExhibitGlyph, { ExhibitStateBadge } from "./ExhibitGlyph";

/** How many exhibits the Overview shows before pointing at the full list. */
const SHEET = 8;

/** The paper's tables and figures as a contact sheet, each with its state. */
export default function OverviewExhibits({
  map,
  onAction,
}: {
  map: ProjectMap;
  onAction: (action: OverviewAction) => void;
}) {
  if (!map.exhibits.length) return null;
  const shown = contactSheet(map, SHEET);
  const behind = mapCounts(map).behind;
  const open = (id?: string) =>
    onAction({
      kind: "tab",
      label: "Tables & figures",
      tab: "exhibits",
      targetId: id,
    });
  return (
    <section
      className="overview-card map-exhibits"
      aria-label="Tables and figures"
    >
      <div className="overview-card-heading">
        <h2>
          Tables &amp; figures
          <span className="map-heading-meta">{exhibitSummary(map)}</span>
        </h2>
        <button
          type="button"
          className="project-home-link"
          onClick={() => open()}
        >
          {map.exhibits.length > shown.length
            ? `All ${map.exhibits.length} →`
            : "Open →"}
        </button>
      </div>
      <ul className="map-sheet">
        {shown.map((exhibit) => {
          const producer = producerOf(exhibit);
          const file = exhibitFile(exhibit);
          return (
            <li key={exhibit.id}>
              <button
                type="button"
                className="map-tile"
                onClick={() => open(exhibit.id)}
              >
                <span className="map-thumb">
                  <ExhibitGlyph kind={exhibit.kind} />
                </span>
                <span className="map-tile-head">
                  <strong>{exhibitName(exhibit)}</strong>
                  <ExhibitStateBadge state={exhibit.state.state} />
                </span>
                <span className="map-tile-caption">
                  {exhibit.caption ?? exhibit.label ?? "No caption"}
                </span>
                <span className="map-mono map-tile-source">
                  {producer
                    ? `${fileName(producer.script)}:${producer.line}`
                    : file
                      ? file.path
                      : `${fileName(exhibit.path)}:${exhibit.line}`}
                </span>
              </button>
            </li>
          );
        })}
      </ul>
      <div className="overview-card-footer map-sheet-footer">
        <span className="overview-meta">{coverageSentence(map)}</span>
        {behind > 0 && (
          <button
            type="button"
            className="project-home-link"
            onClick={() =>
              onAction({
                kind: "ask",
                label: "Ask",
                prompt: behindPrompt(map),
              })
            }
          >
            Ask about the {behind} behind →
          </button>
        )}
      </div>
    </section>
  );
}
