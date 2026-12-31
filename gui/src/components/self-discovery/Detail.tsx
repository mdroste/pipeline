/** A discovery's detail pane, in the order every automation shares (see
 * tasks/RunParts): its status and reason, its shortlist or recovery, its
 * controls, Results and progress, then activity, ideas and papers, then the
 * folds. IdeaDetails shows one idea, and PaperReader one
 * open paper. */
import { useEffect, useId, useRef, useState } from "react";
import useAction from "../../hooks/useAction";
import useLoaded from "../../hooks/useLoaded";
import {
  discoveryChooser,
  discoveryClient,
  discoveryPaperState,
  discoveryTerminal,
  discoveryTitle,
  type DiscoveryPaper,
  type DiscoveryRun,
  type PaperSummary,
} from "../../lib/discoveryClient";
import { plural } from "../../lib/format";
import { scrollBehavior } from "../../lib/motion";
import { taskTime } from "../../lib/taskPresentation";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import Spinner from "../../ui/Spinner";
import { RecordedUsage } from "../tasks/Budget";
import ClaimAssessment, { claimRows } from "../tasks/ClaimAssessment";
import { hours } from "../tasks/limits";
import Results from "../tasks/Results";
import { RecoveryNotice, RunHeader, RunProgress } from "../tasks/RunParts";
import {
  confirmStop,
  DeleteButton,
  Status,
  StatusDetail,
} from "../tasks/shared";
import { TechnicalDetails } from "../tasks/TechnicalDetails";
import Activity from "./Activity";
import IdeaDetails from "./IdeaDetails";
import PaperReader from "./PaperReader";

/** How far a paper has come, on one line. */
function paperProgress(p: PaperSummary) {
  const stage = p.claimRecord
    ? p.claimRecord.supported
      ? "Assessed with support"
      : "Assessed with open claims"
    : discoveryPaperState(p.state);
  return [
    stage,
    plural(p.rounds, "investigation round"),
    ...(p.versions > 0
      ? [
          plural(p.versions, "version"),
          p.reviewCount ? plural(p.reviewCount, "review") : "Not reviewed yet",
          p.draftDelivered === true
            ? "Delivered"
            : p.draftDelivered === false
              ? "Not delivered yet"
              : "Earlier draft",
        ]
      : []),
  ].join(" · ");
}

export default function Detail({
  run,
  onUpdated,
  onClose,
  onConversation,
  onDelete,
}: {
  run: DiscoveryRun;
  onUpdated: (r: DiscoveryRun) => void;
  onClose: () => void;
  onConversation?: (id: string) => void | Promise<void>;
  onDelete?: () => Promise<void>;
}) {
  const [candidateAttempt, setCandidateAttempt] = useState(0);
  const selectionId = useId();
  const selectionHeading = useRef<HTMLHeadingElement>(null);
  function showSelection() {
    selectionHeading.current?.focus({ preventScroll: true });
    selectionHeading.current?.scrollIntoView?.({
      block: "start",
      behavior: scrollBehavior(),
    });
  }
  const [selectionOverride, setSelectionOverride] = useState<number[] | null>(
    null,
  );
  const selected = selectionOverride ?? run.selection?.recommended ?? [];
  const [showCandidates, setShowCandidates] = useState(false);
  const [paper, setPaper] = useState<DiscoveryPaper | null>(null);
  const [paperId, setPaperId] = useState<number | null>(null);
  // Bumped on every "Read paper" click so a repeated click on the same
  // paper starts a new load instead of only invalidating the one in flight.
  const [paperLoad, setPaperLoad] = useState(0);
  const { busy: acting, error, setError, run: perform } = useAction();
  const {
    busy: selecting,
    error: selectionError,
    setError: setSelectionError,
    run: submitSelection,
  } = useAction();
  const busy = acting || selecting;
  const operation = useRef(crypto.randomUUID());
  const paperRequest = useRef(0);
  const paperSection = useRef<HTMLElement>(null);
  const paperHeading = useRef<HTMLHeadingElement>(null);
  const paperOpener = useRef<HTMLElement | null>(null);
  const choosing = run.state === "awaitingSelection";
  useEffect(() => {
    setSelectionOverride(null);
    setSelectionError("");
    operation.current = crypto.randomUUID();
  }, [run.id, run.selectionHash, setSelectionError]);
  // Only a fully loaded, current shortlist can be submitted. An older
  // response must not populate the next selection with stale checkboxes.
  const {
    value: candidates,
    loading: loadingCandidates,
    error: candidateError,
  } = useLoaded(
    (showCandidates || choosing) && run.candidateCount
      ? JSON.stringify([
          run.id,
          run.revision,
          run.selectionHash,
          run.candidateCount,
          choosing,
          candidateAttempt,
        ])
      : null,
    async () => {
      const pages = await Promise.all(
        Array.from({ length: Math.ceil(run.candidateCount / 25) }, (_, i) =>
          discoveryClient.candidates(run.id, i * 25),
        ),
      );
      const all = pages.flat();
      if (
        choosing &&
        !run.selection?.shortlist.every((id) => all.some((c) => c.id === id))
      ) {
        throw new Error("The full shortlist could not be loaded.");
      }
      return all;
    },
  );
  useEffect(() => {
    if (paperId == null) return;
    let live = true;
    const request = ++paperRequest.current;
    void discoveryClient
      .paper(run.id, paperId)
      .then((next) => {
        if (live && request === paperRequest.current) setPaper(next);
      })
      .catch((e) => {
        if (live && request === paperRequest.current)
          setError(workbenchErrorMessage(e));
      });
    return () => {
      live = false;
    };
  }, [run.id, run.revision, paperId, paperLoad, setError]);
  useEffect(
    () => () => {
      paperRequest.current++;
    },
    [],
  );
  const openedPaperId = paper?.candidateId;
  useEffect(() => {
    // The reader renders below the lists; bring it into view and focus.
    if (openedPaperId == null) return;
    paperSection.current?.scrollIntoView?.({
      block: "start",
      behavior: scrollBehavior(),
    });
    paperHeading.current?.focus({ preventScroll: true });
  }, [openedPaperId]);
  const act = (work: () => Promise<DiscoveryRun | unknown>) =>
    perform(async () => {
      const result = await work();
      if (result && typeof result === "object" && "revision" in result)
        onUpdated(result as DiscoveryRun);
    });
  const title = discoveryTitle(run.definition.prompt);
  // The run can move on between events. Pause and Stop mean the same thing on
  // the newer run, so they go through. Anything else is asked again.
  async function control(
    action: "pause" | "resume" | "stop" | "retry" | "tryNow",
  ) {
    if (action === "stop" && !(await confirmStop(title))) return;
    return act(async () => {
      try {
        return await discoveryClient.control(run, action);
      } catch (e) {
        if (!String(e).includes("reload before continuing")) throw e;
        const fresh = await discoveryClient.get(run.id);
        onUpdated(fresh);
        if (action === "pause" || action === "stop")
          return await discoveryClient.control(fresh, action);
        setError("This run just changed. Check it and try again.");
        return undefined;
      }
    });
  }
  const retrying = run.state === "running" && !!run.retryAt;
  const shown = retrying ? "retrying" : run.state;
  const choices = choosing
    ? (candidates?.filter((c) => run.selection?.shortlist.includes(c.id)) ?? [])
    : (candidates ?? []);
  const { definition } = run;
  return (
    <section className="task-detail" aria-label="Discovery progress">
      <RunHeader
        title={title}
        closeLabel="Close discovery details"
        onClose={onClose}
      />
      <p role="status">
        <Status state={shown} />
        <StatusDetail state={shown} kind="discovery" /> · {run.phaseLabel}
      </p>
      {run.reason && run.reason !== run.phaseLabel && <p>{run.reason}</p>}
      {choosing && (
        <div className="ui-actions">
          <Button
            size="sm"
            variant="primary"
            aria-controls={selectionId}
            onClick={showSelection}
          >
            Choose from shortlist
          </Button>
          <span className="ui-muted">
            {run.selection?.shortlist.length ?? 0} shortlisted · Deadline paused
            while you choose
          </span>
        </div>
      )}
      {run.state === "attention" && (
        <RecoveryNotice
          action="Retry"
          busy={busy}
          onAction={() => void control("retry")}
        >
          This step did not finish. Retry repeats it with the conversation as it
          is now, within the remaining limits.
        </RecoveryNotice>
      )}
      <div className="ui-actions">
        {retrying && (
          <>
            <span className="ui-muted">Next retry {taskTime(run.retryAt)}</span>
            <Button disabled={busy} onClick={() => void control("tryNow")}>
              Try now
            </Button>
          </>
        )}
        {run.state === "paused" ? (
          <Button
            variant="primary"
            disabled={busy}
            onClick={() => void control("resume")}
          >
            Resume
          </Button>
        ) : (
          ["running", "awaitingSelection"].includes(run.state) && (
            <Button disabled={busy} onClick={() => void control("pause")}>
              Pause
            </Button>
          )
        )}
        {!discoveryTerminal(run.state) && run.state !== "stopping" && (
          <Button
            variant="quiet"
            disabled={busy}
            onClick={() => void control("stop")}
          >
            Stop
          </Button>
        )}
        {onConversation && (
          <Button
            onClick={() =>
              void Promise.resolve(onConversation(run.sourceSessionId)).catch(
                (e) => setError(workbenchErrorMessage(e)),
              )
            }
          >
            Open conversation
          </Button>
        )}
        {onDelete && discoveryTerminal(run.state) && (
          <DeleteButton disabled={busy} onDelete={() => void act(onDelete)} />
        )}
      </div>
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
      <Results
        projectId={run.workspaceId}
        items={
          run.papers.some((p) => p.versions > 0)
            ? [
                {
                  key: "papers",
                  name: "Papers and research",
                  detail: "Each paper’s Markdown, LaTeX, references and record",
                  save: () =>
                    void act(() => discoveryClient.export(run.id, "zip")),
                  showIn: "files",
                },
                {
                  key: "report",
                  name: "Portfolio report",
                  detail: "The papers compared, with unfinished work",
                  save: () =>
                    void act(() => discoveryClient.export(run.id, "markdown")),
                },
              ]
            : []
        }
      />
      <RunProgress
        parts={[
          plural(run.candidateCount, "idea"),
          `${plural(run.papers.length, "paper")} developed`,
          `${run.actionsReserved} of ${plural(definition.maxActions, "action")}`,
          `${hours(run.activeSeconds)} of ${hours(definition.activeSeconds)} hours running`,
          discoveryChooser[definition.mode],
        ]}
      />
      <Activity run={run} onUpdated={onUpdated} />
      {run.selection && !choosing && <p>{run.selection.rationale}</p>}
      {choosing && (
        <div className="discovery-selection" id={selectionId}>
          <SectionHeading level={3} ref={selectionHeading} tabIndex={-1}>
            Choose ideas to develop
          </SectionHeading>
          {run.selection?.rationale && <p>{run.selection.rationale}</p>}
          <p className="ui-muted" aria-live="polite">
            {selected.length} selected · Choose up to {definition.paperCount}.
          </p>
          <Button
            variant="primary"
            disabled={
              busy ||
              !run.selectionHash ||
              !choices.length ||
              !selected.every((id) => choices.some((c) => c.id === id)) ||
              !selected.length ||
              selected.length > definition.paperCount
            }
            onClick={() =>
              void submitSelection(async () =>
                onUpdated(
                  await discoveryClient.select(
                    run.id,
                    run.selectionHash!,
                    selected,
                    operation.current,
                  ),
                ),
              )
            }
          >
            Develop selected ideas
          </Button>
          {selectionError && (
            <Notice tone="error" role="alert">
              {selectionError}
            </Notice>
          )}
        </div>
      )}
      {!choosing && (
        <Button
          size="sm"
          aria-expanded={showCandidates}
          onClick={() => setShowCandidates((v) => !v)}
        >
          {showCandidates ? "Hide ideas" : "Show ideas and objections"}
        </Button>
      )}
      {(choosing || showCandidates) && (
        <div className="discovery-ideas">
          {loadingCandidates && <Spinner label="Loading ideas…" />}
          {candidateError && (
            <Notice
              tone="error"
              role="alert"
              action={
                <Button
                  size="sm"
                  onClick={() => setCandidateAttempt((n) => n + 1)}
                >
                  Retry
                </Button>
              }
            >
              {candidateError}
            </Notice>
          )}
          {choices.map((c) => (
            <article className="discovery-entry" key={c.id}>
              {choosing ? (
                <Checkbox
                  checked={selected.includes(c.id)}
                  disabled={
                    busy ||
                    (!selected.includes(c.id) &&
                      selected.length >= definition.paperCount)
                  }
                  onChange={() => {
                    setSelectionError("");
                    setSelectionOverride(
                      selected.includes(c.id)
                        ? selected.filter((id) => id !== c.id)
                        : [...selected, c.id],
                    );
                    operation.current = crypto.randomUUID();
                  }}
                  label={
                    <strong>
                      {c.id}. {c.proposal.title}
                    </strong>
                  }
                />
              ) : (
                <SectionHeading level={3}>
                  {c.id}. {c.proposal.title}
                </SectionHeading>
              )}
              <IdeaDetails idea={c} />
            </article>
          ))}
          {choosing && choices.length > 0 && (
            <div className="ui-actions">
              <Button
                variant="link"
                size="sm"
                aria-controls={selectionId}
                onClick={showSelection}
              >
                Back to selection
              </Button>
              <span className="ui-muted">{selected.length} selected</span>
            </div>
          )}
        </div>
      )}
      {!!run.papers.length && (
        <section className="discovery-papers" aria-label="Research papers">
          <SectionHeading level={3}>Papers</SectionHeading>
          {[...run.papers]
            .sort(
              (a, b) =>
                (run.ranking.find((r) => r.candidateId === a.candidateId)
                  ?.rank ?? 100) -
                (run.ranking.find((r) => r.candidateId === b.candidateId)
                  ?.rank ?? 100),
            )
            .map((p) => {
              const rank = run.ranking.find(
                (r) => r.candidateId === p.candidateId,
              );
              return (
                <article className="discovery-entry" key={p.candidateId}>
                  <SectionHeading level={4}>
                    {rank ? `${rank.rank}. ` : ""}
                    {p.title || `Paper ${p.candidateId}`}
                  </SectionHeading>
                  <p className="ui-muted">{paperProgress(p)}</p>
                  <p>{rank?.reason || p.reason}</p>
                  {rank && <p className="ui-muted">{rank.uncertainty}</p>}
                  <Button
                    size="sm"
                    onClick={(e) => {
                      paperOpener.current = e.currentTarget;
                      if (paper?.candidateId === p.candidateId) {
                        paperSection.current?.scrollIntoView?.({
                          block: "start",
                          behavior: scrollBehavior(),
                        });
                        paperHeading.current?.focus({ preventScroll: true });
                        return;
                      }
                      paperRequest.current++;
                      setError("");
                      if (paperId !== p.candidateId) setPaper(null);
                      setPaperId(p.candidateId);
                      setPaperLoad((n) => n + 1);
                    }}
                  >
                    Read paper and reviews
                  </Button>
                  <ClaimAssessment
                    record={p.claimRecord}
                    earlier={!!p.assessment}
                    busy={busy}
                    onAccept={() =>
                      void act(() =>
                        discoveryClient.accept(
                          run,
                          p.candidateId,
                          p.claimRecord!.subjectVersion,
                        ),
                      )
                    }
                  />
                </article>
              );
            })}
        </section>
      )}
      {paper && (
        <PaperReader
          paper={paper}
          ref={paperSection}
          headingRef={paperHeading}
          onClose={() => {
            paperRequest.current++;
            setPaper(null);
            setPaperId(null);
            const opener = paperOpener.current;
            paperOpener.current = null;
            if (opener?.isConnected) opener.focus();
          }}
        />
      )}
      {title !== definition.prompt.trim() && (
        <Fold title="Research topics and questions">
          <p className="whitespace-pre-wrap">{definition.prompt}</p>
        </Fold>
      )}
      {run.orientation && (
        <Fold
          title="Research standards"
          detail={run.orientation.fields.join(", ")}
        >
          <ul>
            {run.orientation.researchStandards.map((s, i) => (
              <li key={i}>{s}</li>
            ))}
          </ul>
          {run.orientation.constraints.length > 0 && (
            <p>{run.orientation.constraints.join(" ")}</p>
          )}
          {run.orientation.assumptions.length > 0 && (
            <p>Assumptions: {run.orientation.assumptions.join(" ")}</p>
          )}
        </Fold>
      )}
      <RecordedUsage id={run.id} revision={run.revision} />
      <TechnicalDetails
        rows={[
          ["Discovery ID", run.id],
          ["Conversation ID", run.sourceSessionId],
          ["Project ID", run.workspaceId],
          ...run.papers.flatMap((p) =>
            claimRows(p.claimRecord, `Paper ${p.candidateId}`),
          ),
        ]}
        record={{
          definition,
          phase: run.phase,
          ...(paper
            ? {
                paper: {
                  candidateId: paper.candidateId,
                  versions: paper.versions.map((v) => ({
                    version: v.version,
                    hash: v.hash,
                  })),
                  evidence: paper.evidence,
                },
              }
            : {}),
        }}
      />
    </section>
  );
}
