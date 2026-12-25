/** A discovery's detail pane, in the order every automation type shares:
 * name, status and reason; Results; Pause, Resume, Stop, Open
 * conversation and Delete; activity, proposals and papers; Technical details. */
import Checkbox from "../../ui/Checkbox";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import {
  confirmStop,
  DeleteButton,
  Status,
  StatusDetail,
} from "../tasks/shared";
import Results from "../tasks/Results";
import { RecordView, TechnicalDetails } from "../tasks/TechnicalDetails";
import ClaimAssessment from "../tasks/ClaimAssessment";
import { RecordedUsage } from "../tasks/Budget";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import {
  discoveryClient,
  discoveryNames,
  discoveryTitle,
  discoveryPaperState,
  discoveryTerminal,
  type Candidate,
  type DiscoveryPaper,
  type DiscoveryRun,
} from "../../lib/discoveryClient";

import ResearchReaderBoundary from "../ResearchReaderBoundary";
import ReportIssueLink from "../ReportIssueLink";
import Activity from "./Activity";
import { scrollBehavior } from "../../lib/motion";
import { workbenchErrorMessage } from "../../lib/workbenchError";
const ReportViewer = lazy(() => import("../ReportViewer"));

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
  const [candidates, setCandidates] = useState<Candidate[]>([]);
  const [selected, setSelected] = useState<number[]>([]);
  const [showCandidates, setShowCandidates] = useState(false);
  const [paper, setPaper] = useState<DiscoveryPaper | null>(null);
  const [paperId, setPaperId] = useState<number | null>(null);
  // Bumped on every "Read paper" click so a repeated click on the same
  // paper starts a new load instead of only invalidating the one in flight.
  const [paperLoad, setPaperLoad] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const operation = useRef(crypto.randomUUID());
  const paperRequest = useRef(0);
  const paperSection = useRef<HTMLElement>(null);
  const paperHeading = useRef<HTMLHeadingElement>(null);
  const paperOpener = useRef<HTMLElement | null>(null);
  const choosing = run.state === "awaitingSelection";
  useEffect(() => {
    setSelected(run.selection?.recommended ?? []);
    operation.current = crypto.randomUUID();
  }, [run.id, run.selectionHash]);
  useEffect(() => {
    let live = true;
    if ((showCandidates || choosing) && run.candidateCount)
      void Promise.all(
        Array.from({ length: Math.ceil(run.candidateCount / 25) }, (_, i) =>
          discoveryClient.candidates(run.id, i * 25),
        ),
      )
        .then((pages) => {
          if (live) setCandidates(pages.flat());
        })
        .catch((e) => {
          if (live) setError(workbenchErrorMessage(e));
        });
    return () => {
      live = false;
    };
  }, [
    run.id,
    run.revision,
    run.candidateCount,
    run.selectionHash,
    choosing,
    showCandidates,
  ]);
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
  }, [run.id, run.revision, paperId, paperLoad]);
  useEffect(
    () => () => {
      paperRequest.current++;
    },
    [],
  );
  useEffect(() => {
    // The reader renders below the lists; bring it into view and focus.
    if (!paper) return;
    paperSection.current?.scrollIntoView?.({
      block: "start",
      behavior: scrollBehavior(),
    });
    paperHeading.current?.focus({ preventScroll: true });
  }, [paper?.candidateId]);
  async function act(work: () => Promise<DiscoveryRun | unknown>) {
    setBusy(true);
    setError("");
    try {
      const result = await work();
      if (result && typeof result === "object" && "revision" in result)
        onUpdated(result as DiscoveryRun);
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  // The run can move on between events. Pause and Stop mean the same thing on
  // the newer run, so they go through. Anything else is asked again.
  async function control(
    action: "pause" | "resume" | "stop" | "retry" | "tryNow",
  ) {
    if (action === "stop" && !(await confirmStop("this discovery"))) return;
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
    ? candidates.filter((c) => run.selection?.shortlist.includes(c.id))
    : candidates;
  const current = paper?.versions[paper.versions.length - 1];
  return (
    <section
      className="task-detail discovery-detail"
      aria-label="Discovery progress"
    >
      <div className="task-section-heading">
        <h2>{discoveryTitle(run.definition.prompt)}</h2>
        <IconButton label="Close discovery details" onClick={onClose}>
          <Icon name="close" />
        </IconButton>
      </div>
      <p className="task-muted">{discoveryNames[run.definition.mode]}</p>
      <p>{run.definition.prompt}</p>
      <p role="status">
        <strong>{run.phaseLabel}</strong> · <Status state={shown} />
        <StatusDetail state={shown} kind="discovery" />
      </p>
      <p>{run.reason}</p>
      <p className="task-muted">
        {run.candidateCount} candidates · {run.papers.length} projects developed
        · {run.actionsReserved}/{run.definition.maxActions} actions ·{" "}
        {(run.activeSeconds / 3600).toFixed(1)} active hours
      </p>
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
      <div className="task-actions">
        {retrying && (
          <Button disabled={busy} onClick={() => void control("tryNow")}>
            Try now
          </Button>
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
      <RecordedUsage id={run.id} revision={run.revision} />
      <Activity run={run} onUpdated={onUpdated} />
      {error && (
        <Notice tone="error" role="alert">
          {error} <ReportIssueLink />
        </Notice>
      )}
      {run.state === "attention" && (
        <Notice
          tone="warning"
          role="note"
          aria-label="Retry"
          action={
            <Button
              size="sm"
              variant="primary"
              disabled={busy}
              onClick={() => void control("retry")}
            >
              Retry
            </Button>
          }
        >
          <strong>Retry</strong> repeats this step with the conversation as it
          is now, within the remaining limits. <strong>Stop</strong> ends the
          run. Recorded work stays available either way.
        </Notice>
      )}
      {run.orientation && (
        <details className="task-disclosure">
          <summary>
            Research standards · {run.orientation.fields.join(", ")}
          </summary>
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
        </details>
      )}
      {run.selection && <p>{run.selection.rationale}</p>}
      {choosing && (
        <div className="discovery-selection">
          <h3>Choose projects to develop</h3>
          <p>
            {selected.length} selected · target {run.definition.paperCount}. You
            can select fewer when the eligible shortlist is smaller.
          </p>
          <Button
            variant="primary"
            disabled={
              busy ||
              !run.selectionHash ||
              !selected.length ||
              selected.length > run.definition.paperCount
            }
            onClick={() =>
              void act(() =>
                discoveryClient.select(
                  run.id,
                  run.selectionHash!,
                  selected,
                  operation.current,
                ),
              )
            }
          >
            Develop selected projects
          </Button>
        </div>
      )}
      {!choosing && (
        <Button
          size="sm"
          aria-expanded={showCandidates}
          onClick={() => setShowCandidates((v) => !v)}
        >
          {showCandidates
            ? "Hide proposals"
            : "Inspect proposals and objections"}
        </Button>
      )}
      {(choosing || showCandidates) && (
        <div className="discovery-candidates">
          {choices.map((c) => (
            <article className="discovery-candidate" key={c.id}>
              {choosing ? (
                <Checkbox
                  checked={selected.includes(c.id)}
                  disabled={
                    busy ||
                    (!selected.includes(c.id) &&
                      selected.length >= run.definition.paperCount)
                  }
                  onChange={() => {
                    setSelected((s) =>
                      s.includes(c.id)
                        ? s.filter((id) => id !== c.id)
                        : [...s, c.id],
                    );
                    operation.current = crypto.randomUUID();
                  }}
                  label={
                    <>
                      <strong>
                        {c.id}. {c.proposal.title}
                      </strong>
                    </>
                  }
                />
              ) : (
                <h3>
                  {c.id}. {c.proposal.title}
                </h3>
              )}
              <p>{c.proposal.question}</p>
              <p>{c.proposal.contribution}</p>
              <details className="task-disclosure">
                <summary>Research design and critical reviews</summary>
                <p>
                  <strong>Method:</strong> {c.proposal.method}
                </p>
                <p>
                  <strong>First decisive investigation:</strong>{" "}
                  {c.proposal.firstTest}
                </p>
                <p>
                  <strong>Required evidence:</strong>{" "}
                  {c.proposal.requiredEvidence.join("; ")}
                </p>
                <p>
                  <strong>Related work:</strong>{" "}
                  {c.proposal.relatedWork.join("; ") ||
                    "The sources reviewed do not establish this."}
                </p>
                <p>
                  <strong>Risks:</strong> {c.proposal.risks.join("; ")}
                </p>
                {c.assessments.map((a, i) => (
                  <div className="discovery-review" key={i}>
                    <strong>
                      {c.previousVersions.length
                        ? `Referee ${i + 1} on revised proposal`
                        : i === 0
                          ? "Initial screen"
                          : `Referee ${i}`}{" "}
                      · {a.eligible ? "Eligible" : "Ineligible"}
                      {a.duplicateOf
                        ? ` · overlaps project ${a.duplicateOf}`
                        : ""}
                    </strong>
                    <p>{a.strongestObjection}</p>
                    <p>{a.resolution}</p>
                    <p className="task-muted">{a.uncertainty}</p>
                  </div>
                ))}
                {c.previousVersions.length > 0 && (
                  <details className="task-disclosure">
                    <summary>Earlier proposal versions and objections</summary>
                    {c.previousVersions.map((v, i) => (
                      <article key={i}>
                        <h4>
                          Version {i + 1}: {v.proposal.title}
                        </h4>
                        <p>{v.proposal.method}</p>
                        {v.assessments.map((a, j) => (
                          <p key={j}>
                            {a.strongestObjection} {a.resolution}
                          </p>
                        ))}
                      </article>
                    ))}
                  </details>
                )}
              </details>
            </article>
          ))}
        </div>
      )}
      {!!run.papers.length && (
        <section aria-label="Research papers">
          <h3>Papers</h3>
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
                <article className="discovery-candidate" key={p.candidateId}>
                  <h4>
                    {rank ? `${rank.rank}. ` : ""}
                    {p.title || `Project ${p.candidateId}`}
                  </h4>
                  <p>
                    {p.claimRecord
                      ? p.claimRecord.supported
                        ? "Assessed with support"
                        : "Assessed with open claims"
                      : discoveryPaperState(p.state)}{" "}
                    · {p.rounds} investigations · {p.versions} manuscript
                    versions · {p.reviewCount ?? 0} final-version reviews
                  </p>
                  <p>{rank?.reason || p.reason}</p>
                  {rank && <p className="task-muted">{rank.uncertainty}</p>}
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
                  {p.versions > 0 && (
                    <p>
                      {p.draftDelivered === true
                        ? "Draft delivered."
                        : p.draftDelivered === false
                          ? "Draft retained; delivery pending."
                          : "Earlier draft; delivery not separately recorded."}
                    </p>
                  )}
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
        <section
          ref={paperSection}
          className="discovery-paper"
          aria-label="Paper reader"
        >
          <div className="task-section-heading">
            <h3 ref={paperHeading} tabIndex={-1}>
              {current?.manuscript.title || `Project ${paper.candidateId}`}
            </h3>
            <IconButton
              onClick={() => {
                paperRequest.current++;
                setPaper(null);
                setPaperId(null);
                const opener = paperOpener.current;
                paperOpener.current = null;
                if (opener?.isConnected) opener.focus();
              }}
              label="Close paper reader"
            >
              <Icon name="close" className="h-4 w-4" />
            </IconButton>
          </div>
          {current ? (
            <>
              <p>{current.manuscript.abstractText}</p>
              <p className="task-muted">
                Version {current.version} ·{" "}
                {current.reviews.length
                  ? `${current.reviews.length} adversarial reviews`
                  : "Not yet critically reviewed"}
              </p>
              <div className="discovery-reader">
                <ResearchReaderBoundary>
                  <Suspense fallback={<Spinner label="Opening paper…" />}>
                    <ReportViewer
                      key={`${paper.candidateId}:${current.version}`}
                      markdown={current.manuscript.markdown}
                      initialContentsOpen={false}
                    />
                  </Suspense>
                </ResearchReaderBoundary>
              </div>
              <details className="task-disclosure">
                <summary>Referee reports and response</summary>
                {current.reviews.map((r, i) => (
                  <article key={i}>
                    <h4>Referee {i + 1}</h4>
                    <p>{r.summary}</p>
                    {r.findings.map((f, j) => (
                      <div key={j}>
                        <strong>
                          {f.severity}: {f.claim}
                        </strong>
                        <p>{f.evidence}</p>
                        <p>{f.resolution}</p>
                      </div>
                    ))}
                  </article>
                ))}
                <ul>
                  {current.manuscript.responseToReview.map((s, i) => (
                    <li key={i}>{s}</li>
                  ))}
                </ul>
              </details>
              <details className="task-disclosure">
                <summary>Earlier manuscript versions</summary>
                {paper.versions.slice(0, -1).map((v) => (
                  <details className="task-disclosure" key={v.version}>
                    <summary>
                      Version {v.version} · {v.reviews.length} reviews
                    </summary>
                    <pre className="discovery-manuscript">
                      {v.manuscript.markdown}
                    </pre>
                  </details>
                ))}
              </details>
            </>
          ) : (
            <p>{paper.reason || "Research is still in progress."}</p>
          )}
          <details className="task-disclosure">
            <summary>Research and evidence record</summary>
            <h4>Investigation rounds</h4>
            <RecordView value={paper.rounds} />
            <h4>Challenges</h4>
            <RecordView value={paper.challenges} />
            <h4>Evidence</h4>
            <RecordView value={Object.values(paper.evidence)} />
          </details>
        </section>
      )}
      <TechnicalDetails
        rows={[
          ["Discovery ID", run.id],
          ["Conversation ID", run.sourceSessionId],
          ["Project ID", run.workspaceId],
        ]}
        record={{
          definition: run.definition,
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
