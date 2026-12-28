import { Fragment, useEffect, useMemo, useState } from "react";
import useProjectMap from "../../../hooks/useProjectMap";
import { copyText } from "../../../lib/clipboard";
import type { FileLocation } from "../../../lib/fileLinks";
import { projectMapClient } from "../../../lib/project-map/client";
import {
  coverageSentence,
  exhibitFile,
  exhibitName,
  exhibitPlace,
  isBehind,
  isOlderCopy,
  lineage,
  cellName,
  matchLabel,
  numbersFor,
  producerOf,
  readmeTable,
  stateSentence,
} from "../../../lib/project-map/derive";
import type { MapExhibit, ProjectMap } from "../../../lib/project-map/types";
import { workbenchErrorMessage } from "../../../lib/workbenchError";
import { Icon } from "../../../ui/icons";
import WorkspaceMenu from "../../WorkspaceMenu";
import { MenuItem, MenuLabel, MenuSeparator } from "../../../ui/Menu";
import IconButton from "../../../ui/IconButton";
import SegmentedControl from "../../../ui/SegmentedControl";
import ExhibitUses from "./ExhibitUses";
import ExhibitPlacement from "./ExhibitPlacement";
import EarlierCompare from "./EarlierCompare";
import { ExhibitStateBadge } from "./ExhibitStateBadge";
import { CheckMark } from "./OverviewChecks";
import ProjectFlow from "./ProjectFlow";
import RerunPlanDialog from "./RerunPlanDialog";
import "./ProjectMap.css";
import Select from "../../../ui/Select";
import Notice from "../../../ui/Notice";
import Button from "../../../ui/Button";
import Spinner from "../../../ui/Spinner";

type Filter = "all" | "behind" | "older" | "not_in_code";
type Order = "paper" | "script";
type View = "list" | "flow";

const STEP_ICON = {
  data: "data",
  code: "code",
  output: "result",
  paper: "manuscript",
} as const;

interface Props {
  workspaceId: string;
  sourcePaths?: string[];
  outputRoots?: string[];
  onReviewCopy?: (id: string) => void;
  root: string | null;
  /** Changes when the project's files or records change. */
  stamp: unknown;
  active: boolean;
  /** An exhibit another view asked to show, and a counter for asking again. */
  targetId?: string;
  targetRequest?: number;
  onOpenFile: (location: FileLocation) => void;
  onAsk: (prompt: string) => void;
  onAttachFolder: () => void;
  reportError: (message: string) => void;
}

/** Every table and figure in the paper, the file it shows and what writes it. */
export default function ProjectExhibits({
  workspaceId,
  sourcePaths = [],
  outputRoots = [],
  onReviewCopy,
  root,
  stamp,
  active,
  targetId,
  targetRequest,
  onOpenFile,
  onAsk,
  onAttachFolder,
  reportError,
}: Props) {
  const [output, setOutput] = useState("");
  const [placement, setPlacement] = useState<string | null>(null);
  const { map, loading, error, reload } = useProjectMap({
    workspaceId,
    root,
    enabled: active,
    stamp,
    output: output || undefined,
  });
  const [filter, setFilter] = useState<Filter>("all");
  const [order, setOrder] = useState<Order>("paper");
  const [view, setView] = useState<View>("list");
  const [rerun, setRerun] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  useEffect(() => {
    if (!targetId) return;
    setFilter("all");
    setView("list");
    setSelected(targetId);
  }, [targetId, targetRequest]);
  const exhibits = map?.exhibits ?? [];
  const counts = {
    all: exhibits.length,
    behind: exhibits.filter(isBehind).length,
    older: exhibits.filter(isOlderCopy).length,
    not_in_code: exhibits.filter(
      (exhibit) => exhibit.state.state === "not_in_code",
    ).length,
  };
  const shown = exhibits.filter((exhibit) =>
    filter === "behind"
      ? isBehind(exhibit)
      : filter === "older"
        ? isOlderCopy(exhibit)
        : filter === "not_in_code"
          ? exhibit.state.state === "not_in_code"
          : true,
  );
  const groups = useMemo(() => {
    if (order === "paper") return [{ title: null, rows: shown }];
    const byScript = new Map<string, MapExhibit[]>();
    for (const exhibit of shown) {
      const script = producerOf(exhibit)?.script ?? "";
      byScript.set(script, [...(byScript.get(script) ?? []), exhibit]);
    }
    // Scripts in the order they run, then by name; what no script writes last.
    const place = (script: string) =>
      map?.scripts.find((item) => item.path === script)?.order ?? 1e6;
    return [...byScript.entries()]
      .sort(
        ([a], [b]) =>
          Number(!a) - Number(!b) || place(a) - place(b) || a.localeCompare(b),
      )
      .map(([script, rows]) => ({
        title: script || "Not written by any script",
        rows,
      }));
  }, [order, shown, map]);
  const chosen = exhibits.find((exhibit) => exhibit.id === selected) ?? null;

  const discovered = [
    ...new Set([
      ...(map?.roles.slides ?? []),
      ...(map?.paper?.others ?? []),
      ...(map?.paper ? [map.paper.root] : []),
      ...outputRoots.filter((p) => /\.(tex|ltx|qmd|rmd|docx)$/i.test(p)),
      ...(output ? [output] : []),
    ]),
  ].sort();
  const switcher =
    discovered.length > 1 || output ? (
      <div className="flex items-center gap-2 text-ui-label">
        <span id="exhibits-output">Output</span>
        <Select
          labelledBy="exhibits-output"
          size="sm"
          className="max-w-72"
          value={output}
          options={[
            { value: "", label: "Project default" },
            ...discovered.map((path) => ({ value: path, label: path })),
          ]}
          onChange={(next) => {
            setOutput(next);
            setSelected(null);
            setPlacement(null);
            setFilter("all");
          }}
        />
      </div>
    ) : null;
  if (!root)
    return (
      <Empty>
        <p>
          Attach the project’s folder to list the paper’s tables and figures.
        </p>
        <button type="button" className="ui-button" onClick={onAttachFolder}>
          Attach folder
        </button>
      </Empty>
    );
  if (!map)
    return (
      <Empty>
        {switcher}
        {error ? (
          <Notice
            tone="error"
            role="alert"
            title="Couldn't read the project folder."
            action={
              <Button size="sm" onClick={reload}>
                Retry
              </Button>
            }
          >
            {error}
          </Notice>
        ) : loading ? (
          <Spinner label="Reading the folder…" />
        ) : (
          <p role="status">Nothing read yet.</p>
        )}
      </Empty>
    );
  if (!map.paper || !exhibits.length)
    return (
      <Empty>
        {switcher}
        <p>
          {map.paper
            ? `${map.paper.root} has no tables or figures.`
            : "No paper was found in this folder, in LaTeX, Quarto, R Markdown or Word, so there are no tables or figures to list."}
        </p>
        <button type="button" className="ui-button" onClick={reload}>
          Read again
        </button>
      </Empty>
    );
  return (
    <div className="exhibits-host">
      <div className="exhibits-page" data-detail={chosen ? "" : undefined}>
        <div className="exhibits-main">
          <div className="exhibits-toolbar">
            {switcher}
            <div className="exhibits-filters">
              <SegmentedControl<View>
                label="View"
                value={view}
                onChange={setView}
                options={[
                  { value: "list", label: "List" },
                  { value: "flow", label: "Flow" },
                ]}
              />
              {view === "list" && (
                <>
                  <SegmentedControl<Filter>
                    label="Which tables and figures"
                    value={filter}
                    onChange={setFilter}
                    options={[
                      { value: "all", label: `All ${counts.all}` },
                      {
                        value: "behind",
                        label: `Behind ${counts.behind}`,
                        disabled: !counts.behind,
                      },
                      // Only a Word paper holds copies of its pictures.
                      ...(counts.older
                        ? [
                            {
                              value: "older" as const,
                              label: `Older than file ${counts.older}`,
                            },
                          ]
                        : []),
                      {
                        value: "not_in_code",
                        label: `Not in code ${counts.not_in_code}`,
                        disabled: !counts.not_in_code,
                      },
                    ]}
                  />
                  {order === "script" && (
                    <span className="text-ui-meta text-ink-muted">
                      By script
                    </span>
                  )}
                </>
              )}
            </div>
            <div>
              {counts.behind > 0 && (
                <button
                  type="button"
                  className="ui-button ui-button--primary"
                  onClick={() => setRerun(true)}
                >
                  Bring {counts.behind} up to date…
                </button>
              )}
              <WorkspaceMenu label="More" text="More">
                {view === "list" && (
                  <>
                    <MenuLabel>Order</MenuLabel>
                    <MenuItem
                      checked={order === "paper"}
                      onSelect={() => setOrder("paper")}
                    >
                      Paper order
                    </MenuItem>
                    <MenuItem
                      checked={order === "script"}
                      onSelect={() => setOrder("script")}
                    >
                      By script
                    </MenuItem>
                    <MenuSeparator />
                  </>
                )}
                <MenuItem
                  onSelect={() =>
                    void copyText(
                      readmeTable(map),
                      "the list as a README table",
                    )
                  }
                >
                  Copy as README table
                </MenuItem>
                <MenuItem disabled={loading} onSelect={reload}>
                  {loading ? "Reading…" : "Read again"}
                </MenuItem>
              </WorkspaceMenu>
            </div>
          </div>
          {view === "flow" ? (
            <ProjectFlow
              initialExhibit={selected}
              map={map}
              onOpenFile={onOpenFile}
              onShowExhibit={(id) => {
                setView("list");
                setFilter("all");
                setSelected(id);
              }}
            />
          ) : (
            <>
              <p className="exhibits-hint">
                <span className="map-mono">{map.paper.root}</span>
              </p>
              <table className="exhibits-table">
                <thead>
                  <tr>
                    <th scope="col">Exhibit</th>
                    <th scope="col">In the paper</th>
                    <th scope="col">Written by</th>
                    <th scope="col">State</th>
                  </tr>
                </thead>
                {groups.map((group) => (
                  <tbody key={group.title ?? "all"}>
                    {group.title && (
                      <tr className="exhibits-group">
                        <th colSpan={4} scope="colgroup">
                          <span className="map-mono">{group.title}</span>
                        </th>
                      </tr>
                    )}
                    {group.rows.map((exhibit) => (
                      <ExhibitRow
                        key={exhibit.id}
                        exhibit={exhibit}
                        map={map}
                        selected={exhibit.id === selected}
                        onSelect={() => setSelected(exhibit.id)}
                      />
                    ))}
                  </tbody>
                ))}
              </table>
              <p className="exhibits-note">{coverageSentence(map)}</p>
              {!map.coverage.complete && map.coverage.notes.length > 0 && (
                <details className="exhibits-note">
                  <summary>Map coverage</summary>
                  {map.coverage.notes.map((note) => (
                    <p key={note}>{note}</p>
                  ))}
                </details>
              )}
            </>
          )}
        </div>
        {chosen && view === "list" && (
          <ExhibitInspector
            workspaceId={workspaceId}
            key={output + chosen.id}
            roots={discovered}
            onPlace={onReviewCopy ? setPlacement : undefined}
            exhibit={chosen}
            map={map}
            onClose={() => setSelected(null)}
            onOpenFile={onOpenFile}
            onAsk={onAsk}
            onDismiss={
              output
                ? undefined
                : (key, dismissed) =>
                    void projectMapClient
                      .dismiss(workspaceId, key, dismissed)
                      .then(reload)
                      .catch((cause: unknown) =>
                        reportError(workbenchErrorMessage(cause)),
                      )
            }
          />
        )}
      </div>
      {placement && onReviewCopy && (
        <ExhibitPlacement
          workspaceId={workspaceId}
          asset={placement}
          paths={[...new Set([...discovered, ...outputRoots])]}
          assets={[
            ...new Set([
              ...sourcePaths,
              ...map.unusedOutputs,
              ...map.exhibits.flatMap((e) =>
                e.files.filter((f) => f.exists).map((f) => f.path),
              ),
            ]),
          ]}
          onClose={() => setPlacement(null)}
          onReview={(id) => {
            setPlacement(null);
            onReviewCopy(id);
          }}
        />
      )}
      <RerunPlanDialog
        workspaceId={workspaceId}
        map={map}
        open={rerun}
        onClose={() => setRerun(false)}
        onOpenFile={onOpenFile}
        onFinished={reload}
      />
    </div>
  );
}

function Empty({ children }: { children: React.ReactNode }) {
  return (
    <div className="exhibits-host">
      <div className="exhibits-page">
        <div className="exhibits-main space-y-3">{children}</div>
      </div>
    </div>
  );
}

// Keep a path's file name and line number together where the column permits.
function ExhibitPath({ path, line }: { path: string; line?: number | null }) {
  return (
    <span className="map-mono">
      {path.split(/(?<=[/\\_])/).map((part, index) => (
        <Fragment key={index}>
          {index > 0 && <wbr />}
          {part}
        </Fragment>
      ))}
      {line != null && (
        <>
          :<span className="whitespace-nowrap">{line}</span>
        </>
      )}
    </span>
  );
}

function ExhibitRow({
  exhibit,
  map,
  selected,
  onSelect,
}: {
  exhibit: MapExhibit;
  map: ProjectMap;
  selected: boolean;
  onSelect: () => void;
}) {
  const producer = producerOf(exhibit);
  const file = exhibitFile(exhibit);
  return (
    <tr aria-selected={selected} onClick={onSelect}>
      <th scope="row">
        <button
          type="button"
          className="exhibits-name"
          aria-pressed={selected}
          onClick={onSelect}
        >
          {exhibitName(exhibit)}
        </button>
        <small>{exhibit.caption ?? exhibit.label ?? "No caption"}</small>
      </th>
      <td>
        <ExhibitPath path={exhibit.path} line={exhibit.line} />
        <small>{exhibitPlace(exhibit, map)}</small>
      </td>
      <td>
        {producer ? (
          <ExhibitPath path={producer.script} line={producer.line} />
        ) : file ? (
          <ExhibitPath path={file.path} />
        ) : (
          "In the paper’s own source"
        )}
        <small>
          {producer
            ? matchLabel(producer.match)
            : file
              ? "Not written by any script"
              : "Typed, not generated"}
        </small>
      </td>
      <td>
        <ExhibitStateBadge state={exhibit.state.state} />
      </td>
    </tr>
  );
}

function ExhibitInspector({
  workspaceId,
  onPlace,
  roots,
  exhibit,
  map,
  onClose,
  onOpenFile,
  onAsk,
  onDismiss,
}: {
  workspaceId: string;
  exhibit: MapExhibit;
  map: ProjectMap;
  roots: string[];
  onPlace?: (path: string) => void;
  onClose: () => void;
  onOpenFile: (location: FileLocation) => void;
  onAsk: (prompt: string) => void;
  onDismiss?: (key: string, dismissed: boolean) => void;
}) {
  const now = Date.now();
  const producer = producerOf(exhibit);
  const file = exhibitFile(exhibit);
  const numbers = numbersFor(map, exhibit.id);
  const name = exhibitName(exhibit);
  const [comparing, setComparing] = useState(false);
  useEffect(() => setComparing(false), [exhibit.id]);
  return (
    <aside className="exhibit-inspector" aria-label={`${name} details`}>
      <header>
        <div>
          <h2>{name}</h2>
          {exhibit.caption && <p>{exhibit.caption}</p>}
        </div>
        <IconButton label="Close details" onClick={onClose}>
          <Icon name="close" />
        </IconButton>
      </header>
      <p className="exhibit-state">
        <ExhibitStateBadge state={exhibit.state.state} />
        <span>{stateSentence(exhibit, now)}</span>
        {exhibit.state.basis === "git" && <span>Compared by commit time.</span>}
      </p>
      <section>
        <h3>Where it comes from</h3>
        <ol className="lineage">
          {lineage(exhibit, map, now).map((step) => (
            <li key={`${step.kind}:${step.path}`}>
              <span className="lineage-icon">
                <Icon name={STEP_ICON[step.kind]} />
              </span>
              <div>
                <button
                  type="button"
                  className="map-mono"
                  onClick={() =>
                    onOpenFile({ path: step.path, line: step.line })
                  }
                >
                  {step.path}
                  {step.line ? `:${step.line}` : ""}
                </button>
                <p>{step.detail}</p>
              </div>
            </li>
          ))}
        </ol>
      </section>
      {file?.exists && (
        <section>
          <h3>Used in</h3>
          <ExhibitUses
            workspaceId={workspaceId}
            asset={file.path}
            exhibit={exhibit}
            map={map}
            roots={roots}
            onOpen={onOpenFile}
          />
          {/* A link from the paper's folder can't name one in another. */}
          {onPlace && /^[^@].*\.(png|jpe?g|pdf|svg|tex)$/i.test(file.path) && (
            <button
              className="ui-button mt-2"
              onClick={() => onPlace(file.path)}
            >
              Use in outputs…
            </button>
          )}
        </section>
      )}
      {numbers.length > 0 && (
        <section>
          <h3>Numbers the text takes from it</h3>
          <ul className="exhibit-numbers">
            {numbers.map((note) => (
              <li key={note.key}>
                <CheckMark
                  status={note.status === "changed" ? "attention" : "pass"}
                />
                <span>
                  <strong>{note.value}</strong>{" "}
                  <button
                    type="button"
                    className="map-mono map-path"
                    onClick={() =>
                      onOpenFile({ path: note.path, line: note.line })
                    }
                  >
                    {note.path.split("/").at(-1)}:{note.line}
                  </button>
                </span>
                {note.status === "changed" && onDismiss && (
                  <button
                    type="button"
                    className="project-home-link"
                    onClick={() => onDismiss(note.key, true)}
                  >
                    Dismiss
                  </button>
                )}
                <p>
                  {note.status === "changed"
                    ? `Equalled ${cellName(note)} before the table last changed. That cell is now ${note.now ?? "different"}.`
                    : `Equals ${cellName(note)}.`}
                </p>
              </li>
            ))}
          </ul>
          <p className="exhibits-note">
            Candidates, not verdicts: a number is listed when it equals a cell
            of this table, now or before its last change.
          </p>
        </section>
      )}
      <div className="exhibit-actions">
        <button
          type="button"
          className="ui-button ui-button--primary"
          onClick={() => onOpenFile({ path: exhibit.path, line: exhibit.line })}
        >
          Open in the paper
        </button>
        {producer && (
          <button
            type="button"
            className="ui-button"
            onClick={() =>
              onOpenFile({ path: producer.script, line: producer.line })
            }
          >
            <Icon name="code" />
            Open script
          </button>
        )}
        {file?.exists && (
          <button
            type="button"
            className="ui-button"
            onClick={() => setComparing(true)}
          >
            Compare with earlier copy
          </button>
        )}
        <button
          type="button"
          className="ui-button"
          onClick={() =>
            onAsk(
              `Help me with ${name}${exhibit.caption ? ` (${exhibit.caption})` : ""}. It is at ${exhibit.path}:${exhibit.line}${file ? ` and shows ${file.path}` : ""}${producer ? `, which ${producer.script}:${producer.line} writes` : ""}. `,
            )
          }
        >
          Ask
        </button>
      </div>
      {file && (
        <EarlierCompare
          workspaceId={workspaceId}
          path={file.path}
          name={name}
          open={comparing}
          onClose={() => setComparing(false)}
        />
      )}
    </aside>
  );
}
