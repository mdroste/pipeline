import Badge from "../../../ui/Badge";
import { STATE_LABEL, stateTone } from "../../../lib/project-map/derive";
import type { ExhibitState } from "../../../lib/project-map/types";

/**
 * A stand-in drawing for a table or a figure. It says which kind it is and
 * nothing about its contents: the file itself is opened from the row.
 */
export default function ExhibitGlyph({ kind }: { kind: "figure" | "table" }) {
  return (
    <svg
      className="map-glyph"
      viewBox="0 0 64 40"
      aria-hidden="true"
      focusable="false"
    >
      {kind === "table" ? (
        <g stroke="currentColor" strokeLinecap="round">
          <path d="M8 7h48M8 12h48M8 34h48" strokeWidth="1" opacity="0.7" />
          {[17, 21.5, 26, 30.5].map((y) => (
            <g key={y} strokeWidth="1.6" opacity="0.38">
              <path d={`M8 ${y}h12`} />
              <path d={`M28 ${y}h6`} />
              <path d={`M40 ${y}h6`} />
              <path d={`M50 ${y}h6`} />
            </g>
          ))}
        </g>
      ) : (
        <g stroke="currentColor" fill="none" strokeLinecap="round">
          <path d="M12 6v28h44" strokeWidth="1" opacity="0.7" />
          <path
            d="M15 30l7-4 7 1 7-8 7-2 8-9"
            strokeWidth="1.4"
            strokeLinejoin="round"
            opacity="0.5"
          />
        </g>
      )}
    </svg>
  );
}

/** The exhibit's state as the app's status dot and a short label. */
export function ExhibitStateBadge({ state }: { state: ExhibitState }) {
  return <Badge kind={stateTone(state)} label={STATE_LABEL[state]} showLabel />;
}
