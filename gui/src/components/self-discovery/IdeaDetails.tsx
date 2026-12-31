/** One candidate idea under its title: the question, what it would add, and a
 * fold with its design, its reviews and its earlier versions. */
import type { Candidate } from "../../lib/discoveryClient";
import { plural } from "../../lib/format";
import { Fact, Facts } from "../../ui/Facts";
import Fold from "../../ui/Fold";
import SectionHeading from "../../ui/SectionHeading";

/** The first review of an idea screens it. A revised idea is not screened
 * again, so all of its reviews come from the detailed reviewers. */
function reviewer(idea: Candidate, index: number) {
  if (idea.previousVersions.length)
    return `Reviewer ${index + 1} on the revised proposal`;
  return index === 0 ? "Screening review" : `Reviewer ${index}`;
}

export default function IdeaDetails({ idea: c }: { idea: Candidate }) {
  const { proposal, assessments, previousVersions } = c;
  return (
    <>
      <p>{proposal.question}</p>
      <p>{proposal.contribution}</p>
      <Fold
        title="Research design and reviews"
        detail={
          assessments.length
            ? plural(assessments.length, "review")
            : "Not reviewed yet"
        }
      >
        <Facts>
          <Fact label="Method">{proposal.method}</Fact>
          <Fact label="First decisive test">{proposal.firstTest}</Fact>
          <Fact label="Required evidence">
            {proposal.requiredEvidence.join(" · ")}
          </Fact>
          <Fact label="Related work">
            {proposal.relatedWork.join(" · ") ||
              "The sources reviewed do not establish this."}
          </Fact>
          <Fact label="Risks">{proposal.risks.join(" · ")}</Fact>
        </Facts>
        {assessments.map((a, i) => (
          <div className="discovery-review" key={i}>
            <strong>
              {[
                reviewer(c, i),
                a.eligible ? "Eligible" : "Ineligible",
                a.duplicateOf && `Overlaps idea ${a.duplicateOf}`,
              ]
                .filter(Boolean)
                .join(" · ")}
            </strong>
            <p>{a.strongestObjection}</p>
            <p>{a.resolution}</p>
            <p className="ui-muted">{a.uncertainty}</p>
          </div>
        ))}
        {previousVersions.length > 0 && (
          <div className="discovery-review">
            <SectionHeading level={4}>Earlier versions</SectionHeading>
            {previousVersions.map((v, i) => (
              <div key={i}>
                <strong>
                  Version {i + 1}: {v.proposal.title}
                </strong>
                <p>{v.proposal.method}</p>
                {v.assessments.map((a, j) => (
                  <p key={j}>
                    {a.strongestObjection} {a.resolution}
                  </p>
                ))}
              </div>
            ))}
          </div>
        )}
      </Fold>
    </>
  );
}
