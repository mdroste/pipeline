//! Who holds the engine gate, and who waits.
use super::*;

/// The engine gate is process-wide; tests that take it must not overlap.
static ENGINE_GATE_TESTS: Mutex<()> = Mutex::new(());

#[test]
fn extraction_waits_for_a_detached_verification_to_release_the_engine_gate() {
    let _serial = ENGINE_GATE_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let guard = acquire_engine_guard(false).unwrap();
    assert!(engine_gate_busy_without_install());
    assert!(acquire_engine_guard(false).is_err());
    let holder = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        drop(guard);
    });
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let announced = std::sync::atomic::AtomicBool::new(false);
    let lease = runtime
        .block_on(acquire_waiting_on_engine_gate(
            || acquire_engine_guard(false),
            |_| announced.store(true, std::sync::atomic::Ordering::SeqCst),
        ))
        .unwrap();
    holder.join().unwrap();
    assert!(announced.load(std::sync::atomic::Ordering::SeqCst));
    drop(lease);
    assert!(!engine_gate_busy_without_install());
}

#[test]
fn extraction_waits_for_the_optional_graphics_card_step_to_yield() {
    let _serial = ENGINE_GATE_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // The step holds the installer gate, as automatic setup does while it downloads.
    let step = GpuStep::begin();
    let guard = acquire_install_guard().unwrap();
    assert!(!engine_gate_busy_without_install());
    let announced = std::sync::Arc::new(Mutex::new(None));
    let waiting = announced.clone();
    let holder = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        // The demand is recorded before the first attempt, which has to find
        // the gate held.
        let wait = || !step.yield_requested() || waiting.lock().unwrap().is_none();
        while wait() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let yielded = step.yield_requested();
        drop(guard);
        drop(step);
        yielded
    });
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let lease = runtime
        .block_on(acquire_waiting_on_engine_gate(
            || acquire_engine_guard(false),
            |message: &'static str| *announced.lock().unwrap() = Some(message),
        ))
        .unwrap();
    assert!(
        holder.join().unwrap(),
        "the step must see the document's demand"
    );
    assert!(announced
        .lock()
        .unwrap()
        .is_some_and(|message| message.contains("graphics card")));
    drop(lease);
    assert!(!GPU_STEP_RUNNING.load(Ordering::SeqCst));
}

#[test]
fn a_paused_graphics_card_step_stays_pausable_until_the_install_releases_the_gate() {
    let _serial = ENGINE_GATE_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let guard = acquire_install_guard().unwrap();
    let step = GpuStep::begin();
    // The step finished pausing; the install still runs its cleanup.
    drop(step);
    let error = acquire_engine_guard(false).err().unwrap();
    assert!(
        gpu_step_holds_gate(&error),
        "a document must keep waiting: {error}"
    );
    drop(guard);
    assert!(!GPU_STEP_RUNNING.load(Ordering::SeqCst));
    assert!(acquire_engine_guard(false).is_ok());
}
