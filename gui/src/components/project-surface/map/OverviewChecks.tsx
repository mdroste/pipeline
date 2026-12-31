import Badge from "../../../ui/Badge";
import { Icon } from "../../../ui/icons";
import {
  attentionFirst,
  checkTone,
  type MapTone,
} from "../../../lib/project-map/derive";
import { plural } from "../../../lib/format";
import type { MapCheck, ProjectChecks } from "../../../lib/project-map/types";
import type { OverviewAction } from "../../../lib/project-overview/types";
import {
  OverviewLine,
  OverviewSection,
  SECTION_ROWS,
} from "../overview/OverviewSection";

/** A tick when it holds, a dot when it needs a look, a ring otherwise. */
export function ToneMark({ tone }: { tone: MapTone }) {
  return tone === "ok" ? (
    <Icon name="check" className="map-check-mark ui-status--ok" />
  ) : (
    <span className="map-check-mark">
      {tone === "idle" ? (
        <i aria-hidden="true" className="map-check-ring ui-status--idle" />
      ) : (
        <Badge kind={tone} label="" />
      )}
    </span>
  );
}

/** The mark before a check. */
export const CheckMark = ({ status }: { status: MapCheck["status"] }) => (
  <ToneMark tone={checkTone(status)} />
);

export const CHECK_STATUS_LABEL: Record<MapCheck["status"], string> = {
  pass: "Holds",
  attention: "Needs a look",
  info: "For information",
  unknown: "Couldn’t be checked",
};

/**
 * Overview's short summary of the checks, shown while one needs a look: those
 * first, each a way to its evidence. The full list is the Checks view; there
 * is no second one.
 */
export default function OverviewChecks({
  checks,
  onAction,
}: {
  checks: ProjectChecks | null;
  onAction: (action: OverviewAction) => void;
}) {
  const rows = attentionFirst(checks?.checks ?? []);
  const needs = rows.filter((check) => check.status === "attention").length;
  if (!needs) return null;
  const open = (id?: string) =>
    onAction({ kind: "tab", label: "Checks", tab: "checks", targetId: id });
  return (
    <OverviewSection
      title="Checks"
      meta={`${plural(needs, "needs", "need")} a look`}
      seeAll={{ label: "All checks", onClick: () => open() }}
      className="map-checks"
    >
      {rows.slice(0, SECTION_ROWS).map((check) => (
        <OverviewLine
          key={check.id}
          text={
            <>
              <CheckMark status={check.status} />
              <span>{check.title}</span>
            </>
          }
          title={check.detail}
          meta={CHECK_STATUS_LABEL[check.status]}
          tone={check.status === "attention" ? "attention" : undefined}
          onClick={() => open(check.id)}
        />
      ))}
    </OverviewSection>
  );
}
