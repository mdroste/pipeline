/** One developed paper, opened from a discovery's list: its latest version,
 * the reviews of it, its earlier versions and its research record. */
import { lazy, Suspense, type Ref } from "react";
import {
  discoverySeverity,
  type DiscoveryPaper,
} from "../../lib/discoveryClient";
import { plural } from "../../lib/format";
import Fold from "../../ui/Fold";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import SectionHeading from "../../ui/SectionHeading";
import Spinner from "../../ui/Spinner";
import ResearchReaderBoundary from "../ResearchReaderBoundary";
import { RecordView } from "../tasks/TechnicalDetails";
const ReportViewer = lazy(() => import("../ReportViewer"));

const reviewCount = (reviews: unknown[]) =>
  reviews.length ? plural(reviews.length, "review") : "Not reviewed yet";

export default function PaperReader({
  paper,
  ref,
  headingRef,
  onClose,
}: {
  paper: DiscoveryPaper;
  ref: Ref<HTMLElement>;
  headingRef: Ref<HTMLHeadingElement>;
  onClose: () => void;
}) {
  const current = paper.versions.at(-1);
  const earlier = paper.versions.slice(0, -1);
  return (
    <section ref={ref} className="discovery-paper" aria-label="Paper reader">
      <SectionHeading
        level={3}
        ref={headingRef}
        tabIndex={-1}
        action={
          <IconButton label="Close paper reader" onClick={onClose}>
            <Icon name="close" />
          </IconButton>
        }
      >
        {current?.manuscript.title || `Paper ${paper.candidateId}`}
      </SectionHeading>
      {current ? (
        <>
          <p>{current.manuscript.abstractText}</p>
          <p className="ui-muted">
            Version {current.version} · {reviewCount(current.reviews)}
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
          {(current.reviews.length > 0 ||
            current.manuscript.responseToReview.length > 0) && (
            <Fold title="Reviews and response">
              {current.reviews.map((r, i) => (
                <div key={i}>
                  <SectionHeading level={4}>Reviewer {i + 1}</SectionHeading>
                  <p>{r.summary}</p>
                  {r.findings.map((f, j) => (
                    <div key={j}>
                      <strong>
                        {discoverySeverity(f.severity)}: {f.claim}
                      </strong>
                      <p>{f.evidence}</p>
                      <p>{f.resolution}</p>
                    </div>
                  ))}
                </div>
              ))}
              {current.manuscript.responseToReview.length > 0 && (
                <>
                  <SectionHeading level={4}>Response</SectionHeading>
                  <ul>
                    {current.manuscript.responseToReview.map((s, i) => (
                      <li key={i}>{s}</li>
                    ))}
                  </ul>
                </>
              )}
            </Fold>
          )}
          {earlier.length > 0 && (
            <Fold title="Earlier versions" detail={String(earlier.length)}>
              {earlier.map((v) => (
                <Fold
                  key={v.version}
                  title={`Version ${v.version}`}
                  detail={reviewCount(v.reviews)}
                >
                  <pre className="discovery-manuscript">
                    {v.manuscript.markdown}
                  </pre>
                </Fold>
              ))}
            </Fold>
          )}
        </>
      ) : (
        <p>{paper.reason || "Research is still in progress."}</p>
      )}
      <Fold title="Research and evidence record">
        <SectionHeading level={4}>Investigation rounds</SectionHeading>
        <RecordView value={paper.rounds} />
        <SectionHeading level={4}>Challenges</SectionHeading>
        <RecordView value={paper.challenges} />
        <SectionHeading level={4}>Evidence</SectionHeading>
        <RecordView value={Object.values(paper.evidence)} />
      </Fold>
    </section>
  );
}
