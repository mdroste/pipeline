import { useCallback, useEffect, useRef, useState } from "react";
import { openExternal } from "../../lib/externalLinks";
import {
  Button,
  ContextMenu,
  EmptyState,
  MenuGroups,
  MenuItem,
  Notice,
  Spinner,
  Tag,
  useContextMenu,
} from "../../ui";
import { dateTimeLabel, relativeTime } from "../../lib/time";
import { copyText } from "../../lib/clipboard";
import { plural } from "../../lib/format";
import {
  commitUrl,
  remoteLabel,
  type RepositoryRemote,
} from "../../lib/repositoryClient";
import {
  versionControlClient,
  type CommitDetail,
  type CommitFile,
  type HistoryCommit,
} from "../../lib/versionControlClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import DiffView from "./DiffView";
import { FileName, StatusMark } from "./fileRows";

function Detail({
  workspaceId,
  sha,
  remote,
}: {
  workspaceId: string;
  sha: string;
  remote: RepositoryRemote | null;
}) {
  const [detail, setDetail] = useState<CommitDetail | null>(null);
  const [file, setFile] = useState<CommitFile | null>(null);
  // A failed read stays with this commit, with a way to try again.
  const [failed, setFailed] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let stale = false;
    setDetail(null);
    setFile(null);
    setFailed("");
    versionControlClient
      .commit(workspaceId, sha)
      .then((next) => {
        if (stale) return;
        setDetail(next);
        setFile(next.files[0] ?? null);
      })
      .catch((cause) => {
        if (!stale) setFailed(workbenchErrorMessage(cause));
      });
    return () => {
      stale = true;
    };
  }, [workspaceId, sha, attempt]);
  if (failed)
    return (
      <Notice
        tone="error"
        role="alert"
        className="vc-notice"
        action={
          <Button size="sm" onClick={() => setAttempt((count) => count + 1)}>
            Retry
          </Button>
        }
      >
        Couldn&rsquo;t read this commit. {failed}
      </Notice>
    );
  if (!detail)
    return (
      <div className="vc-diff-message">
        <Spinner label="Loading commit…" />
      </div>
    );
  const [subject, ...body] = detail.message.split("\n");
  const url = commitUrl(remote, detail.sha);
  return (
    <>
      <header className="vc-commit-head">
        <div className="min-w-0 flex-1">
          <h2>{subject}</h2>
          {body.join("\n").trim() && (
            <p className="vc-commit-body">{body.join("\n").trim()}</p>
          )}
          <p>
            {detail.author} · {dateTimeLabel(detail.date) || detail.date} ·{" "}
            <code>{detail.sha.slice(0, 7)}</code>
          </p>
        </div>
        {url && (
          <Button onClick={() => void openExternal(url)}>
            Open on {remoteLabel(remote)}
          </Button>
        )}
      </header>
      {detail.files.length ? (
        <>
          <ul className="vc-commit-files" aria-label="Files in this commit">
            {detail.files.map((entry) => (
              <li key={entry.path}>
                <button
                  type="button"
                  className="vc-file-open ui-row"
                  aria-current={entry.path === file?.path ? "true" : undefined}
                  onClick={() => setFile(entry)}
                >
                  <StatusMark status={entry.status} />
                  <FileName path={entry.path} />
                </button>
              </li>
            ))}
          </ul>
          {detail.filesTruncated && (
            <p className="vc-list-note">
              Showing the first {plural(detail.files.length, "file")}.
            </p>
          )}
        </>
      ) : (
        <div className="vc-list-empty">
          <EmptyState
            compact
            title="This commit changed nothing in the project folder."
          />
        </div>
      )}
      {file && (
        <DiffView
          workspaceId={workspaceId}
          stamp={detail.sha}
          request={{
            kind: "commit",
            sha: detail.sha,
            path: file.path,
            oldPath: file.oldPath,
          }}
        />
      )}
    </>
  );
}

/** A commit's actions on right-click. Showing it and opening it on the
 * remote mirror the row and the detail pane; the rest copy. */
function CommitMenuItems({
  commit,
  remote,
  url,
  onShow,
  onCopyMessage,
}: {
  commit: HistoryCommit;
  remote: RepositoryRemote | null;
  url: string | null;
  onShow: (sha: string) => void;
  onCopyMessage: (commit: HistoryCommit) => void;
}) {
  return (
    <MenuGroups
      groups={[
        [<MenuItem onSelect={() => onShow(commit.sha)}>Show changes</MenuItem>],
        [
          <MenuItem onSelect={() => void copyText(commit.sha, "commit SHA")}>
            Copy commit SHA
          </MenuItem>,
          <MenuItem onSelect={() => onCopyMessage(commit)}>
            Copy commit message
          </MenuItem>,
        ],
        [
          url && (
            <MenuItem onSelect={() => void openExternal(url)}>
              Open on {remoteLabel(remote)}
            </MenuItem>
          ),
        ],
      ]}
    />
  );
}

export default function HistoryPane({
  workspaceId,
  remote,
  stamp,
}: {
  workspaceId: string;
  remote: RepositoryRemote | null;
  /** Changes when the repository may have new commits, or what History shows
   * about them (pushed or not, branch names) may have changed. */
  stamp: unknown;
}) {
  const [commits, setCommits] = useState<HistoryCommit[] | null>(null);
  const [hasMore, setHasMore] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  // A failed read shows here, so it never passes for an empty history and
  // clears on the next good one.
  const [loadError, setLoadError] = useState("");
  const [loadingMore, setLoadingMore] = useState(false);
  // The newest first-page read, and the one whose list is on screen. An older
  // page extends only the list it was asked for.
  const newest = useRef(0);
  const shown = useRef(0);
  const olderFor = useRef<number | null>(null);
  const loadFirst = useCallback(async () => {
    const request = ++newest.current;
    try {
      const page = await versionControlClient.history(workspaceId, 0);
      if (request !== newest.current) return;
      shown.current = request;
      setCommits(page.commits);
      setHasMore(page.hasMore);
      setLoadError("");
    } catch (cause) {
      if (request === newest.current)
        setLoadError(workbenchErrorMessage(cause));
    }
  }, [workspaceId]);
  const loadOlder = async (skip: number) => {
    const list = shown.current;
    if (olderFor.current === list) return;
    olderFor.current = list;
    setLoadingMore(true);
    const current = () => newest.current === list;
    try {
      const page = await versionControlClient.history(workspaceId, skip);
      if (!current()) return;
      setCommits((listed) => {
        const seen = new Set((listed ?? []).map((commit) => commit.sha));
        return [
          ...(listed ?? []),
          ...page.commits.filter((commit) => !seen.has(commit.sha)),
        ];
      });
      setHasMore(page.hasMore);
      setLoadError("");
    } catch (cause) {
      if (current()) setLoadError(workbenchErrorMessage(cause));
    } finally {
      if (olderFor.current === list) {
        olderFor.current = null;
        setLoadingMore(false);
      }
    }
  };
  useEffect(() => {
    void loadFirst();
  }, [loadFirst, stamp]);
  const current =
    commits?.find((commit) => commit.sha === selected) ?? commits?.[0] ?? null;
  const menu = useContextMenu<HistoryCommit>();
  // The list holds only each commit's summary, so the full message is read
  // when the menu opens and copying it stays inside the click.
  const [message, setMessage] = useState<{ sha: string; text: string }>();
  const menuSha = menu.target?.sha;
  useEffect(() => {
    if (!menuSha) return;
    let stale = false;
    versionControlClient.commit(workspaceId, menuSha).then(
      (detail) => {
        if (!stale) setMessage({ sha: menuSha, text: detail.message.trim() });
      },
      () => undefined,
    );
    return () => {
      stale = true;
    };
  }, [workspaceId, menuSha]);
  const copyMessage = (commit: HistoryCommit) => {
    if (message?.sha === commit.sha)
      void copyText(message.text, "commit message");
    else
      void versionControlClient
        .commit(workspaceId, commit.sha)
        .then((detail) => detail.message.trim())
        .catch(() => commit.subject)
        .then((text) => copyText(text, "commit message"));
  };
  return (
    <>
      <aside className="vc-list" aria-label="Commits">
        {loadError && (
          <Notice
            tone="error"
            role="alert"
            className="vc-notice"
            action={
              <Button size="sm" onClick={() => void loadFirst()}>
                Retry
              </Button>
            }
          >
            Couldn&rsquo;t read the history. {loadError}
          </Notice>
        )}
        {commits === null ? (
          !loadError && (
            <div className="vc-diff-message">
              <Spinner label="Loading history…" />
            </div>
          )
        ) : commits.length === 0 ? (
          <div className="vc-list-empty">
            <EmptyState compact title="No commits yet." />
          </div>
        ) : (
          <ul className="vc-commits">
            {commits.map((commit) => (
              <li key={commit.sha}>
                <button
                  type="button"
                  className="vc-commit-row ui-row"
                  aria-current={
                    commit.sha === current?.sha ? "true" : undefined
                  }
                  onClick={() => setSelected(commit.sha)}
                  onContextMenu={menu.onContextMenu(commit)}
                  onKeyDown={(event) => menu.onMenuKey(commit, event)}
                >
                  <span className="vc-commit-subject">{commit.subject}</span>
                  <span className="vc-commit-meta">
                    <span title={dateTimeLabel(commit.date) || undefined}>
                      {commit.author} ·{" "}
                      {relativeTime(commit.date) || commit.date}
                    </span>
                    {commit.unpushed && <Tag>Not pushed</Tag>}
                    {commit.refs
                      .filter((name) => !name.includes("/"))
                      .slice(0, 2)
                      .map((name) => (
                        <Tag key={name}>{name}</Tag>
                      ))}
                  </span>
                </button>
              </li>
            ))}
            {hasMore && (
              <li className="vc-list-note">
                <Button
                  disabled={loadingMore}
                  onClick={() => void loadOlder(commits.length)}
                >
                  {loadingMore
                    ? "Loading older commits…"
                    : "Show older commits"}
                </Button>
              </li>
            )}
          </ul>
        )}
        <ContextMenu
          menu={menu}
          label={`Actions for ${menu.target?.subject ?? "this commit"}`}
        >
          {menu.target && (
            <CommitMenuItems
              commit={menu.target}
              remote={remote}
              url={commitUrl(remote, menu.target.sha)}
              onShow={setSelected}
              onCopyMessage={copyMessage}
            />
          )}
        </ContextMenu>
      </aside>
      <section className="vc-detail" aria-label="Commit details">
        {current && (
          <Detail
            key={current.sha}
            workspaceId={workspaceId}
            sha={current.sha}
            remote={remote}
          />
        )}
      </section>
    </>
  );
}
