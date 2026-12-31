// The Pull requests and checks panel for a GitHub remote, opened from the
// page's ⋯ menu. GitHub is read only on request, and a draft pull request is
// created only from the text shown here. It stays mounted while closed, so a
// half-written draft survives.
import { useState } from "react";
import type { DeskRecord } from "../../lib/deskClient";
import type { ProjectHome } from "../../lib/projectClient";
import {
  projectIntegrations,
  type GitHubSnapshot,
  type PullRequestCheck,
} from "../../lib/projectIntegrations";
import { plainLabel } from "../research-panel/format";
import { dateTimeLabel } from "../../lib/time";
import {
  Button,
  EmptyState,
  ExternalLink,
  Fold,
  Notice,
  SectionHeading,
  Sheet,
  TextField,
  Tooltip,
} from "../../ui";
import { useRevealOnError } from "../research-studio/shared";
import { useStudioAction } from "../research-studio/useStudioAction";

interface CheckRow {
  name: string;
  result: string;
  url?: string;
}

/** GitHub leaves the conclusion empty until a check ends. */
const pullRequestCheck = (check: PullRequestCheck): CheckRow => ({
  name: check.name || check.context || "Check",
  result: check.conclusion || check.state || check.status || "",
  url: check.detailsUrl || check.targetUrl,
});

function Checks({ label, rows }: { label: string; rows: CheckRow[] }) {
  return (
    <ul aria-label={label}>
      {rows.map(({ name, result, url }, index) => (
        <li
          key={index}
          className="flex items-baseline justify-between gap-3 border-t border-line py-2 first:border-t-0"
        >
          <span className="min-w-0 break-words">
            {url ? <ExternalLink url={url}>{name}</ExternalLink> : name}
          </span>
          <span className="shrink-0 text-ui-meta text-ink-muted">
            {plainLabel(result.toLowerCase())}
          </span>
        </li>
      ))}
    </ul>
  );
}

export default function GitHubCollaboration({
  workspaceId,
  head,
  data,
  open,
  onClose,
  onRefresh,
}: {
  workspaceId: string;
  head: string | null;
  data?: ProjectHome;
  open: boolean;
  onClose: () => void;
  onRefresh: () => void;
}) {
  const [snapshot, setSnapshot] = useState<DeskRecord<GitHubSnapshot> | null>(
    null,
  );
  const [title, setTitle] = useState("");
  const [base, setBase] = useState("main");
  const [body, setBody] = useState("");
  const [drafting, setDrafting] = useState(false);
  const [created, setCreated] = useState("");
  const [imported, setImported] = useState<string[]>([]);
  const { run, busy, error } = useStudioAction();
  const errorRef = useRevealOnError(error);
  const stale = snapshot?.body.head !== head;
  const append = (text: string) =>
    setBody((old) => `${old}${old ? "\n\n" : ""}${text}`);
  const addActionItem = (id: string) => (
    <Button
      size="sm"
      disabled={busy || imported.includes(id)}
      onClick={() =>
        void run(async () => {
          await projectIntegrations.importGitHubComment(
            workspaceId,
            snapshot!.id,
            id,
          );
          setImported((ids) => [...ids, id]);
          onRefresh();
        })
      }
    >
      {imported.includes(id) ? "Added as action item" : "Add as action item"}
    </Button>
  );
  return (
    <Sheet
      open={open}
      onClose={onClose}
      title="Pull requests and checks"
      width={560}
    >
      <div className="space-y-4 p-4 text-ui-label">
        <p className="text-ui-meta text-ink-muted">
          Uses your GitHub CLI sign-in.
        </p>
        <Button
          disabled={busy}
          onClick={() =>
            void run(async () => {
              setSnapshot(await projectIntegrations.github(workspaceId));
            })
          }
        >
          Check pull requests
        </Button>
        {error && (
          <Notice ref={errorRef} tone="error" role="alert">
            {error}
          </Notice>
        )}
        {snapshot && (
          <>
            {snapshot.body.issuesError && (
              <Notice tone="warning" role="status">
                Couldn’t read issues. {snapshot.body.issuesError}
              </Notice>
            )}
            {snapshot.body.checksError && (
              <Notice tone="warning" role="status">
                Couldn’t read the check results. {snapshot.body.checksError}
              </Notice>
            )}
            <div className="space-y-1 text-ui-meta text-ink-muted">
              <Tooltip label={`Commit ${snapshot.body.head.slice(0, 12)}`}>
                <span tabIndex={0} className="rounded-ui-xs">
                  {snapshot.body.repository} · Checked{" "}
                  {dateTimeLabel(snapshot.body.checkedAt)}
                </span>
              </Tooltip>
              <p>{snapshot.body.scope}</p>
            </div>
            {stale && (
              <Notice variant="inline" tone="warning" role="status">
                Your latest commit has changed. Check again.
              </Notice>
            )}
            {snapshot.body.pullRequests.length > 0 && (
              <section className="space-y-3">
                <SectionHeading level={3}>Pull requests</SectionHeading>
                {snapshot.body.pullRequests.map((pr) => (
                  <article
                    key={pr.number}
                    className="border-t border-line pt-3"
                  >
                    <ExternalLink url={pr.url}>
                      #{pr.number} {pr.title}
                    </ExternalLink>
                    <p className="mb-2 mt-1 text-ui-meta text-ink-muted">
                      {pr.isDraft
                        ? "Draft"
                        : plainLabel(pr.state.toLowerCase())}{" "}
                      ·{" "}
                      <Tooltip label={`Commit ${pr.headRefOid.slice(0, 12)}`}>
                        <span tabIndex={0} className="rounded-ui-xs">
                          {pr.headRefOid === head
                            ? "Same as your latest commit"
                            : "Not your latest commit"}
                        </span>
                      </Tooltip>
                    </p>
                    {!!pr.statusCheckRollup?.length && (
                      <Fold
                        title="Checks"
                        detail={String(pr.statusCheckRollup.length)}
                      >
                        <Checks
                          label={`Checks on pull request ${pr.number}`}
                          rows={pr.statusCheckRollup.map(pullRequestCheck)}
                        />
                      </Fold>
                    )}
                    {pr.comments.map((comment) => (
                      <Fold
                        key={comment.id}
                        title={`Comment from ${comment.author?.login ?? "GitHub"}`}
                      >
                        <p className="whitespace-pre-wrap break-words">
                          {comment.body}
                        </p>
                        {addActionItem(comment.id)}
                      </Fold>
                    ))}
                  </article>
                ))}
              </section>
            )}
            {!snapshot.body.checksError && (
              <section className="space-y-2">
                <SectionHeading level={3}>
                  {stale ? "Checks" : "Checks on your latest commit"}
                </SectionHeading>
                {snapshot.body.runs.length ? (
                  <Checks
                    label="Checks on this commit"
                    rows={snapshot.body.runs.map((check) => ({
                      name: check.name,
                      result: check.conclusion ?? check.status,
                      url: check.html_url,
                    }))}
                  />
                ) : (
                  <EmptyState compact title="No checks ran on this commit." />
                )}
              </section>
            )}
            {(snapshot.body.issues ?? []).length > 0 && (
              <section className="space-y-2">
                <SectionHeading level={3}>Open issues</SectionHeading>
                <div>
                  {(snapshot.body.issues ?? []).map((issue) => (
                    <Fold
                      key={issue.id}
                      title={`Issue #${issue.number}: ${issue.title}`}
                    >
                      <p className="whitespace-pre-wrap break-words">
                        {issue.body}
                      </p>
                      <div className="flex flex-wrap items-center gap-2">
                        <ExternalLink url={issue.url} look="button" size="sm">
                          Open issue
                        </ExternalLink>
                        {addActionItem(issue.id)}
                      </div>
                    </Fold>
                  ))}
                </div>
              </section>
            )}
            <Fold
              title="Prepare draft pull request"
              open={drafting}
              onToggle={setDrafting}
            >
              <p>
                Publish the selected commits with Git first. Review the exact
                description below. Creating the draft sends it to{" "}
                {snapshot.body.repository}.
              </p>
              <TextField
                label="Pull request title"
                value={title}
                onChange={(e) => setTitle(e.target.value)}
              />
              <TextField
                label="Branch to merge into"
                value={base}
                onChange={(e) => setBase(e.target.value)}
              />
              {data && data.executions.length > 0 && (
                <Fold title="Add local evidence to the description">
                  {data.executions.slice(0, 20).map((execution) => (
                    <Button
                      key={execution.id}
                      size="sm"
                      onClick={() =>
                        append(
                          `Local check ${execution.id}: ${execution.outcome}.\nCommand: ${execution.command.join(" ")}\nInput identity: ${execution.dependencyHash}\nReceipt recorded ${execution.createdAt}. Covers declared inputs only; CI and scientific validity are separate.`,
                        )
                      }
                    >
                      Add the result of {execution.command[0]}
                    </Button>
                  ))}
                </Fold>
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
                      await projectIntegrations.draftPullRequest(workspaceId, {
                        expectedHead: snapshot.body.head,
                        expectedRepository: snapshot.body.repository,
                        title,
                        base,
                        body,
                      }),
                    );
                  })
                }
              >
                Create draft on GitHub
              </Button>
              {created && (
                <p>
                  <ExternalLink url={created}>Open created draft</ExternalLink>
                </p>
              )}
            </Fold>
          </>
        )}
      </div>
    </Sheet>
  );
}
