import { useState } from "react";
import { openExternal } from "../../lib/externalLinks";
import type { DeskRecord } from "../../lib/deskClient";
import type { ProjectHome } from "../../lib/projectClient";
import {
  projectIntegrations,
  type GitHubSnapshot,
} from "../../lib/projectIntegrations";
import ReportIssueLink from "../ReportIssueLink";
import { plainLabel } from "../research-panel/format";
import { dateTimeLabel } from "../../lib/time";
import { Button, Notice, TextField } from "../../ui";
import { Inspect, useRevealOnError } from "../research-studio/shared";
import { useStudioAction } from "../research-studio/useStudioAction";

export default function GitHubCollaboration({
  workspaceId,
  head,
  data,
  onRefresh,
}: {
  workspaceId: string;
  head: string | null;
  data?: ProjectHome;
  onRefresh: () => void;
}) {
  const [snapshot, setSnapshot] = useState<DeskRecord<GitHubSnapshot> | null>(
    null,
  );
  const [title, setTitle] = useState("");
  const [base, setBase] = useState("main");
  const [body, setBody] = useState("");
  const [created, setCreated] = useState("");
  const [imported, setImported] = useState<string[]>([]);
  const { run, busy, error } = useStudioAction();
  const errorRef = useRevealOnError(error);
  const stale = snapshot?.body.head !== head;
  const append = (text: string) =>
    setBody((old) => `${old}${old ? "\n\n" : ""}${text}`);
  return (
    <details className="border-b p-3 text-sm">
      <summary>GitHub collaboration</summary>
      <div className="mt-3 space-y-3">
        <p className="text-xs text-ink-muted">Uses your GitHub CLI sign-in.</p>
        <Button
          disabled={busy}
          onClick={() =>
            void run(async () => {
              setSnapshot(await projectIntegrations.github(workspaceId));
            })
          }
        >
          Check pull requests and CI
        </Button>
        {error && (
          <Notice ref={errorRef} tone="error" role="alert">
            {error}
            <ReportIssueLink />
          </Notice>
        )}
        {snapshot && (
          <>
            {snapshot.body.issuesError && (
              <Notice tone="warning" role="status">
                Couldn't read issues. {snapshot.body.issuesError}
              </Notice>
            )}
            <p className="text-xs">
              {snapshot.body.repository} · {snapshot.body.head.slice(0, 12)} ·{" "}
              {dateTimeLabel(snapshot.body.checkedAt)}
              {stale ? " · Local commit changed; check again" : ""}
            </p>
            <p className="text-xs text-ink-muted">{snapshot.body.scope}</p>
            {snapshot.body.checksError && (
              <Notice tone="warning" role="status">
                Couldn't read CI results. {snapshot.body.checksError}
              </Notice>
            )}
            {snapshot.body.pullRequests.map((pr) => (
              <article key={pr.number} className="rounded border p-2 space-y-2">
                <Button
                  variant="link"
                  onClick={() => void openExternal(pr.url)}
                >
                  #{pr.number} {pr.title}
                </Button>
                <p>
                  {pr.isDraft ? "Draft" : plainLabel(pr.state.toLowerCase())} ·{" "}
                  {pr.headRefOid === head
                    ? "Matches local commit"
                    : `Different commit ${pr.headRefOid.slice(0, 12)}`}
                </p>
                <Inspect
                  value={pr.statusCheckRollup}
                  label={`Checks on PR commit ${pr.headRefOid.slice(0, 12)}`}
                />
                {pr.comments.map((comment) => (
                  <details key={comment.id}>
                    <summary>
                      Comment from {comment.author?.login ?? "GitHub"}
                    </summary>
                    <p className="whitespace-pre-wrap">{comment.body}</p>
                    <Button
                      disabled={busy || imported.includes(comment.id)}
                      onClick={() =>
                        void run(async () => {
                          await projectIntegrations.importGitHubComment(
                            workspaceId,
                            snapshot.id,
                            comment.id,
                          );
                          setImported((ids) => [...ids, comment.id]);
                          onRefresh();
                        })
                      }
                    >
                      {imported.includes(comment.id)
                        ? "Linked to local task"
                        : "Create local task"}
                    </Button>
                  </details>
                ))}
              </article>
            ))}
            {snapshot.body.runs.map((check) => (
              <p key={check.id}>
                <Button
                  variant="link"
                  onClick={() => void openExternal(check.html_url)}
                >
                  {check.name}
                </Button>{" "}
                · {plainLabel(check.conclusion ?? check.status)} ·{" "}
                {check.head_sha === head
                  ? "exact local commit"
                  : `commit ${check.head_sha.slice(0, 12)}`}
              </p>
            ))}
            {!snapshot.body.runs.length && !snapshot.body.checksError && (
              <p className="text-ink-muted">No checks ran on this commit.</p>
            )}
            {(snapshot.body.issues ?? []).map((issue) => (
              <details key={issue.id}>
                <summary>
                  Issue #{issue.number}: {issue.title}
                </summary>
                <p className="whitespace-pre-wrap">{issue.body}</p>
                <Button onClick={() => void openExternal(issue.url)}>
                  Open issue
                </Button>{" "}
                <Button
                  disabled={busy || imported.includes(issue.id)}
                  onClick={() =>
                    void run(async () => {
                      await projectIntegrations.importGitHubComment(
                        workspaceId,
                        snapshot.id,
                        issue.id,
                      );
                      setImported((ids) => [...ids, issue.id]);
                      onRefresh();
                    })
                  }
                >
                  {imported.includes(issue.id)
                    ? "Linked to local task"
                    : "Create local task"}
                </Button>
              </details>
            ))}
            <details>
              <summary>Prepare draft pull request</summary>
              <div className="space-y-2 mt-2">
                <p className="text-xs">
                  Publish the selected commits with Git first. Review the exact
                  description below; creating the draft sends it to{" "}
                  {snapshot.body.repository}.
                </p>
                <TextField
                  label="Pull request title"
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                />
                <TextField
                  label="Destination branch"
                  value={base}
                  onChange={(e) => setBase(e.target.value)}
                />
                {data && (
                  <details>
                    <summary>Add local evidence to the description</summary>
                    {data.executions.slice(0, 20).map((execution) => (
                      <p key={execution.id}>
                        <Button
                          size="sm"
                          onClick={() =>
                            append(
                              `Local check ${execution.id}: ${execution.outcome}.\nCommand: ${execution.command.join(" ")}\nInput identity: ${execution.dependencyHash}\nReceipt recorded ${execution.createdAt}. Covers declared inputs only; CI and scientific validity are separate.`,
                            )
                          }
                        >
                          Add {execution.command[0]} receipt
                        </Button>
                      </p>
                    ))}
                  </details>
                )}
                <TextField
                  multiline
                  label="Pull request description"
                  rows={7}
                  value={body}
                  onChange={(e) => setBody(e.target.value)}
                />
                <Button
                  disabled={busy || stale || !title.trim() || !base.trim()}
                  onClick={() =>
                    void run(async () => {
                      setCreated(
                        await projectIntegrations.draftPullRequest(
                          workspaceId,
                          {
                            expectedHead: snapshot.body.head,
                            expectedRepository: snapshot.body.repository,
                            title,
                            base,
                            body,
                          },
                        ),
                      );
                    })
                  }
                >
                  Create draft on GitHub
                </Button>
                {created && (
                  <p>
                    <Button
                      variant="link"
                      onClick={() => void openExternal(created)}
                    >
                      Open created draft
                    </Button>
                  </p>
                )}
              </div>
            </details>
          </>
        )}
      </div>
    </details>
  );
}
