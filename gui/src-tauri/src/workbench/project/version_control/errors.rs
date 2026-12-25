//! Turns Git's error output into what a researcher can act on. Text that reaches
//! the page first loses any credentials embedded in a remote address.
use super::super::WorkbenchError;
use super::repository;
use regex::Regex;
use std::sync::OnceLock;

const PREFIX: &str = "Git task setup failed: ";

fn redact(message: &str) -> String {
    static USERINFO: OnceLock<Regex> = OnceLock::new();
    USERINFO
        .get_or_init(|| Regex::new(r"://[^/@\s]+@").expect("static pattern"))
        .replace_all(message, "://")
        .into_owned()
}

/// Git's own words, without our prefix or embedded credentials.
pub(super) fn raw(message: &str) -> String {
    redact(message.trim_start_matches(PREFIX).trim())
}

/// The remote's host, unless its address has none to name.
fn host_of(remote: Option<&repository::RepositoryRemote>) -> Option<&str> {
    remote
        .map(|remote| remote.host.as_str())
        .filter(|host| !host.is_empty())
}

/// The host as researchers know it.
fn host_name(remote: Option<&repository::RepositoryRemote>) -> &str {
    match remote.and_then(|remote| remote.provider.as_deref()) {
        Some("github") => "GitHub",
        Some("bitbucket") => "Bitbucket",
        Some("overleaf") => "Overleaf",
        _ => host_of(remote).unwrap_or("the remote"),
    }
}

/// Why a host turned this computer away. Each has its own next step, and none is
/// a fault in Pipeline.
#[derive(Clone, Copy, PartialEq)]
enum Refusal {
    /// Git had no sign-in to send.
    NoSignIn,
    /// The host turned down the sign-in Git sent.
    SignIn,
    SshKey,
    /// Bitbucket stopped taking SSH at bitbucket.org in December 2026.
    SshMoved,
}

impl Refusal {
    fn of(text: &str, remote: Option<&repository::RepositoryRemote>) -> Option<Self> {
        let any = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));
        if text.contains("Permission denied (publickey") {
            Some(Self::SshKey)
        } else if host_of(remote) == Some("bitbucket.org")
            && text.contains("moved")
            && text.contains("ssh.bitbucket.org")
        {
            // An SSH config can already send bitbucket.org to the new host, so
            // the new name alone doesn't mean the address is out of date.
            Some(Self::SshMoved)
        } else if any(&[
            "could not read Username",
            "could not read Password",
            "terminal prompts disabled",
        ]) {
            Some(Self::NoSignIn)
        } else if any(&[
            "Authentication failed",
            "Invalid username or",
            "The requested URL returned error: 401",
            "The requested URL returned error: 403",
            "The requested URL returned error: 410",
        ]) {
            Some(Self::SignIn)
        } else {
            None
        }
    }

    /// The error code the page picks its button by (`GitProblem.tsx`).
    fn code(self) -> &'static str {
        match self {
            Self::NoSignIn | Self::SignIn => "git_sign_in",
            Self::SshKey => "git_ssh_key",
            Self::SshMoved => "git_ssh_moved",
        }
    }

    /// `command` is what to run in the project folder to make Git ask for a sign-in.
    fn advice(self, remote: Option<&repository::RepositoryRemote>, command: &str) -> String {
        let host = host_name(remote);
        let opening = if host == "the remote" {
            "The remote"
        } else {
            host
        };
        let provider = remote.and_then(|remote| remote.provider.as_deref());
        let problem = match self {
            Self::SshMoved => {
                let (owner, repo) = remote.map_or(("", ""), |r| (&r.owner, &r.repo));
                return format!("Bitbucket moved its SSH address from bitbucket.org to ssh.bitbucket.org. This repository is now at git@ssh.bitbucket.org:{owner}/{repo}.git.");
            }
            Self::SshKey => {
                let moved = if host_of(remote) == Some("ssh.bitbucket.org") {
                    " If your SSH config has a section for bitbucket.org, change it to ssh.bitbucket.org."
                } else {
                    ""
                };
                return format!("{opening} did not accept an SSH key from this computer. Add your public key to your account there, then try again.{moved}");
            }
            Self::NoSignIn => format!("This computer has no saved Git sign-in for {host}."),
            Self::SignIn => format!("{opening} refused the Git sign-in saved on this computer."),
        };
        let next = match provider {
            Some("github") => "Install GitHub CLI and run `gh auth login`, or install Git Credential Manager, then try again.".to_string(),
            Some("bitbucket") => {
                let retired = if self == Self::SignIn {
                    "App passwords no longer work. "
                } else {
                    ""
                };
                format!("{retired}Create an API token that can read and write Bitbucket repositories. Then run `{command}` in a terminal in the project folder and sign in with your Bitbucket username, using the token as the password.")
            }
            _ => format!("Run `{command}` in a terminal in the project folder and sign in there, then try again."),
        };
        format!("{problem} {next}")
    }
}

/// A failed action as the page shows it, with a code when it has its own next step.
pub(super) fn problem(
    message: &str,
    remote: Option<&repository::RepositoryRemote>,
) -> WorkbenchError {
    coded(message, remote, explain(message, remote))
}

/// `problem` for a clone, which has no repository to run `git fetch` in yet.
pub(super) fn clone_problem(
    message: &str,
    remote: Option<&repository::RepositoryRemote>,
) -> WorkbenchError {
    let advice = explain_with(message, remote, "git clone <address> .");
    coded(message, remote, format!("Cloning did not finish. Inspect the destination before retrying; any partial files remain available. {advice}"))
}

fn coded(
    message: &str,
    remote: Option<&repository::RepositoryRemote>,
    shown: String,
) -> WorkbenchError {
    let mut error = WorkbenchError::invalid(shown);
    if let Some(refusal) = Refusal::of(&raw(message), remote) {
        error.code = refusal.code().to_string();
    }
    error
}

/// The advice for a failed action, or Git's own message when none fits.
pub(in super::super) fn explain(
    message: &str,
    remote: Option<&repository::RepositoryRemote>,
) -> String {
    explain_with(message, remote, "git fetch")
}

fn explain_with(
    message: &str,
    remote: Option<&repository::RepositoryRemote>,
    command: &str,
) -> String {
    let text = raw(message);
    let has = |needle: &str| text.contains(needle);
    let host = host_of(remote).unwrap_or("the remote");
    if has("Stopped before Git finished") {
        "Stopped. Nothing further was sent or received.".to_string()
    } else if has("Git operation timed out") {
        "Git took too long and was stopped. Check the repository before you try again.".to_string()
    } else if has("Host key verification failed") {
        format!("Your computer has not trusted {host} yet. Connect once from a terminal with `ssh -T git@{host}`, then try again.")
    } else if let Some(refusal) = Refusal::of(&text, remote) {
        refusal.advice(remote, command)
    } else if has("Repository not found") || has("does not appear to be a git repository") {
        format!("{host} has no such repository, or your account cannot see it. Check the address and your access.")
    } else if has("Could not resolve host")
        || has("Could not connect")
        || has("Failed to connect to")
        || has("Connection timed out")
        || has("Operation timed out")
    {
        format!("Could not reach {host}. Check your internet connection.")
    } else if has("GH001") || has("exceeds GitHub's file size limit") {
        "GitHub refused a file over its 100 MB limit. Use Undo last commit, add the file to .gitignore, and commit again.".to_string()
    } else if has("not be found on any remote") {
        "A submodule here has commits that aren't on its own remote yet. Publish them from the submodule's folder, then push again.".to_string()
    } else if rejected_push(&text) {
        // Pull appears only once the page knows about those commits.
        "The remote has commits you don't have yet. Check for updates in the … menu, then Pull and push again.".to_string()
    } else if has("would be overwritten") {
        "Your uncommitted changes would be overwritten. Commit or discard them first, then try again.".to_string()
    } else if has("refusing to merge unrelated histories") {
        "This repository and the remote have no history in common. Connect an empty remote repository instead.".to_string()
    } else if has("Please tell me who you are") || has("empty ident") {
        "Git needs your name and email before it can commit.".to_string()
    } else if has("gpg failed to sign") || has("failed to sign the data") {
        "Git could not sign this commit. Check your signing setup from a terminal.".to_string()
    } else if has("index.lock") {
        "Another Git program is using this repository. If none is running, delete the file .git/index.lock and try again.".to_string()
    } else if has("nothing to commit") || has("nothing added to commit") {
        "Git found nothing to commit in those files. Changes inside a submodule are committed in the submodule.".to_string()
    } else if has("dubious ownership") {
        repository_problem(&text).unwrap_or(text)
    } else {
        text
    }
}

fn rejected_push(text: &str) -> bool {
    text.contains("fetch first") || text.contains("non-fast-forward")
}

/// The advice for a failed first push. A branch with no upstream can't be pulled
/// from this page, so a remote with its own history needs a different answer.
pub(super) fn publish_problem(
    message: &str,
    remote: Option<&repository::RepositoryRemote>,
    branch: &str,
) -> WorkbenchError {
    if rejected_push(&raw(message)) {
        WorkbenchError::invalid(format!("This remote already has its own commits on {branch}, and this page can't combine them with yours. Choose Change remote… in the … menu to connect an empty repository, or combine the two from a terminal."))
    } else {
        problem(message, remote)
    }
}

/// Whether the failure comes from the stand-in for Git on a Mac with no developer
/// tools, rather than from the folder.
pub(super) fn needs_developer_tools(message: &str) -> bool {
    message.contains("xcode-select") || message.contains("xcrun: error")
}

/// Why Git could not read a folder, or None when it simply holds no repository.
pub(super) fn repository_problem(message: &str) -> Option<String> {
    if message.contains("dubious ownership") {
        return Some("Git refuses to read this folder because it belongs to another user account. Trust it from a terminal with `git config --global --add safe.directory <folder>`.".to_string());
    }
    (!message.contains("not a git repository")).then(|| raw(message))
}

#[cfg(test)]
mod error_tests {
    use super::*;

    fn remote(url: &str) -> repository::RepositoryRemote {
        repository::parse_remote("origin", url).unwrap()
    }

    #[test]
    fn credentials_in_remote_addresses_never_reach_the_page() {
        let text = explain(
            "Git task setup failed: fatal: unable to update https://someone:ghp_secret@example.org/a/b.git",
            None,
        );
        assert!(!text.contains("ghp_secret"), "{text}");
        assert!(text.contains("https://example.org/a/b.git"), "{text}");
    }

    #[test]
    fn sign_in_failures_name_what_each_host_accepts() {
        let failure = "remote: Invalid credentials\nfatal: Authentication failed for 'x'";
        let shown = |url: &str| {
            let error = problem(failure, Some(&remote(url)));
            assert_eq!(error.code, "git_sign_in", "{url}");
            error.message
        };
        assert!(shown("https://github.com/a/b").contains("gh auth login"));
        let bitbucket = shown("https://bitbucket.org/a/b");
        assert!(bitbucket.contains("refused"), "{bitbucket}");
        assert!(bitbucket.contains("App passwords no longer"), "{bitbucket}");
        assert!(shown("https://git.overleaf.com/abc").contains("Overleaf refused"));
        assert!(shown("https://git.example.org/a/b").contains("git.example.org refused"));
    }

    #[test]
    fn a_sign_in_that_was_never_saved_is_not_called_refused() {
        for failure in [
            "fatal: could not read Password for 'https://ada@bitbucket.org': terminal prompts disabled",
            "fatal: could not read Username for 'https://bitbucket.org': terminal prompts disabled",
        ] {
            let error = problem(failure, Some(&remote("https://ada@bitbucket.org/a/b")));
            assert_eq!(error.code, "git_sign_in");
            let text = error.message;
            assert!(text.starts_with("This computer has no saved Git sign-in for Bitbucket."), "{text}");
            assert!(text.contains("API token") && text.contains("`git fetch`"), "{text}");
            assert!(!text.contains("App passwords"), "{text}");
        }
    }

    #[test]
    fn a_clone_never_suggests_a_fetch_in_an_empty_folder() {
        let error = clone_problem(
            "fatal: could not read Username for 'https://bitbucket.org': terminal prompts disabled",
            Some(&remote("https://bitbucket.org/a/b")),
        );
        assert_eq!(error.code, "git_sign_in");
        assert!(error.message.contains("`git clone <address> .`"));
        assert!(!error.message.contains("git fetch"));
    }

    #[test]
    fn a_refused_ssh_key_is_not_answered_with_a_token() {
        let failure = "git@ssh.bitbucket.org: Permission denied (publickey).\nfatal: Could not read from remote repository.";
        let error = problem(failure, Some(&remote("git@ssh.bitbucket.org:a/b.git")));
        assert_eq!(error.code, "git_ssh_key");
        assert!(error
            .message
            .contains("Bitbucket did not accept an SSH key"));
        assert!(error.message.contains("section for bitbucket.org"));
        assert!(!error.message.contains("API token"));
    }

    #[test]
    fn bitbuckets_old_ssh_address_gets_the_new_one() {
        let failure = "We have moved our SSH host to ssh.bitbucket.org. The old host bitbucket.org doesn't accept SSH connections and customers need to update Bitbucket host configuration to continue.\nfatal: Could not read from remote repository.";
        let error = problem(failure, Some(&remote("git@bitbucket.org:lab/minwage.git")));
        assert_eq!(error.code, "git_ssh_moved");
        assert!(error
            .message
            .contains("git@ssh.bitbucket.org:lab/minwage.git"));
        // An old address that the SSH config already redirects.
        for (failure, code) in [
            (
                "git@ssh.bitbucket.org: Permission denied (publickey).",
                "git_ssh_key",
            ),
            (
                "ssh: connect to host ssh.bitbucket.org port 22: Operation timed out",
                "invalid_input",
            ),
        ] {
            let error = problem(failure, Some(&remote("git@bitbucket.org:lab/minwage.git")));
            assert_eq!(error.code, code, "{failure}");
        }
    }

    #[test]
    fn other_failures_keep_the_ordinary_code() {
        let error = problem("fatal: Could not resolve host: github.com", None);
        assert_eq!(error.code, "invalid_input");
    }

    #[test]
    fn a_rejected_push_asks_for_a_pull() {
        assert!(explain(
            "! [rejected] main -> main (fetch first)\nerror: failed to push",
            None
        )
        .starts_with("The remote has commits"));
    }

    #[test]
    fn a_remote_with_no_host_is_never_named_by_an_empty_string() {
        let remote = repository::RepositoryRemote {
            name: "origin".into(),
            host: String::new(),
            owner: String::new(),
            repo: String::new(),
            provider: None,
            web_url: None,
        };
        let refused = explain("fatal: Authentication failed for 'x'", Some(&remote));
        assert!(refused.starts_with("The remote refused"), "{refused}");
        let offline = explain("fatal: Could not connect to server", Some(&remote));
        assert!(offline.contains("reach the remote."), "{offline}");
    }

    #[test]
    fn a_connection_that_timed_out_is_not_git_taking_too_long() {
        for failure in [
            "ssh: connect to host github.com port 22: Operation timed out\nfatal: Could not read from remote repository.",
            "ssh: connect to host github.com port 22: Connection timed out",
            "fatal: unable to access 'https://github.com/a/b/': Failed to connect to github.com port 443 after 75003 ms: Couldn't connect to server",
        ] {
            let text = explain(failure, Some(&remote("https://github.com/a/b")));
            assert_eq!(
                text, "Could not reach github.com. Check your internet connection.",
                "{failure}"
            );
        }
        let stopped = explain(
            "Git operation timed out; inspect task state before retrying",
            None,
        );
        assert!(stopped.starts_with("Git took too long"), "{stopped}");
    }

    #[test]
    fn the_developer_tools_stand_in_is_not_a_folder_problem() {
        for message in [
            "Git task setup failed: xcode-select: note: No developer tools were found, requesting install.",
            "Git task setup failed: xcrun: error: invalid active developer path (/Library/Developer/CommandLineTools), missing xcrun",
        ] {
            assert!(needs_developer_tools(message), "{message}");
        }
        assert!(!needs_developer_tools(
            "fatal: not a git repository (or any of the parent directories): .git"
        ));
    }
}
