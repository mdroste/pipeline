use super::*;

#[test]
fn a_model_of_unknown_size_is_listed_without_one() {
    assert_eq!(line("a", Some(4_200_000_000)), "  a  4.2 GB");
    assert_eq!(line("a", Some(0)), "  a");
    assert_eq!(line("a", None), "  a");
}

#[test]
fn a_file_name_pasted_whole_names_the_same_model() {
    let model = "pipeline::Qwen/Toy-GGUF/Toy-Q8_0";
    assert_eq!(named(&format!("{model}.gguf")), model);
    assert_eq!(named(model), model);
    // Another app's names are its own.
    let ollama = "ollama::hf.co/Qwen/Toy-GGUF:toy.gguf";
    assert_eq!(named(ollama), ollama);
}

/// The whole command, in a process of its own, with a stand-in for the engine.
#[cfg(unix)]
#[test]
fn an_interrupted_check_leaves_no_engine_behind() {
    use crate::local_models::engine::tests::{alive, free, model, stand_in, Bench, ANSWERS};
    use std::os::unix::process::CommandExt as _;
    use std::time::{Duration, Instant};
    const COMMAND: &str = "PIPELINE_TEST_INTERRUPTED_CHECK";
    if let Some(root) = std::env::var_os(COMMAND) {
        let root = std::path::PathBuf::from(root);
        let models = vec![model(&root, "One")];
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let bench = runtime.block_on(Bench::set(Some(root), models, Some(free(40))));
        // The setup stays for as long as this process does.
        std::mem::forget(bench);
        drop(runtime);
        let words = ["models", "check", "pipeline::pub/One/One.gguf"];
        crate::cli::run(words.map(str::to_owned).to_vec());
    }
    fn wait<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
        let started = Instant::now();
        loop {
            if let Some(found) = found() {
                return found;
            }
            assert!(started.elapsed() < Duration::from_secs(60), "no {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let loading = ANSWERS.replace("port = int", "import time\ntime.sleep(60)\nport = int");
    let replying = ANSWERS.replace(
        "    def log_message",
        "    def do_POST(self):\n        import time\n        open(sys.argv[0] + '.asked', 'w').close()\n        time.sleep(60)\n    def log_message",
    );
    for (signal, server, asked) in [
        (libc::SIGINT, &loading, false),
        (libc::SIGINT, &replying, true),
        (libc::SIGTERM, &replying, true),
        (libc::SIGHUP, &replying, true),
    ] {
        let root = tempfile::tempdir().unwrap();
        stand_in(root.path(), server);
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .arg("--exact")
            .arg(crate::test_home::test_name(
                module_path!(),
                "an_interrupted_check_leaves_no_engine_behind",
            ))
            .env(COMMAND, root.path())
            .stdout(std::process::Stdio::null());
        // The tests may themselves have been started with `nohup`.
        // SAFETY: `signal` may be called between fork and exec.
        unsafe {
            command.pre_exec(|| {
                libc::signal(libc::SIGHUP, libc::SIG_DFL);
                Ok(())
            });
        }
        let mut check = command.spawn().unwrap();
        let note = root.path().join("loaded.json");
        let engine = wait("engine", || {
            let note: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&note).ok()?).ok()?;
            u32::try_from(note["pid"].as_u64()?).ok()
        });
        if asked {
            let programs = root.path().join(engine::install::VERSION).join("bin");
            let mark = programs.join("llama-server.asked");
            wait("question", || mark.exists().then_some(()));
        }
        assert!(alive(engine));
        // SAFETY: this process started the check and has not yet reaped it.
        unsafe { libc::kill(check.id() as i32, signal) };
        let ended = wait("end", || check.try_wait().unwrap());
        let left = alive(engine);
        if left {
            // SAFETY: a failed test must not leave its own stand-in behind.
            unsafe { libc::kill(engine as i32, libc::SIGKILL) };
        }
        assert!(!left, "signal {signal} left the engine running");
        assert_eq!(ended.code(), Some(130), "signal {signal}");
        assert!(!note.exists());
    }
}
