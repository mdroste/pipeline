use super::*;
use std::collections::HashMap;

/// A fake `HKEY_CURRENT_USER` keyed by (subkey, value name).
struct Registry {
    strings: HashMap<(String, String), String>,
    dwords: HashMap<(String, String), u32>,
}

impl Registry {
    fn new() -> Self {
        Self {
            strings: HashMap::new(),
            dwords: HashMap::new(),
        }
    }
    fn distribution(mut self, id: &str, name: &str, version: Option<u32>) -> Self {
        let key = format!(r"{LXSS}\{id}");
        self.strings
            .insert((key.clone(), "DistributionName".into()), name.into());
        if let Some(version) = version {
            self.dwords.insert((key, "Version".into()), version);
        }
        self
    }
    fn with_default(mut self, id: &str) -> Self {
        self.strings
            .insert((LXSS.into(), "DefaultDistribution".into()), id.into());
        self
    }
    fn registered(&self) -> bool {
        default_distribution_registered(
            |key, name| self.strings.get(&(key.into(), name.into())).cloned(),
            |key, name| self.dwords.get(&(key.into(), name.into())).copied(),
        )
    }
}

#[test]
fn the_inbox_wsl_stub_alone_is_never_started() {
    // Windows 11 without WSL installed: no Lxss key at all.
    assert!(!Registry::new().registered());
    // A distribution with no default, or a default that names nothing.
    let id = "{3e6b5c62-1a2b-4c3d-8e9f-0123456789ab}";
    assert!(!Registry::new()
        .distribution(id, "Ubuntu", Some(2))
        .registered());
    assert!(!Registry::new().with_default(id).registered());
    assert!(!Registry::new()
        .distribution(id, "Ubuntu", Some(2))
        .with_default(r"..\..\Run")
        .registered());
}

#[test]
fn a_default_wsl2_distribution_is_probed_and_wsl1_is_not() {
    let id = "{3e6b5c62-1a2b-4c3d-8e9f-0123456789ab}";
    let wsl2 = Registry::new()
        .distribution(id, "Ubuntu", Some(2))
        .with_default(id);
    assert!(wsl2.registered());
    let wsl1 = Registry::new()
        .distribution(id, "Ubuntu", Some(1))
        .with_default(id);
    assert!(!wsl1.registered());
    // Without a recorded version the probe's kernel check decides.
    let unknown = Registry::new()
        .distribution(id, "Ubuntu", None)
        .with_default(id);
    assert!(unknown.registered());
}

#[test]
fn recognizes_only_windows_paths_for_translation() {
    assert!(windows_path("C:\\Users\\Research\\paper.tex"));
    assert!(windows_path("\\\\?\\C:\\project"));
    assert!(!windows_path("/home/research/paper.tex"));
    assert!(!windows_path("~/.ssh"));
    assert!(!windows_path("example.org"));
}

#[test]
fn wsl_translation_preserves_unc_and_distribution_roots() {
    assert_eq!(path_for_wsl(r"\\?\C:\My Project"), r"C:\My Project");
    assert_eq!(
        path_for_wsl(r"\\?\UNC\server\share\project"),
        r"\\server\share\project"
    );
    assert_eq!(
        path_for_wsl(r"\\?\UNC\wsl.localhost\Ubuntu\home\me"),
        r"\\wsl.localhost\Ubuntu\home\me"
    );
    assert_eq!(
        path_for_wsl(r"\\server\share\project"),
        r"\\server\share\project"
    );
}

#[cfg(unix)]
#[test]
fn a_cold_wsl_asks_for_a_retry_and_never_falls_back_to_native_windows() {
    let wsl = || crate::env::resolve_command("sh").unwrap();
    let waiting = classify(wsl(), Err("Subprocess timed out after 45s".into()));
    let message = waiting.environment().err().unwrap();
    assert!(message.contains("Try again"));

    // Absence and failure are answers, so native Windows may take over.
    let unavailable = classify(wsl(), Err("Failed to start subprocess: none".into()));
    assert!(unavailable.environment().unwrap().is_none());
    let failed = Command::new("false").status().unwrap();
    let refused = classify(
        wsl(),
        Ok(crate::process::BoundedOutput {
            status: failed,
            stdout: Vec::new(),
            stderr: Vec::new(),
            stdout_truncated: false,
            stderr_truncated: false,
        }),
    );
    assert!(refused.environment().unwrap().is_none());
}
