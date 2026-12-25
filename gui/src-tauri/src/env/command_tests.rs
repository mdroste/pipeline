use super::*;

fn write_fixture(path: &Path, contents: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

#[test]
fn caller_scoped_windows_resolution_supports_extensions_and_relative_path_entries() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("tools α space");
    write_fixture(&directory.join("Python.EXE"), "native fixture");
    write_fixture(
        &directory.join("unsafe.cmd"),
        "@echo arbitrary batch wrapper",
    );
    let path = std::env::join_paths([Path::new("tools α space")]).unwrap();
    for name in [
        "python".to_owned(),
        "python.exe".to_owned(),
        directory.join("Python.EXE").to_string_lossy().into_owned(),
    ] {
        let resolved = super::resolve_command_at(
            &name,
            &path,
            temp.path(),
            true,
            Some(OsStr::new(".EXE;.CMD")),
        )
        .unwrap();
        assert_windows_path_eq(resolved.program(), &directory.join("Python.EXE"));
        assert!(resolved.prefix_args().is_empty());
    }
    assert!(super::resolve_command_at("unsafe", &path, temp.path(), true, None).is_none());
}

fn assert_windows_path_eq(actual: &Path, expected: &Path) {
    assert!(
        actual
            .to_string_lossy()
            .eq_ignore_ascii_case(&expected.to_string_lossy()),
        "{} != {}",
        actual.display(),
        expected.display()
    );
}

fn write_node_shim(path: &Path, package_entrypoint: &str) {
    write_fixture(
        path,
        &format!(
            r#"@ECHO off
GOTO start
:find_dp0
SET dp0=%~dp0
EXIT /b
:start
SETLOCAL
CALL :find_dp0
IF EXIST "%dp0%\node.exe" (
  SET "_prog=%dp0%\node.exe"
) ELSE (
  SET "_prog=node"
  SET PATHEXT=%PATHEXT:;.JS;=;%
)
endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\{package_entrypoint}" %*
"#
        ),
    );
}

#[test]
fn windows_js_npm_shim_resolves_to_node_and_preserves_untrusted_arguments() {
    let temp = tempfile::tempdir().unwrap();
    let npm_dir = temp.path().join("npm global with spaces");
    let node_dir = temp.path().join("Node Runtime");
    let shim = npm_dir.join("codex.CMD");
    let entrypoint = npm_dir
        .join("node_modules")
        .join("@openai")
        .join("codex")
        .join("bin")
        .join("codex.js");
    let node = node_dir.join("node.EXE");
    write_fixture(&npm_dir.join("codex"), "#!/bin/sh\nexit 99\n");
    write_fixture(&entrypoint, "// fixture");
    write_fixture(&node, "fixture");
    write_node_shim(&shim, r"node_modules\@openai\codex\bin\codex.js");

    let directories = vec![npm_dir, node_dir];
    let resolved =
        resolve_command_in("codex", &directories, true, Some(OsStr::new(".cmd;.EXE"))).unwrap();

    assert_windows_path_eq(&resolved.discovered_path, &shim);
    assert_windows_path_eq(&resolved.program, &node);
    assert_eq!(
        resolved.prefix_args,
        vec![entrypoint.clone().into_os_string()]
    );

    // These strings would be shell syntax if concatenated into cmd /C.
    // The resolved representation keeps each one as an opaque argument.
    let caller_args = vec![
        "hello & whoami | more".to_string(),
        "a quoted \"value\"\nand a second line".to_string(),
        "%PATH% !PROMPT! ^ <input >output".to_string(),
    ];
    let command = resolved.command(&caller_args);
    assert_windows_path_eq(Path::new(command.get_program()), &node);
    let actual_args: Vec<OsString> = command.get_args().map(OsString::from).collect();
    let mut expected_args = vec![entrypoint.into_os_string()];
    expected_args.extend(caller_args.into_iter().map(OsString::from));
    assert_eq!(actual_args, expected_args);
}

#[test]
fn windows_pathext_order_and_case_are_honored() {
    let temp = tempfile::tempdir().unwrap();
    let bin = temp.path().join("Provider Bin");
    let shim = bin.join("claude.CMD");
    let executable = bin.join("claude.EXE");
    let entrypoint = bin
        .join("node_modules")
        .join("@anthropic-ai")
        .join("claude-code")
        .join("cli.js");
    let node = bin.join("node.exe");
    write_fixture(&executable, "fixture");
    write_fixture(&entrypoint, "// fixture");
    write_fixture(&node, "fixture");
    write_node_shim(&shim, r"node_modules\@anthropic-ai\claude-code\cli.js");
    let directories = vec![bin];

    let exe_first =
        resolve_command_in("claude", &directories, true, Some(OsStr::new(".exe;.CMD"))).unwrap();
    assert_windows_path_eq(&exe_first.discovered_path, &executable);
    assert_windows_path_eq(&exe_first.program, &executable);

    let cmd_first =
        resolve_command_in("claude", &directories, true, Some(OsStr::new(".cmd;.EXE"))).unwrap();
    assert_windows_path_eq(&cmd_first.discovered_path, &shim);
    assert_windows_path_eq(&cmd_first.program, &node);
}

#[test]
fn windows_native_npm_shim_launches_target_without_node() {
    let temp = tempfile::tempdir().unwrap();
    let npm_dir = temp.path().join("npm global");
    let shim = npm_dir.join("claude.cmd");
    let executable = npm_dir
        .join("node_modules")
        .join("@anthropic-ai")
        .join("claude-code")
        .join("bin")
        .join("claude.exe");
    write_fixture(&executable, "native fixture");
    write_fixture(
        &shim,
        r#"@ECHO off
GOTO start
:find_dp0
SET dp0=%~dp0
EXIT /b
:start
SETLOCAL
CALL :find_dp0
"%dp0%\node_modules\@anthropic-ai\claude-code\bin\claude.exe"   %*
"#,
    );

    let resolved =
        resolve_command_in("claude", &[npm_dir], true, Some(OsStr::new(".CMD"))).unwrap();
    assert_windows_path_eq(&resolved.discovered_path, &shim);
    assert_windows_path_eq(&resolved.program, &executable);
    assert!(resolved.prefix_args.is_empty());
}

#[test]
fn windows_old_npm_shim_template_is_supported() {
    let temp = tempfile::tempdir().unwrap();
    let npm_dir = temp.path().join("legacy npm");
    let shim = npm_dir.join("codex.cmd");
    let node = npm_dir.join("node.exe");
    let entrypoint = npm_dir
        .join("node_modules")
        .join("@openai")
        .join("codex")
        .join("dist")
        .join("index.js");
    write_fixture(&node, "fixture");
    write_fixture(&entrypoint, "// fixture");
    write_fixture(
        &shim,
        r#"@IF EXIST "%~dp0\node.exe" (
  "%~dp0\node.exe" "%~dp0\node_modules\@openai\codex\dist\index.js" %*
) ELSE (
  node "%~dp0\node_modules\@openai\codex\dist\index.js" %*
)
"#,
    );

    let resolved =
        resolve_command_in("codex", &[npm_dir], true, Some(OsStr::new(".CMD;.EXE"))).unwrap();
    assert_windows_path_eq(&resolved.discovered_path, &shim);
    assert_windows_path_eq(&resolved.program, &node);
    assert_eq!(resolved.prefix_args, vec![entrypoint.into_os_string()]);
}

#[test]
fn windows_rejects_unrecognized_batch_shims() {
    let temp = tempfile::tempdir().unwrap();
    let bin = temp.path().join("bin");
    write_fixture(&bin.join("claude.cmd"), "@echo off\necho %*\n");
    assert!(resolve_command_in("claude", &[bin], true, Some(OsStr::new(".CMD")),).is_none());
}

#[test]
fn windows_pathext_defaults_match_create_process_conventions() {
    assert_eq!(windows_pathexts(None), vec![".COM", ".EXE", ".BAT", ".CMD"]);
    assert_eq!(
        windows_pathexts(Some(OsStr::new("cmd; .EXE; .cmd"))),
        vec![".cmd", ".EXE"]
    );
}

#[cfg(unix)]
#[test]
fn unix_resolution_skips_non_executable_shadows() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let shadow = dir_a.path().join("claude");
    write_fixture(&shadow, "not a binary");
    std::fs::set_permissions(&shadow, std::fs::Permissions::from_mode(0o644)).unwrap();
    let real = dir_b.path().join("claude");
    write_fixture(&real, "#!/bin/sh\n");
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o755)).unwrap();

    let directories = vec![dir_a.path().to_path_buf(), dir_b.path().to_path_buf()];
    let resolved = resolve_command_in("claude", &directories, false, None).unwrap();
    assert_eq!(resolved.program, real);

    // With no executable candidate anywhere, resolution reports not-found
    // instead of a file that would fail to spawn with EACCES.
    let directories = vec![dir_a.path().to_path_buf()];
    assert!(resolve_command_in("claude", &directories, false, None).is_none());
}
