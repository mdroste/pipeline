// Response coverage: each referee comment, whether it has a reply, and where
// in the paper the change for it landed. Read from the response records and
// the edits applied for them; nothing here is typed in.

import {
  COVERAGE_LABEL,
  type ResponseCoverage,
} from "../../../lib/project-map/responses";
import type { OverviewAction } from "../../../lib/project-overview/types";
import "./ProjectTools.css";

const SHOWN = 8;
const TONE = {
  none: "attention",
  drafted: undefined,
  addressed: "ok",
  rejected: undefined,
  deferred: undefined,
} as const;

export default function OverviewResponses({
  coverage,
  onAction,
}: {
  coverage: ResponseCoverage;
  onAction: (action: OverviewAction) => void;
}) {
  const { rows, unanswered, unplaced } = coverage;
  if (!rows.length) return null;
  const addressed = rows.filter((row) => row.state === "addressed").length;
  // Comments with no reply first, then in the referee's order.
  const shown = [
    ...rows.filter((row) => row.state === "none"),
    ...rows.filter((row) => row.state !== "none"),
  ].slice(0, SHOWN);
  const open = (id?: string) =>
    onAction({
      kind: "tab",
      label: "Responses",
      tab: "responses",
      targetId: id,
    });
  return (
    <section
      className="overview-card map-responses"
      aria-label="Response coverage"
    >
      <div className="overview-card-heading">
        <h2>
          Responses
          <span className="map-heading-meta">
            {addressed} of {rows.length} addressed
            {unanswered ? ` · ${unanswered} with no reply` : ""}
          </span>
        </h2>
        <button
          type="button"
          className="project-home-link"
          onClick={() => open()}
        >
          {rows.length > shown.length ? `All ${rows.length} →` : "Open →"}
        </button>
      </div>
      <ul className="map-list">
        {shown.map((row) => (
          <li key={row.id} data-tone={TONE[row.state]}>
            <div>
              <button
                type="button"
                className="map-list-name"
                onClick={() => open(row.id)}
              >
                {row.number || "Comment"}
              </button>
              <span className="map-list-tag" data-state={row.state}>
                {COVERAGE_LABEL[row.state]}
              </span>
            </div>
            <small>{row.text}</small>
            {row.landed.length > 0 && (
              <small className="map-list-landed">
                Changed {row.landed.join(", ")}
              </small>
            )}
          </li>
        ))}
      </ul>
      {unplaced > 0 && (
        <p className="overview-meta">
          {unplaced === 1
            ? "One addressed comment has"
            : `${unplaced} addressed comments have`}{" "}
          no applied edit recorded, so where the change landed is not known.
        </p>
      )}
    </section>
  );
}
