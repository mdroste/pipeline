//! Keeps a Git read or fetch from acting on a folder's own config.
//!
//! A repository's config travels with the folder, so it can arrive in a zip, on a
//! shared drive, or in a replication package. Git would run its filters, signature
//! programs, and transports during an ordinary `status` or `log`, before the
//! researcher has chosen anything. A fetch is no different: looking at a remote is
//! not a decision to trust the folder. `ReadGuard` lists the config first, which
//! runs nothing, and overrides every `local` and `worktree` key that can start a
//! program, overwrite a file the folder chooses, or redirect a connection. A key
//! from `include.path` reports the scope of the file including it, so those are
//! covered too. The researcher's own settings keep their values, so Git LFS and
//! credential helpers still work.
//!
//! Setting the same key to an empty value is not enough for everything:
//! - `hook.<name>`: these hooks ignore `core.hooksPath`, and Git fails on an empty
//!   command, so a repository's hook gets `enabled=false`.
//! - `core.gitProxy`: the first value wins, so `GIT_PROXY_COMMAND` replaces it.
//! - `remote.<name>.uploadpack`: the first value wins. Reads get no transport at
//!   all, which also stops a partial clone from fetching a missing object, and
//!   every fetch here names the program itself.
//! - `remotes.<group>`: values add up, and a group starts one child fetch per
//!   member, which loses `--upload-pack`. A fetch of a group is refused.
//! - Remote helpers: an address such as `evil::x` starts `git remote-evil`, which
//!   is not a built-in command, so Git falls back to an alias of that name. A fetch
//!   allows only Git's own transports, and every alias the folder sets is emptied,
//!   because `ssh::x` passes that list and has no helper of its own to find.
//! - `remote.<name>.proxy` beats `http.proxy`, and `http.<url>.*` beats the plain
//!   key, so each is replaced under its own name.
//! - `gc.recentObjectsHook`: values add up, so automatic maintenance stays off.
//! - A key holding `=` would end at that `=` under `-c`, so it uses `--config-env`.
//!
//! `status` and `diff` normally start Git inside each submodule to look for
//! uncommitted work, under that repository's own config. Reads skip that, so a
//! submodule shows as changed only when its checked-out commit differs.
//!
//! An honest repository can need its own connection settings, such as a
//! `core.sshCommand` for a second account. A fetch ignores those too, and a failed
//! one says so through `fetch_advice`. Commit, push, and pull's merge run with the
//! repository's config: see `Git::act`.
use super::super::{WorkbenchError, WorkbenchResult};
use super::{capture_git, Git, GitLimits};
use std::collections::BTreeSet;
use std::process::Command;

/// The transports a fetch may use. Anything else is a helper program.
const TRANSPORTS: &str = "https:http:ssh:git:file";

/// Forced on every guarded call, after everything else, whatever any scope says.
const ALWAYS: [&str; 7] = [
    "core.hooksPath=/dev/null",
    "core.fsmonitor=false",
    "log.showSignature=false",
    "diff.submodule=short",
    "protocol.ext.allow=never",
    "maintenance.auto=false",
    "gc.auto=0",
];

/// A key's section, subsection, and variable.
fn parts(key: &str) -> (&str, Option<&str>, &str) {
    let (section, rest) = key.split_once('.').unwrap_or((key, ""));
    match rest.rsplit_once('.') {
        Some((subsection, variable)) => (section, Some(subsection), variable),
        None => (section, None, rest),
    }
}

/// Whether a repository's value for `key` must not reach a read or a fetch. It
/// could start a program, overwrite a file (`http.saveCookies` writes to
/// `http.cookieFile`), or hand the researcher's credentials to another machine
/// (a proxy with checks turned off, or with a certificate authority of its own).
///
/// The rest of Git's command-valued keys are out of reach of those commands:
/// difftools, mergetools, and `submodule.<name>.update` belong to commands that
/// never run here, and Git reads `trace2.*` targets and
/// `uploadpack.packObjectsHook` only from the researcher's own config.
/// `core.hooksPath` and `core.fsmonitor` are in `ALWAYS`.
fn must_override(key: &str) -> bool {
    matches!(
        parts(key),
        ("alias", _, _)
            | (
                "core",
                None,
                "alternaterefscommand" | "askpass" | "editor" | "gitproxy" | "pager" | "sshcommand",
            )
            | ("credential", _, "helper")
            | ("diff", None, "external")
            | ("diff", Some(_), "command" | "textconv")
            | (
                "filter",
                Some(_),
                "clean" | "smudge" | "process" | "required"
            )
            | ("gpg", _, "program")
            | ("gpg", Some("ssh"), "defaultkeycommand")
            | ("hook", Some(_), _)
            | (
                "http",
                _,
                "cookiefile" | "proxy" | "savecookies" | "sslcainfo" | "sslcapath" | "sslverify",
            )
            | ("pager", None, _)
            | ("remote", Some(_), "proxy" | "vcs")
            | ("sequence", None, "editor")
    )
}

/// How to name a key that changes how Git reaches a remote, which an honest
/// repository may need. These are fixed names, so nothing a folder wrote reaches
/// the page, and a key's URL, which can hold a password, is never shown.
fn connection_setting(key: &str) -> Option<&'static str> {
    Some(match parts(key) {
        ("core", None, "askpass") => "core.askPass",
        ("core", None, "gitproxy") => "core.gitProxy",
        ("core", None, "sshcommand") => "core.sshCommand",
        ("credential", _, "helper") => "credential.helper",
        ("http", _, "cookiefile") => "http.cookieFile",
        ("http", _, "proxy") => "http.proxy",
        ("http", _, "sslcainfo") => "http.sslCAInfo",
        ("http", _, "sslcapath") => "http.sslCAPath",
        ("http", _, "sslverify") => "http.sslVerify",
        ("remote", Some(_), "proxy") => "remote.<name>.proxy",
        ("remote", Some(_), "uploadpack") => "remote.<name>.uploadpack",
        ("remote", Some(_), "vcs") => "remote.<name>.vcs",
        _ => return None,
    })
}

/// Whether a remote address names a helper program, as `hg::...` and `s3://...`
/// do, rather than one of the transports in `TRANSPORTS`.
fn names_helper(url: &str) -> bool {
    let end = url
        .find(|c: char| !c.is_ascii_alphanumeric() && !"+-.".contains(c))
        .unwrap_or(url.len());
    let (scheme, rest) = url.split_at(end);
    rest.starts_with("::")
        || (rest.starts_with("://")
            && !matches!(
                scheme.to_ascii_lowercase().as_str(),
                "file" | "git" | "git+ssh" | "http" | "https" | "ssh" | "ssh+git"
            ))
}

/// What replaces a repository's value before the researcher's own come back.
fn neutral(key: &str) -> &'static str {
    match parts(key) {
        // An empty command cannot start, which would end every SSH fetch.
        ("core", None, "sshcommand") => "ssh",
        ("filter", _, "required") | ("http", _, "savecookies") => "false",
        // Git reads an empty value as false.
        ("hook", _, "enabled") | ("http", _, "sslverify") => "true",
        _ => "",
    }
}

/// `filter.<name>.required`, for any key of that filter. Only the keys a
/// repository set are replaced, because Git skips `clean` once `process` has any
/// value, even an empty one. But a required filter with no command fails the read.
fn required_key(key: &str) -> Option<String> {
    let (name, _) = key.strip_prefix("filter.")?.rsplit_once('.')?;
    Some(format!("filter.{name}.required"))
}

/// The hook a `hook.<name>.<key>` setting belongs to.
fn hook_name(key: &str) -> Option<&str> {
    match parts(key) {
        ("hook", name, _) => name,
        _ => None,
    }
}

/// One setting from `git config --list`.
#[derive(Debug, PartialEq)]
struct Setting {
    /// From outside the repository: system, global, the command line.
    trusted: bool,
    key: String,
    value: Option<String>,
}

/// Reads one `key\nvalue` entry, or a bare `key` for a setting with no value.
fn setting(trusted: bool, entry: &[u8]) -> WorkbenchResult<Setting> {
    let (key, value) = match entry.iter().position(|byte| *byte == b'\n') {
        Some(at) => (&entry[..at], Some(&entry[at + 1..])),
        None => (entry, None),
    };
    let name = String::from_utf8_lossy(key);
    // A driver's name may hold any bytes, and an override has to spell it exactly.
    if !trusted && must_override(&name) && std::str::from_utf8(key).is_err() {
        return Err(WorkbenchError::invalid(
            "This folder's Git settings name a program in a way Pipeline can't safely skip.",
        ));
    }
    Ok(Setting {
        trusted,
        key: name.into_owned(),
        value: value.map(|value| String::from_utf8_lossy(value).into_owned()),
    })
}

/// Parses `git config --show-scope --list -z`.
fn scoped(output: &[u8]) -> WorkbenchResult<Vec<Setting>> {
    let mut fields = output.split(|byte| *byte == 0);
    let mut settings = Vec::new();
    while let (Some(scope), Some(entry)) = (fields.next(), fields.next()) {
        settings.push(setting(!matches!(scope, b"local" | b"worktree"), entry)?);
    }
    Ok(settings)
}

/// Parses `git config --list -z` from a scope that isn't trusted.
fn unscoped(output: &[u8]) -> WorkbenchResult<Vec<Setting>> {
    output
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| setting(false, entry))
        .collect()
}

/// The settings that apply to this folder, through `list`, which runs Git, and
/// whether they are every scope's. Git before 2.26 can't report scopes, so it
/// reads the repository's files by name and can't tell which of the
/// researcher's own values to keep.
fn settings(
    list: &dyn Fn(&[&str]) -> WorkbenchResult<Vec<u8>>,
) -> WorkbenchResult<(Vec<Setting>, bool)> {
    match list(&["config", "--show-scope", "--list", "-z"]) {
        Ok(output) => Ok((scoped(&output)?, true)),
        Err(error) if error.message.contains("show-scope") => {
            let local = match list(&["config", "--local", "--includes", "--list", "-z"]) {
                Ok(output) => output,
                // Outside a repository, no repository's config applies.
                Err(error)
                    if error.message.contains("git repository")
                        || error.message.contains("git directory") =>
                {
                    Vec::new()
                }
                Err(error) => return Err(error),
            };
            // Git refuses this unless the repository can have settings per worktree.
            let worktree = list(&["config", "--worktree", "--list", "-z"]).unwrap_or_default();
            let mut settings = unscoped(&local)?;
            settings.extend(unscoped(&worktree)?);
            Ok((settings, false))
        }
        Err(error) => Err(error),
    }
}

/// The researcher's own values for `key`, in the order Git read them.
fn own_values<'a>(settings: &'a [Setting], key: &'a str) -> impl Iterator<Item = &'a Setting> {
    settings
        .iter()
        .filter(move |setting| setting.trusted && setting.key == key)
}

/// The arguments and environment that make one Git call safe in this folder.
#[derive(Debug, Default)]
pub(in super::super) struct ReadGuard {
    args: Vec<String>,
    env: Vec<(String, String)>,
    /// Connection settings of the repository's own that this guard ignores.
    connection: BTreeSet<&'static str>,
    /// Remote names that are also groups, in any scope.
    groups: BTreeSet<String>,
    /// Every setting, kept only when Git reported scopes, so that nothing
    /// `git config --get` could read is missing. A refresh reads values here
    /// instead of starting Git again.
    listing: Option<Vec<Setting>>,
}

impl ReadGuard {
    /// Lists `git`'s folder. `git config` only reads files.
    pub(super) fn of(git: &Git) -> WorkbenchResult<Self> {
        Self::listed_by(&|args| {
            let mut command = git.command();
            command.args(args);
            capture_git(command, &git.root, GitLimits::default())
        })
    }

    pub(super) fn listed_by(
        list: &dyn Fn(&[&str]) -> WorkbenchResult<Vec<u8>>,
    ) -> WorkbenchResult<Self> {
        let (settings, every_scope) = settings(list)?;
        let mut guard = Self::from_settings(&settings);
        if every_scope {
            guard.listing = Some(settings);
        }
        Ok(guard)
    }

    /// What `git config --get <key>` would print for a lowercase `key`, from the
    /// listing: its last value. The inner None stands for a key no scope sets,
    /// where Git fails, and for a last setting with no value, where Git prints an
    /// empty line. None when the listing may lack some scopes, so ask Git.
    pub(in super::super) fn configured(&self, key: &str) -> Option<Option<&str>> {
        let listing = self.listing.as_ref()?;
        Some(
            listing
                .iter()
                .rev()
                .find(|setting| setting.key == key)
                .and_then(|setting| setting.value.as_deref()),
        )
    }

    /// Whether one `git remote -v` can stand in for `git remote get-url` per
    /// remote, as far as the config decides. Not when:
    /// - the listing may lack some scopes;
    /// - `GIT_CONFIG` is set: `git config` then lists that file, which no other
    ///   command reads;
    /// - `transfer.credentialsInUrl` has any value: `get-url` can then fail where
    ///   `remote -v` prints the address;
    /// - an address or a partial-clone filter spans lines, so one remote's line
    ///   could pass for another remote's.
    pub(in super::super) fn remotes_listable(&self) -> bool {
        let Some(listing) = &self.listing else {
            return false;
        };
        std::env::var_os("GIT_CONFIG").is_none()
            && listing.iter().all(|setting| {
                let multiline = matches!(
                    parts(&setting.key),
                    ("remote", Some(_), "url" | "pushurl" | "partialclonefilter")
                ) && setting.value.as_deref().is_some_and(|v| v.contains('\n'));
                setting.key != "transfer.credentialsinurl" && !multiline
            })
    }

    /// Whether the repository's own config (`local` or `worktree`, includes
    /// counted) has a key of remote `name`. `git remote get-url` refuses any
    /// other remote, though `git remote` lists it.
    pub(in super::super) fn remote_in_repository(&self, name: &str) -> bool {
        self.listing.as_ref().is_some_and(|listing| {
            listing.iter().any(|setting| {
                !setting.trusted
                    && matches!(parts(&setting.key), ("remote", Some(sub), _) if sub == name)
            })
        })
    }

    /// The filter `git remote -v` prints after a partial clone's address: the
    /// last `remote.<name>.partialclonefilter`, unless that one has no value.
    pub(in super::super) fn partial_clone_filter(&self, name: &str) -> Option<&str> {
        let key = format!("remote.{name}.partialclonefilter");
        self.configured(&key).flatten()
    }

    fn from_settings(settings: &[Setting]) -> Self {
        let mut named = BTreeSet::new();
        let mut connection = BTreeSet::new();
        let groups = settings
            .iter()
            .filter_map(|setting| setting.key.strip_prefix("remotes."))
            .map(str::to_string)
            .collect();
        for setting in settings.iter().filter(|setting| !setting.trusted) {
            connection.extend(connection_setting(&setting.key));
            let helper = matches!(parts(&setting.key), ("remote", Some(_), "url"))
                && setting.value.as_deref().is_some_and(names_helper);
            if helper {
                connection.insert("remote.<name>.url");
            }
            if must_override(&setting.key) {
                named.extend(required_key(&setting.key));
                named.insert(setting.key.clone());
            }
        }
        let mut guard = Self {
            connection,
            groups,
            ..Self::default()
        };
        let mut hooks_off = BTreeSet::new();
        for key in &named {
            // A name the researcher also uses stays theirs, so it comes back below
            // with only their command and events. Any other hook is the folder's.
            if let Some(name) = hook_name(key) {
                let command = format!("hook.{name}.command");
                if own_values(settings, &command).next().is_none() {
                    hooks_off.insert(format!("hook.{name}.enabled"));
                    continue;
                }
            }
            guard.set(key, Some(neutral(key)));
            // What Git would have read had the repository not set this key.
            for own in own_values(settings, key) {
                guard.set(key, own.value.as_deref());
            }
        }
        for key in &hooks_off {
            guard.set(key, Some("false"));
        }
        if named.contains("core.gitproxy") {
            guard.env.push(("GIT_PROXY_COMMAND".into(), String::new()));
        }
        for always in ALWAYS {
            guard.args.extend(["-c".to_string(), always.to_string()]);
        }
        guard
    }

    fn set(&mut self, key: &str, value: Option<&str>) {
        if key.contains('=') {
            let name = format!("PIPELINE_GIT_VALUE_{}", self.env.len());
            self.args.push(format!("--config-env={key}={name}"));
            self.env.push((name, value.unwrap_or_default().to_string()));
        } else {
            self.args.push("-c".to_string());
            self.args.push(match value {
                Some(value) => format!("{key}={value}"),
                None => key.to_string(),
            });
        }
    }

    fn prepare(&self, command: &mut Command) {
        command
            .envs(self.env.iter().map(|(name, value)| (name, value)))
            .arg("--no-optional-locks")
            .args(&self.args);
    }

    /// Prepares `command` to read: it cannot change the repository, reach a
    /// remote, or start a program the folder's config names.
    pub(in super::super) fn read(&self, command: &mut Command, args: &[&str]) {
        command.env("GIT_ALLOW_PROTOCOL", "none");
        self.prepare(command);
        match args.split_first() {
            Some((verb, rest)) if matches!(*verb, "status" | "diff") => {
                command
                    .args([*verb, "--ignore-submodules=dirty"])
                    .args(rest);
            }
            _ => {
                command.args(args);
            }
        }
    }

    /// Prepares `command` to fetch `remote`, with `options` for that one fetch.
    /// Everything that keeps it safe is here, so no route can leave any of it out.
    /// Git's own transports are allowed, and nothing the folder's config names
    /// applies. Refused when `remote` is a group, which nothing here can make safe.
    pub(in super::super) fn fetch(
        &self,
        command: &mut Command,
        options: &[&str],
        remote: &str,
    ) -> WorkbenchResult<()> {
        if self.groups.contains(remote) {
            return Err(WorkbenchError::invalid(
                "This remote is a group of remotes (remotes.<group>). Pipeline doesn't fetch \
                 groups, because each member would use the folder's own Git settings. If you \
                 set this up yourself, run `git fetch` from a terminal in this folder.",
            ));
        }
        command
            .env("GIT_ALLOW_PROTOCOL", TRANSPORTS)
            .env("GIT_NO_LAZY_FETCH", "1");
        self.prepare(command);
        command
            .args([
                "fetch",
                "--upload-pack=git-upload-pack",
                "--no-recurse-submodules",
            ])
            .args(options)
            .args(["--", remote]);
        Ok(())
    }

    /// What a failed fetch should add when the folder's own config chooses how to
    /// connect. It works from a terminal, so Git's error alone would not explain it.
    pub(in super::super) fn fetch_advice(&self) -> Option<String> {
        if self.connection.is_empty() {
            return None;
        }
        let settings = Vec::from_iter(self.connection.iter().copied()).join(", ");
        Some(format!(
            "This folder's own Git settings choose how to connect ({settings}). Pipeline \
             doesn't use them here, because a folder you were sent could use them to run a \
             program. If you set them up yourself, run `git fetch` from a terminal in this \
             folder."
        ))
    }
}

#[cfg(test)]
mod key_tests;
