// A failed Git action or refresh, with the button that fixes it when there is one.
import { open as openExternal } from "@tauri-apps/plugin-shell";
import { Button, Notice } from "../../ui";
import type { RepositoryRemote } from "../../lib/repositoryClient";
import type { VersionControlAction } from "../../lib/versionControlClient";
import ReportIssueLink from "../ReportIssueLink";

const BITBUCKET_TOKENS =
  "https://id.atlassian.com/manage-profile/security/api-tokens";

/** Codes from workbench::project::version_control. The host turned this computer
 * away, or Pipeline kept files that aren't in Git or a branch with no destination,
 * so there is no bug to report. */
const REFUSALS = [
  "git_sign_in",
  "git_ssh_key",
  "git_ssh_moved",
  "git_files_in_the_way",
  "git_no_destination",
];

/** Shows a `command` in the message as code. */
const withCommands = (message: string) =>
  message.split(/(`[^`\n]+`)/).map((part, index) =>
    index % 2 ? (
      <code key={index} className="font-mono whitespace-nowrap">
        {part.slice(1, -1)}
      </code>
    ) : (
      part
    ),
  );

export default function GitProblem({
  message,
  code,
  remote = null,
  busy,
  onAct,
}: {
  message: string;
  code: string;
  remote?: RepositoryRemote | null;
  busy: boolean;
  onAct: (action: VersionControlAction) => Promise<boolean>;
}) {
  let action;
  if (code === "git_sign_in" && remote?.provider === "bitbucket")
    action = (
      <Button size="sm" onClick={() => void openExternal(BITBUCKET_TOKENS)}>
        Create API token
      </Button>
    );
  else if (code === "git_ssh_moved" && remote)
    action = (
      <Button
        size="sm"
        disabled={busy}
        onClick={() =>
          void onAct({
            kind: "setRemote",
            url: `git@ssh.bitbucket.org:${remote.owner}/${remote.repo}.git`,
          })
        }
      >
        Update address
      </Button>
    );
  return (
    <Notice tone="error" role="alert" className="vc-notice" action={action}>
      {withCommands(message)}
      {!REFUSALS.includes(code) && <ReportIssueLink />}
    </Notice>
  );
}
