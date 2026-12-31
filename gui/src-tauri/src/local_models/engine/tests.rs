//! The engine with a stand-in for llama.cpp, a computer whose memory the test
//! decides, and, run by hand, the real thing with a small model.

use super::*;
use crate::local_models::facts::Facts;
use crate::local_models::memory::Pressure;
use std::path::PathBuf;

const GB: u64 = 1_000_000_000;

/// What a test's computer has: the engine's folder, its models, and its memory.
#[derive(Clone, Default)]
pub(crate) struct Setup {
    pub root: Option<PathBuf>,
    pub models: Vec<Stored>,
    pub memory: Option<Memory>,
}

static SETUP: Mutex<Setup> = Mutex::new(Setup {
    root: None,
    models: Vec::new(),
    memory: None,
});
/// There is one engine for the whole app, so these tests take turns.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(crate) fn bench() -> Setup {
    SETUP.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Holds a test's setup, and takes it down again.
pub(crate) struct Bench(#[allow(dead_code)] tokio::sync::MutexGuard<'static, ()>);

impl Bench {
    pub(crate) async fn set(
        root: Option<PathBuf>,
        models: Vec<Stored>,
        memory: Option<Memory>,
    ) -> Self {
        let turn = TURN.lock().await;
        *SETUP.lock().unwrap() = Setup {
            root,
            models,
            memory,
        };
        Self(turn)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        stop();
        *SETUP.lock().unwrap_or_else(|e| e.into_inner()) = Setup::default();
    }
}

pub(crate) fn free(gb: u64) -> Memory {
    Memory {
        total: 48 * GB,
        available: gb * GB,
        ..Default::default()
    }
}

fn set_memory(memory: Memory) {
    SETUP.lock().unwrap().memory = Some(memory);
}

pub(crate) fn model(folder: &std::path::Path, name: &str) -> Stored {
    let file = folder.join(format!("{name}.gguf"));
    std::fs::write(&file, name).unwrap();
    Stored {
        id: format!("pub/{name}/{name}"),
        name: name.into(),
        facts: Facts {
            longest: Some(131_072),
            ..Default::default()
        },
        file,
        eyes: None,
        from: "LM Studio",
    }
}

/// Programs that behave like llama.cpp's: one prints how much memory a window
/// needs (4 GB, and 1 GB for each 8K), the other answers when it is ready.
#[cfg(unix)]
pub(crate) fn stand_in(root: &std::path::Path, server: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = root.join(install::VERSION).join("bin");
    std::fs::create_dir_all(&folder).unwrap();
    let measure = r#"#!/bin/sh
while [ $# -gt 0 ]; do [ "$1" = --ctx-size ] && w=$2; shift; done
c=$((w / 8))
echo "common_memory_breakdown_print: |   - GPU | 9 = 9 + ($((3815 + c)) = 3815 + $c + 0) + 0 |" >&2
"#;
    let programs = [("llama-fit-params", measure), ("llama-server", server)];
    for (name, text) in programs {
        let path = folder.join(name);
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::write(root.join(install::VERSION).join("complete"), "").unwrap();
}

#[cfg(unix)]
pub(crate) const ANSWERS: &str = r#"#!/usr/bin/env python3
import http.server, os, sys
port = int(sys.argv[sys.argv.index("--port") + 1])
class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        ok = bool(os.environ.get("LLAMA_API_KEY")) and "--offline" in sys.argv
        self.send_response(200 if ok else 500)
        self.end_headers()
    def log_message(self, *_): pass
http.server.HTTPServer(("127.0.0.1", port), Handler).serve_forever()
"#;

fn want(name: &str, window: Option<u64>) -> Wanted {
    Wanted {
        model: format!("pub/{name}/{name}"),
        window,
    }
}

fn process() -> Option<u32> {
    running().as_ref().map(|own| own.child.id())
}

#[cfg(unix)]
pub(crate) fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

/// The model is given up first, and its process ends a moment later.
#[cfg(unix)]
async fn ended(pid: u32) {
    let started = Instant::now();
    while alive(pid) {
        assert!(started.elapsed() < Duration::from_secs(10), "still running");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_model_is_shared_kept_while_used_and_replaced_after() {
    let root = tempfile::tempdir().unwrap();
    stand_in(root.path(), ANSWERS);
    let models = vec![model(root.path(), "One"), model(root.path(), "Two")];
    let _bench = Bench::set(Some(root.path().into()), models, Some(free(40))).await;
    let wanted = want("One", None);
    let (first, second) = tokio::join!(ready(&wanted), ready(&wanted));
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_eq!((first.window, &first.address), (32_768, &second.address));
    let one = process().unwrap();
    assert!(alive(one));
    // The parser's request for room, and another model, wait for both.
    make_room();
    let busy = ready(&want("Two", None)).await.unwrap_err();
    assert!(busy.contains("one model at a time"), "{busy}");
    drop(first);
    make_room();
    assert_eq!(process(), Some(one));
    drop(second);
    let two = ready(&want("Two", None)).await.unwrap();
    assert!(!alive(one), "the first model still has its memory");
    assert_eq!(loaded().unwrap().0, "pub/Two/Two");
    // A larger window reloads it once nothing uses it.
    drop(two);
    let larger = ready(&want("Two", Some(65_536))).await.unwrap();
    assert_eq!(larger.window, 65_536);
    drop(larger);
    make_room();
    assert_eq!(loaded(), None);
    assert!(record::interrupted().is_none());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn updating_a_model_reloads_its_server_after_the_last_claim() {
    let root = tempfile::tempdir().unwrap();
    stand_in(root.path(), ANSWERS);
    let models = vec![model(root.path(), "One")];
    let _bench = Bench::set(Some(root.path().into()), models, Some(free(40))).await;
    let wanted = want("One", None);
    let first = ready(&wanted).await.unwrap();
    let old = process().unwrap();
    let updated = model(root.path(), "Updated").file;
    SETUP.lock().unwrap().models[0].file = updated.clone();
    assert!(ready(&wanted)
        .await
        .unwrap_err()
        .contains("previous version"));
    assert_eq!(process(), Some(old));
    drop(first);
    let _second = ready(&wanted).await.unwrap();
    assert!(!alive(old));
    assert_eq!(running().as_ref().unwrap().file, updated);
}

/// The computer that crashed on December 23 had 48 GB, most of it in use.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_busy_computer_refuses_a_model_or_gives_it_a_smaller_window() {
    let root = tempfile::tempdir().unwrap();
    stand_in(root.path(), ANSWERS);
    let models = vec![model(root.path(), "One")];
    let _bench = Bench::set(Some(root.path().into()), models, Some(free(13))).await;
    // 13 GB free less the 9.6 GB reserve leaves 3.4 GB. The model needs 5.
    let refused = ready(&want("One", None)).await.unwrap_err();
    assert!(refused.contains("3.4 GB is free now"), "{refused}");
    assert_eq!(process(), None);
    // With 7.4 GB there is room for a 16K window, but not for 32K.
    set_memory(free(17));
    let smaller = ready(&want("One", None)).await.unwrap();
    assert_eq!(smaller.window, 16_384);
    drop(smaller);
    stop();
    // A size the researcher chose is never made smaller without a word.
    let chosen = ready(&want("One", Some(32_768))).await.unwrap_err();
    assert!(chosen.contains("smaller model or Context size"), "{chosen}");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_in_use_is_unloaded_when_memory_runs_out() {
    let root = tempfile::tempdir().unwrap();
    stand_in(root.path(), ANSWERS);
    let models = vec![model(root.path(), "One")];
    let _bench = Bench::set(Some(root.path().into()), models, Some(free(40))).await;
    let held = ready(&want("One", None)).await.unwrap();
    let pid = process().unwrap();
    // Another program takes the rest, and the system raises its alarm.
    set_memory(Memory {
        pressure: Pressure::Critical,
        ..free(1)
    });
    let started = Instant::now();
    while loaded().is_some() {
        assert!(started.elapsed() < Duration::from_secs(10), "still loaded");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    ended(pid).await;
    // The call that was cut off says why, not that a server went away.
    let said = explain("Could not reach the model server.".into());
    assert!(said.contains("ran low on memory"), "{said}");
    drop(held);
    let again = ready(&want("One", None)).await.unwrap_err();
    assert!(again.contains("short of memory"), "{again}");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_the_engine_does_not_know_is_explained() {
    let root = tempfile::tempdir().unwrap();
    let fails =
        "#!/bin/sh\necho \"error loading model: unknown model architecture: 'new'\" >&2\nexit 1\n";
    stand_in(root.path(), fails);
    let models = vec![model(root.path(), "One")];
    let _bench = Bench::set(Some(root.path().into()), models, Some(free(40))).await;
    let said = ready(&want("One", None)).await.unwrap_err();
    assert!(said.starts_with("One is a newer kind of model"), "{said}");
    assert_eq!(process(), None);
    let missing = ready(&want("Gone", None)).await.unwrap_err();
    assert!(missing.contains("no longer on this computer"));
}

/// The real engine in the folder `PIPELINE_TEST_ENGINE` with the small model
/// `PIPELINE_TEST_MODEL`, under a limit that pretends the computer is nearly
/// full. Run it by hand, with a model of about a billion parameters.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn the_real_engine_refuses_loads_answers_and_lets_go() {
    let root = PathBuf::from(std::env::var("PIPELINE_TEST_ENGINE").unwrap());
    let file = PathBuf::from(std::env::var("PIPELINE_TEST_MODEL").unwrap());
    let bytes = std::fs::metadata(&file).unwrap().len();
    assert!(bytes < GB, "use a small model");
    let mut toy = model(tempfile::tempdir().unwrap().path(), "Toy");
    toy.file = file;
    let limit = |spare: u64| Memory {
        available: memory::reserve(48 * GB) + spare,
        ..free(0)
    };
    // One GB to spare is too little for the model, its window and its prompts.
    let _bench = Bench::set(Some(root), vec![toy], Some(limit(GB))).await;
    let refused = ready(&want("Toy", Some(8_192))).await.unwrap_err();
    println!("refused: {refused}");
    assert!(refused.contains("1.0 GB is free now"), "{refused}");
    assert_eq!(process(), None);
    set_memory(limit(4 * GB));
    let started = Instant::now();
    let settings = crate::settings::Settings {
        local_model: "pipeline::pub/Toy/Toy".into(),
        local_context_tokens: 8_192,
        ..Default::default()
    };
    use crate::connections::ApiProvider;
    let connection =
        crate::model_catalog::api_connection(ApiProvider::Local, None, None, &settings)
            .await
            .unwrap();
    assert_eq!(process(), None, "choosing a model must not load it");
    let ask = "Reply with the single word yes.";
    let limit_ = Duration::from_secs(60);
    let reply = crate::workbench::api::side_call(&connection, "", ask, limit_).await;
    println!("loaded and answered in {:?}: {reply:?}", started.elapsed());
    assert!(!reply.unwrap().trim().is_empty());
    #[cfg(unix)]
    let pid = process().expect("kept for the next message");
    set_memory(Memory {
        pressure: Pressure::Critical,
        ..limit(0)
    });
    let started = Instant::now();
    while loaded().is_some() {
        assert!(started.elapsed() < Duration::from_secs(10), "still loaded");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    println!("let go {:?} after memory ran out", started.elapsed());
    #[cfg(unix)]
    ended(pid).await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_during_health_check_waits_for_child_and_prevents_late_install() {
    let root = tempfile::tempdir().unwrap();
    let slow = ANSWERS.replace("port = int", "import time\ntime.sleep(15)\nport = int");
    stand_in(root.path(), &slow);
    let _bench = Bench::set(
        Some(root.path().into()),
        vec![model(root.path(), "One")],
        Some(free(40)),
    )
    .await;
    let task = tokio::spawn(async { ready(&want("One", None)).await });
    let marker = root.path().join("loaded.json");
    let pid = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(pid) = std::fs::read(&marker)
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .and_then(|v| v["pid"].as_u64())
            {
                break pid as u32;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(process(), None);
    tokio::time::timeout(Duration::from_secs(5), stop_and_wait())
        .await
        .unwrap();
    assert!(task.await.unwrap().is_err());
    assert!(!marker.exists());
    assert!(!alive(pid));
    assert_eq!(process(), None);
    assert!(record::acquire().is_ok());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_one_owner_can_recover_or_remove_the_server_note() {
    const OTHER: &str = "PIPELINE_TEST_ENGINE_COMPETITOR";
    if let Some(dir) = std::env::var_os(OTHER) {
        let _bench = Bench::set(Some(dir.into()), Vec::new(), None).await;
        assert!(record::acquire().is_err());
        assert!(allow_again().is_err());
        assert!(remove().await.is_err());
        return;
    }
    let root = tempfile::tempdir().unwrap();
    stand_in(root.path(), ANSWERS);
    let _bench = Bench::set(
        Some(root.path().into()),
        vec![model(root.path(), "One")],
        Some(free(40)),
    )
    .await;
    let marker = root.path().join("loaded.json");
    let first = record::acquire().unwrap();
    record::write("other", u32::MAX - 9);
    let before = std::fs::read(&marker).unwrap();
    assert!(ready(&want("One", None))
        .await
        .unwrap_err()
        .contains("Another Pipeline"));
    assert!(allow_again().is_err());
    assert_eq!(std::fs::read(&marker).unwrap(), before);
    drop(first);
    let held = ready(&want("One", None)).await.unwrap();
    assert!(record::acquire().is_err());
    let note = std::fs::read(&marker).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(crate::test_home::test_name(
            module_path!(),
            "only_one_owner_can_recover_or_remove_the_server_note",
        ))
        .env(OTHER, root.path())
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(std::fs::read(&marker).unwrap(), note);
    assert!(alive(process().unwrap()));
    drop(held);
    stop_and_wait().await;
    assert!(!marker.exists());
    assert!(record::acquire().is_ok());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_reaps_an_inflight_measurement_even_after_the_caller_leaves() {
    let root = tempfile::tempdir().unwrap();
    stand_in(root.path(), ANSWERS);
    let probe = root
        .path()
        .join(install::VERSION)
        .join("bin/llama-fit-params");
    std::fs::write(&probe, "#!/bin/sh\necho $$ > \"$0.pid\"\nexec sleep 30\n").unwrap();
    let _bench = Bench::set(
        Some(root.path().into()),
        vec![model(root.path(), "One")],
        Some(free(40)),
    )
    .await;
    let caller = tokio::spawn(async { ready(&want("One", None)).await });
    let pid = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(pid) = std::fs::read_to_string(probe.with_extension("pid"))
                .ok()
                .and_then(|s| s.trim().parse::<u32>().ok())
            {
                break pid;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    caller.abort();
    let _ = caller.await;
    assert!(alive(pid));
    assert!(record::acquire().is_err());
    tokio::time::timeout(Duration::from_secs(5), stop_and_wait())
        .await
        .unwrap();
    assert!(!alive(pid));
    assert!(record::acquire().is_ok());
    assert_eq!(process(), None);
    assert!(!root.path().join("loaded.json").exists());
}
