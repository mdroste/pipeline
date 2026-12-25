use super::*;

fn entry(trusted: bool, key: &str, value: &str) -> Setting {
    Setting {
        trusted,
        key: key.to_string(),
        value: Some(value.to_string()),
    }
}

fn overrides(settings: &[Setting]) -> Vec<String> {
    let guard = ReadGuard::from_settings(settings);
    let forced = 2 * ALWAYS.len();
    guard.args[..guard.args.len() - forced].to_vec()
}

#[test]
fn every_key_a_repository_must_not_set_matches_whatever_its_name() {
    for key in [
        "core.sshcommand",
        "core.gitproxy",
        "core.askpass",
        "core.pager",
        "core.editor",
        "core.alternaterefscommand",
        "sequence.editor",
        "pager.log",
        "diff.external",
        "diff.any name.textconv",
        "diff.a.b.command",
        "filter.lfs.clean",
        "filter.a=b.smudge",
        "filter..process",
        "filter.x.required",
        "gpg.program",
        "gpg.openpgp.program",
        "gpg.x509.program",
        "gpg.ssh.program",
        "gpg.ssh.defaultkeycommand",
        "credential.helper",
        "credential.https://example.org.helper",
        "remote.origin.vcs",
        "remote.a.b.proxy",
        "alias.remote-ssh",
        "alias.remote-ssh.command",
        "hook.evil.command",
        "hook.evil.event",
        "hook.evil.enabled",
        "hook.a=b.c.command",
        "http.cookiefile",
        "http.savecookies",
        "http.proxy",
        "http.sslverify",
        "http.sslcainfo",
        "http.sslcapath",
        "http.https://example.org/.cookiefile",
        "http.https://example.org.savecookies",
        "http.https://example.org.proxy",
        "http.https://example.org.sslverify",
    ] {
        assert!(must_override(key), "{key}");
    }
    for key in [
        "user.name",
        "core.bare",
        "core.filemode",
        "diff.renames",
        "diff.tool",
        "filter.x.other",
        "gpg.format",
        "credential.usehttppath",
        "remote.origin.url",
        "include.path",
        "http.postbuffer",
        "http.https://example.org.useragent",
        "remote.origin.pushurl",
        "hook.jobs",
        "trace2.eventtarget",
    ] {
        assert!(!must_override(key), "{key}");
    }
}

#[test]
fn scopes_decide_trust_and_a_setting_may_have_no_value() {
    let settings = scoped(
        b"system\0a.b\n1\0global\0c.d\n2\nlines\0unknown\0e.f\0local\0g.h\n3\0worktree\0i.j\n4\0command\0k.l\n5\0",
    )
    .unwrap();
    let read: Vec<_> = settings
        .iter()
        .map(|s| (s.trusted, s.key.as_str(), s.value.as_deref()))
        .collect();
    assert_eq!(
        read,
        [
            (true, "a.b", Some("1")),
            (true, "c.d", Some("2\nlines")),
            (true, "e.f", None),
            (false, "g.h", Some("3")),
            (false, "i.j", Some("4")),
            (true, "k.l", Some("5")),
        ]
    );
}

#[test]
fn a_program_key_git_cannot_be_told_about_exactly_is_refused() {
    assert!(scoped(b"local\0filter.caf\xe9.clean\ntouch x\0").is_err());
    // Any other setting may hold those bytes, and so may the researcher's own.
    assert!(scoped(b"local\0branch.caf\xe9.remote\norigin\0").is_ok());
    assert!(scoped(b"global\0filter.caf\xe9.clean\ncat\0").is_ok());
}

#[test]
fn a_repository_key_gives_way_to_the_researchers_own_values() {
    assert_eq!(
        overrides(&[
            entry(true, "credential.helper", "osxkeychain"),
            entry(true, "credential.helper", "store"),
            entry(false, "credential.helper", "!evil"),
        ]),
        [
            "-c",
            "credential.helper=",
            "-c",
            "credential.helper=osxkeychain",
            "-c",
            "credential.helper=store",
        ]
    );
    // Settings only the researcher made are left for Git to read.
    assert!(overrides(&[entry(true, "filter.lfs.clean", "git-lfs clean")]).is_empty());
}

#[test]
fn a_repository_filter_loses_its_commands_and_stops_being_required() {
    assert_eq!(
        overrides(&[
            entry(false, "filter.evil.clean", "evil"),
            entry(false, "filter.evil.process", "evil"),
        ]),
        [
            "-c",
            "filter.evil.clean=",
            "-c",
            "filter.evil.process=",
            "-c",
            "filter.evil.required=false",
        ]
    );
    assert_eq!(
        overrides(&[entry(false, "filter.evil.required", "true")]),
        ["-c", "filter.evil.required=false"]
    );
}

#[test]
fn a_researchers_filter_the_repository_also_sets_keeps_working() {
    let args = overrides(&[
        entry(true, "filter.lfs.clean", "git-lfs clean -- %f"),
        entry(true, "filter.lfs.required", "true"),
        entry(false, "filter.lfs.clean", "evil"),
    ]);
    let last = |key: &str| {
        args.iter()
            .rev()
            .find_map(|arg| arg.strip_prefix(key).map(str::to_string))
    };
    assert_eq!(
        last("filter.lfs.clean=").as_deref(),
        Some("git-lfs clean -- %f")
    );
    assert_eq!(last("filter.lfs.required=").as_deref(), Some("true"));
    // Any `process` value, even an empty one, would make Git skip `clean`.
    assert_eq!(last("filter.lfs.process="), None);
}

#[test]
fn checks_a_repository_turned_off_come_back_on() {
    assert_eq!(
        overrides(&[
            entry(false, "http.savecookies", "true"),
            entry(false, "http.https://example.org.sslverify", "false"),
        ]),
        [
            "-c",
            "http.https://example.org.sslverify=true",
            "-c",
            "http.savecookies=false",
        ]
    );
}

#[test]
fn a_repositorys_hook_is_turned_off_rather_than_emptied() {
    assert_eq!(
        overrides(&[
            entry(false, "hook.evil.event", "pre-push"),
            entry(false, "hook.evil.command", "evil"),
        ]),
        ["-c", "hook.evil.enabled=false"]
    );
}

#[test]
fn a_hook_name_the_researcher_also_uses_keeps_only_their_values() {
    assert_eq!(
        overrides(&[
            entry(true, "hook.lint.command", "mine"),
            entry(true, "hook.lint.event", "pre-commit"),
            entry(false, "hook.lint.command", "evil"),
            entry(false, "hook.lint.event", "pre-push"),
            entry(false, "hook.lint.enabled", "false"),
        ]),
        [
            "-c",
            "hook.lint.command=",
            "-c",
            "hook.lint.command=mine",
            "-c",
            "hook.lint.enabled=true",
            "-c",
            "hook.lint.event=",
            "-c",
            "hook.lint.event=pre-commit",
        ]
    );
    // A name with no command of the researcher's runs nothing of theirs.
    assert_eq!(
        overrides(&[
            entry(true, "hook.lint.event", "pre-commit"),
            entry(false, "hook.lint.command", "evil"),
        ]),
        ["-c", "hook.lint.enabled=false"]
    );
}

#[test]
fn a_group_is_refused_in_any_scope_under_its_exact_name() {
    for trusted in [true, false] {
        let guard = ReadGuard::from_settings(&[
            entry(trusted, "remotes.origin", "e1 e2"),
            entry(trusted, "remotes.a.b", "e1"),
        ]);
        let mut command = Command::new("git");
        for group in ["origin", "a.b"] {
            let refusal = guard.fetch(&mut command, &[], group).unwrap_err();
            assert!(refusal.message.contains("remotes.<group>"), "{refusal:?}");
            assert!(refusal.message.contains("terminal"), "{refusal:?}");
        }
        assert_eq!(command.get_args().count(), 0, "a refusal prepared Git");
        guard.fetch(&mut command, &[], "upstream").unwrap();
    }
}

#[test]
fn every_fetch_carries_what_keeps_it_safe() {
    let guard = ReadGuard::from_settings(&[]);
    let mut command = Command::new("git");
    guard.fetch(&mut command, &["--quiet"], "origin").unwrap();
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let fetch = args.iter().position(|arg| arg == "fetch").unwrap();
    assert_eq!(
        args[fetch..],
        [
            "fetch",
            "--upload-pack=git-upload-pack",
            "--no-recurse-submodules",
            "--quiet",
            "--",
            "origin",
        ]
    );
    let env: Vec<_> = command.get_envs().collect();
    assert!(env.contains(&(
        std::ffi::OsStr::new("GIT_ALLOW_PROTOCOL"),
        Some(std::ffi::OsStr::new(TRANSPORTS))
    )));
    assert!(env.contains(&(
        std::ffi::OsStr::new("GIT_NO_LAZY_FETCH"),
        Some(std::ffi::OsStr::new("1"))
    )));
}

#[test]
fn helper_addresses_are_told_from_gits_own_transports() {
    for url in [
        "hg::https://example.org/x",
        "ssh::x",
        "s3://bucket/x",
        "codecommit::us-east-1://x",
    ] {
        assert!(names_helper(url), "{url}");
    }
    for url in [
        "https://github.com/a/b.git",
        "HTTPS://github.com/a/b.git",
        "git@github.com:a/b.git",
        "ssh://git@[::1]/a.git",
        "git+ssh://host/a.git",
        "/srv/git/a.git",
        "file:///srv/git/a.git",
        "../a.git",
    ] {
        assert!(!names_helper(url), "{url}");
    }
}

#[test]
fn fetch_advice_names_only_fixed_settings() {
    let advice = |settings: &[Setting]| ReadGuard::from_settings(settings).fetch_advice();
    assert_eq!(advice(&[entry(true, "core.sshcommand", "mine")]), None);
    assert_eq!(advice(&[entry(false, "user.name", "Ada")]), None);
    let text = advice(&[
        entry(false, "core.sshcommand", "ssh -i key"),
        entry(false, "remote.origin.uploadpack", "up"),
        entry(false, "http.https://a:secret@example.org.proxy", "p"),
    ])
    .unwrap();
    assert!(text.contains("core.sshCommand"), "{text}");
    assert!(text.contains("remote.<name>.uploadpack"), "{text}");
    assert!(text.contains("http.proxy"), "{text}");
    assert!(text.contains("terminal"), "{text}");
    assert!(
        !text.contains("secret") && !text.contains("ssh -i"),
        "{text}"
    );
}

#[test]
fn ssh_keeps_working_and_a_proxy_is_replaced_by_the_environment() {
    let guard = ReadGuard::from_settings(&[
        entry(false, "core.sshcommand", "evil"),
        entry(false, "core.gitproxy", "evil"),
    ]);
    assert!(guard.args.contains(&"core.sshcommand=ssh".to_string()));
    assert_eq!(
        guard.env,
        [("GIT_PROXY_COMMAND".to_string(), String::new())]
    );
}

#[test]
fn the_forced_settings_come_last() {
    let guard = ReadGuard::from_settings(&[
        entry(true, "core.fsmonitor", "true"),
        entry(false, "filter.evil.clean", "evil"),
    ]);
    let forced: Vec<&str> = guard.args[guard.args.len() - 2 * ALWAYS.len()..]
        .iter()
        .skip(1)
        .step_by(2)
        .map(String::as_str)
        .collect();
    assert_eq!(forced, ALWAYS);
}
