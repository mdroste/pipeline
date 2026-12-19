// Overview's sections, top to bottom: the one next step, what needs
// attention, where to pick up, the paper and its parts, and what changed
// since the last visit. Each shows a few rows; "See all" opens the matching
// project view, or shows the rest in place where there is none. Only the
// brief, the build status and the theory view open a panel.
import { useState } from "react";
import type { IconName } from "../../../ui/icons";
import Button from "../../../ui/Button";
import { relativeTime } from "../../../lib/time";
import { documentTypeLabel } from "../../../lib/documentTypes";
import type { PickUpTile } from "../../../lib/project-overview/pickup";
import {
  folderRows,
  outlineSummary,
  sectionRows,
} from "../../../lib/project-map/derive";
import { isResult, theorySummary } from "../../../lib/project-map/theory";
import OverviewAttention from "../OverviewAttention";
import OverviewRows from "../OverviewRows";
import { CatchUpPane } from "../map/OverviewSince";
import OverviewExhibits from "../map/OverviewExhibits";
import OverviewChecks from "../map/OverviewChecks";
import OverviewResponses from "../map/OverviewResponses";
import { OverviewLine, OverviewSection, SECTION_ROWS } from "./OverviewSection";
import type { NextStep } from "./nextStep";
import type { LayoutProps } from "./useOverviewData";

export const tileIcons: Record<PickUpTile["id"], IconName> = {
  file: "file",
  code: "code",
  paper: "manuscript",
  version: "book",
  conversation: "assistant",
};

/** The single suggested action, and the page's only primary button. */
export function NextStepRow({
  step,
  onRun,
}: {
  step: NextStep;
  onRun: () => void;
}) {
  return (
    <section className="ov-next" aria-label="Next step">
      <div className="ov-next-text">
        <span className="ov-eyebrow">Next step</span>
        <strong>{step.title}</strong>
        {step.detail && <span className="overview-meta">{step.detail}</span>}
      </div>
      <Button variant="primary" size="sm" onClick={onRun}>
        {step.button}
      </Button>
    </section>
  );
}

/** Open items after the next step; "See all" lists every one in place, with
 * search and the items set aside for later. */
export function NeedsAttention({
  model,
  act,
  skip,
}: LayoutProps & { skip?: string }) {
  const [all, setAll] = useState(false);
  const { attention, due, preferences, savePreferences } = model;
  const rest = attention.filter((row) => row.id !== skip);
  const dueRest = due.filter((row) => row.id !== skip);
  if (!rest.length) return null;
  const setAside = rest.length - dueRest.length;
  return (
    <OverviewSection
      title="Needs attention"
      count={dueRest.length}
      className="overview-decisions"
      seeAll={
        rest.length > SECTION_ROWS || setAside
          ? {
              onClick: () => setAll(!all),
              label: all ? "Show fewer" : undefined,
              expanded: all,
            }
          : undefined
      }
    >
      {all ? (
        <OverviewAttention
          rows={rest}
          preferences={preferences}
          onPreferences={savePreferences}
          onAction={act}
        />
      ) : dueRest.length ? (
        <OverviewAttention
          rows={dueRest}
          preferences={preferences}
          onPreferences={savePreferences}
          onAction={act}
          preview
        />
      ) : (
        <p className="overview-meta ov-empty-line">
          {setAside === 1
            ? "One item is set aside for later."
            : `${setAside} items are set aside for later.`}
        </p>
      )}
    </OverviewSection>
  );
}

/** Recent conversations and files, then saved documents to fill the rows. */
export function PickUp({
  model,
  project,
  act,
  resume,
  skip,
}: LayoutProps & { skip?: string }) {
  const tiles = model.tiles.filter((tile) => tile.id !== skip);
  const picks = tiles.slice(0, SECTION_ROWS);
  const documents = model.documents
    .filter(
      (doc) =>
        doc !== model.primary && !model.recentIds.includes(doc.revision!.id),
    )
    .slice(0, SECTION_ROWS - picks.length);
  if (!picks.length && !documents.length) return null;
  const seeAll = model.own.length
    ? () => project.setTab("conversations")
    : model.documents.length > documents.length + (model.primary ? 1 : 0)
      ? () => project.setTab("documents")
      : undefined;
  return (
    // The tour points at this region by name.
    <OverviewSection
      title="Pick up"
      label="Resume work"
      className="ov-pick"
      seeAll={seeAll && { onClick: seeAll }}
    >
      {picks.map((tile) => (
        <OverviewLine
          key={tile.id}
          icon={tileIcons[tile.id]}
          text={tile.title}
          title={`${tile.title} · ${tile.where}`}
          meta={
            (tile.draft ? "Unsent draft · " : "") +
            (relativeTime(tile.at) || tile.where)
          }
          onClick={() => resume(tile)}
        />
      ))}
      {documents.map((doc) => (
        <OverviewLine
          key={doc.paper.id}
          icon="manuscript"
          text={doc.paper.title}
          meta={`${documentTypeLabel(doc.paper)} · ${relativeTime(doc.revision!.capturedAt)}`}
          onClick={() =>
            act({
              kind: "document",
              label: "Read",
              revisionId: doc.revision!.id,
            })
          }
        />
      ))}
    </OverviewSection>
  );
}

/** The paper's outline: sections with open items first. "See all" lists
 * every section in the paper's order. */
export function PaperOutline({ model, act }: LayoutProps) {
  const [all, setAll] = useState(false);
  const map = model.reading.map;
  const paper = map?.paper;
  if (!map || !paper) return null;
  const rows = sectionRows(map, model.caught?.sections);
  if (!rows.length) return null;
  const flagged = rows.filter((row) => row.items.length);
  const shown = all
    ? rows
    : [...flagged, ...rows.filter((row) => !row.items.length)].slice(
        0,
        SECTION_ROWS,
      );
  const word = paper.format === "word";
  return (
    <OverviewSection
      title="Paper"
      meta={outlineSummary(map)}
      className="ov-outline"
      seeAll={
        rows.length > SECTION_ROWS
          ? {
              onClick: () => setAll(!all),
              label: all ? "Show fewer" : undefined,
              expanded: all,
            }
          : undefined
      }
    >
      {shown.map(({ section, items }) => (
        <OverviewLine
          key={section.id}
          text={
            <>
              <span className="ov-line-number">{section.number}</span>
              {section.title}
            </>
          }
          meta={items.map((item) => item.text).join(" · ") || undefined}
          tone={
            items.some(
              (item) =>
                !item.change &&
                (item.tone === "attention" || item.tone === "error"),
            )
              ? "attention"
              : undefined
          }
          onClick={() =>
            act({
              kind: "file",
              label: "Open",
              // The Files viewer shows a Word paper's text, but cannot go to a
              // paragraph.
              location: word
                ? { path: section.path }
                : { path: section.path, line: section.line },
            })
          }
        />
      ))}
    </OverviewSection>
  );
}

/** Results and proofs to reread; the full theory view opens in a panel,
 * since the project has no Theory view of its own. */
export function Theory({ model, act, open }: LayoutProps) {
  const rows = model.theory;
  if (!rows.length) return null;
  const reread = rows.filter((row) => row.reread.length);
  const shown = [
    ...reread,
    ...rows.filter((row) => !row.reread.length && isResult(row.statement)),
  ].slice(0, SECTION_ROWS);
  return (
    <OverviewSection
      title="Theory"
      meta={theorySummary(rows)}
      seeAll={{ onClick: () => open("theory") }}
    >
      {shown.map((row) => (
        <OverviewLine
          key={row.statement.id}
          text={row.name}
          meta={row.reread.length ? "Reread the proof" : undefined}
          tone={row.reread.length ? "attention" : undefined}
          onClick={() =>
            act({
              kind: "file",
              label: "Open",
              location: { path: row.statement.path, line: row.statement.line },
            })
          }
        />
      ))}
    </OverviewSection>
  );
}

/** For a folder without a paper: where the code, data and outputs are. */
export function FolderSummary({ model, project, act }: LayoutProps) {
  const map = model.reading.map;
  if (!map || map.paper || map.state === "empty") return null;
  const rows = folderRows(map);
  if (!rows.length) return null;
  return (
    <OverviewSection
      title="Folder"
      label="How Pipeline reads this folder"
      seeAll={{ onClick: () => project.setTab("files") }}
    >
      {rows.slice(0, SECTION_ROWS).map((row) => (
        <OverviewLine
          key={row.id}
          text={
            <>
              <strong>{row.label}</strong>{" "}
              <span className="ov-line-source">{row.where}</span>
            </>
          }
          meta={row.detail}
          onClick={
            row.open
              ? () =>
                  act({
                    kind: "file",
                    label: "Open",
                    location: { path: row.open! },
                  })
              : undefined
          }
        />
      ))}
    </OverviewSection>
  );
}

/** What changed since the last visit. "See all" shows the full catch-up in
 * place: each change, who made it, what is waiting to merge, and a way to
 * ask for a summary. */
export function SinceLastVisit({ model, act }: LayoutProps) {
  const [all, setAll] = useState(false);
  const { activity, caught, showCatchUp, since, automationRows } = model;
  if (!activity.length) return null;
  const full = all && showCatchUp && caught;
  return (
    <OverviewSection
      title="Since your last visit"
      className="ov-activity"
      actions={
        !full && (
          <button
            type="button"
            className="ov-see-all"
            disabled={model.loading}
            onClick={() => model.acknowledge()}
          >
            Mark seen
          </button>
        )
      }
      seeAll={
        showCatchUp || activity.length > SECTION_ROWS
          ? {
              onClick: () => setAll(!all),
              label: all ? "Show fewer" : undefined,
              expanded: all,
            }
          : undefined
      }
    >
      {full ? (
        <>
          <CatchUpPane
            catchUp={caught}
            busy={model.loading}
            onAction={act}
            onSeen={() => model.acknowledge()}
          />
          {since && automationRows?.length ? (
            <OverviewRows
              block={{ ...since, title: "Automations", rows: automationRows }}
              onAction={act}
              pageSize={3}
            />
          ) : null}
        </>
      ) : (
        (all ? activity : activity.slice(0, SECTION_ROWS)).map((row) => (
          <OverviewLine
            key={row.id}
            icon={
              row.action?.kind === "run"
                ? "review"
                : row.action?.kind === "file"
                  ? "file"
                  : "history"
            }
            text={row.text}
            title={[row.text, row.detail].filter(Boolean).join(" · ")}
            meta={row.detail}
            onClick={row.action ? () => act(row.action!) : undefined}
          />
        ))
      )}
    </OverviewSection>
  );
}

/** The paper's parts, each a short summary of the view it links to. Theory
 * and Responses appear only when the project has them. */
export function PaperParts(props: LayoutProps) {
  const { model, act } = props;
  const map = model.reading.map;
  return (
    <>
      <PaperOutline {...props} />
      {map?.paper && <OverviewExhibits map={map} onAction={act} />}
      <OverviewChecks
        checks={model.reading.checks}
        loading={model.reading.loading}
        onAction={act}
      />
      {model.coverage && (
        <OverviewResponses coverage={model.coverage} onAction={act} />
      )}
      <Theory {...props} />
      <FolderSummary {...props} />
    </>
  );
}

/** The add actions also live in the menu; this keeps an empty project from
 * opening on a blank page. */
export function EmptyOverview({ project }: LayoutProps) {
  return (
    <p className="overview-meta ov-empty-line">
      {project.workspace?.root
        ? "Nothing to show yet. Add a document or start a conversation."
        : "Nothing to show yet. Attach the project folder, add a document, or start a conversation."}
    </p>
  );
}
