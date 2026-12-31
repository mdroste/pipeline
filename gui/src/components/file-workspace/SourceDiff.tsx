// Two versions of a file, as one list of removed and added lines. With
// `onAccept`, each change has a checkbox in the margin, and the chosen ones are
// written together.
import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import { applyFileHunks, type FileHunk } from "../../lib/fileDiff";
import { startFileDiff } from "../../lib/fileDiffClient";
import { plural } from "../../lib/format";
import { couldnt } from "../../lib/workbenchError";
import {
  Button,
  Checkbox,
  IconButton,
  Notice,
  PaneToolbar,
  Spinner,
} from "../../ui";
import { Icon } from "../../ui/icons";
import DiffPreview from "./DiffPreview";
import { DiffRow, DiffTable } from "./DiffRows";
import { placeHunks } from "./hunkRows";
import { ViewerToolbar } from "./PaneTools";
const EMPTY_HUNKS: FileHunk[] = [];
const HUNKS_PER_PAGE = 40;
export default function SourceDiff({
  before,
  after,
  onAccept,
}: {
  before: string;
  after: string;
  onAccept?: (content: string) => Promise<void>;
}) {
  const [comparison, setComparison] = useState<{
    before: string;
    after: string;
    hunks: FileHunk[];
  } | null>(null);
  const ready = comparison?.before === before && comparison?.after === after;
  const hunks = ready ? comparison.hunks : EMPTY_HUNKS;
  const [selected, setSelected] = useState<number[]>([]);
  const [current, setCurrent] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [accepted, setAccepted] = useState("");
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let live = true;
    const job = startFileDiff(before, after);
    // Opening a comparison never opts a change into a write.
    setSelected([]);
    setCurrent(0);
    void job.result
      .then((hunks) => {
        if (!live) return;
        setComparison({ before, after, hunks });
      })
      .catch((error) => {
        if (live) setError(couldnt("compare the versions", error));
      });
    return () => {
      live = false;
      job.cancel();
    };
  }, [before, after]);
  const pageStart = Math.floor(current / HUNKS_PER_PAGE) * HUNKS_PER_PAGE;
  useEffect(() => {
    root.current
      ?.querySelector(`[data-hunk="${current}"]`)
      ?.scrollIntoView?.({ block: "center" });
  }, [current, pageStart]);
  const go = (index: number) => {
    const next = Math.max(0, Math.min(hunks.length - 1, index));
    setCurrent(next);
  };
  const places = useMemo(
    () => placeHunks(before, hunks, pageStart, pageStart + HUNKS_PER_PAGE),
    [before, hunks, pageStart],
  );
  const accept = async (save: (content: string) => Promise<void>) => {
    const count = selected.length;
    setBusy(true);
    setError("");
    setAccepted("");
    try {
      await save(applyFileHunks(before, hunks, selected));
      setSelected([]);
      setAccepted(`Accepted ${plural(count, "change")}.`);
    } catch (cause) {
      setError(couldnt("accept the changes", cause));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div ref={root}>
      <ViewerToolbar label="Changes">
        {ready ? (
          <span>{plural(hunks.length, "change")}</span>
        ) : (
          !error && <Spinner inline label="Comparing…" />
        )}
        {hunks.length > 1 && (
          <>
            <IconButton
              size="xs"
              label="Previous change"
              disabled={current <= 0}
              onClick={() => go(current - 1)}
            >
              <Icon name="arrow-up" />
            </IconButton>
            <IconButton
              size="xs"
              label="Next change"
              disabled={current >= hunks.length - 1}
              onClick={() => go(current + 1)}
            >
              <Icon name="arrow-down" />
            </IconButton>
          </>
        )}
        {onAccept && (
          <>
            {hunks.length > 1 && selected.length < hunks.length && (
              <Button
                size="xs"
                variant="quiet"
                disabled={!ready || busy}
                onClick={() => setSelected(hunks.map((h) => h.id))}
              >
                Select all changes
              </Button>
            )}
            {hunks.length > 1 && selected.length > 0 && (
              <Button
                size="xs"
                variant="quiet"
                disabled={busy}
                onClick={() => setSelected([])}
              >
                Clear changes
              </Button>
            )}
            {ready && selected.length > 0 && (
              <Button
                size="xs"
                disabled={busy}
                onClick={() => void accept(onAccept)}
              >
                Accept {plural(selected.length, "selected change")}
              </Button>
            )}
            {accepted && <span role="status">{accepted}</span>}
          </>
        )}
      </ViewerToolbar>
      {error && (
        <Notice tone="error" role="alert" className="file-pane-notice">
          {error}
        </Notice>
      )}
      {hunks.length > HUNKS_PER_PAGE && (
        <PaneToolbar plain>
          <Button
            size="xs"
            variant="quiet"
            disabled={pageStart === 0}
            onClick={() => go(pageStart - HUNKS_PER_PAGE)}
          >
            Previous changes
          </Button>
          <span>
            Showing {pageStart + 1}–
            {Math.min(pageStart + HUNKS_PER_PAGE, hunks.length)} of{" "}
            {hunks.length}
          </span>
          <Button
            size="xs"
            variant="quiet"
            disabled={pageStart + HUNKS_PER_PAGE >= hunks.length}
            onClick={() => go(pageStart + HUNKS_PER_PAGE)}
          >
            Next changes
          </Button>
        </PaneToolbar>
      )}
      {places.length > 0 && (
        <DiffTable margin={Boolean(onAccept)}>
          {places.map(({ hunk, above, below, newLine }) => {
            const check = onAccept && (
              <Checkbox
                hideLabel
                label={`Accept change at line ${hunk.line}`}
                checked={selected.includes(hunk.id)}
                disabled={busy}
                onChange={(checked) =>
                  setSelected((old) =>
                    checked
                      ? [...old, hunk.id]
                      : old.filter((id) => id !== hunk.id),
                  )
                }
              />
            );
            return (
              <Fragment key={hunk.id}>
                {above.map((row, index) => (
                  <DiffRow key={index} row={row} />
                ))}
                <div role="rowgroup" data-hunk={hunk.id}>
                  <DiffPreview
                    kind="del"
                    text={hunk.before}
                    other={hunk.after}
                    line={hunk.line}
                    label={`Line ${hunk.line} before`}
                    margin={hunk.before ? check : undefined}
                  />
                  <DiffPreview
                    kind="add"
                    text={hunk.after}
                    other={hunk.before}
                    line={newLine}
                    label={`Line ${hunk.line} after`}
                    margin={hunk.before ? undefined : check}
                  />
                </div>
                {below.map((row, index) => (
                  <DiffRow key={index} row={row} />
                ))}
              </Fragment>
            );
          })}
        </DiffTable>
      )}
    </div>
  );
}
