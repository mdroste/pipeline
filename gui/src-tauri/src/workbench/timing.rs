//! Opt-in local timings. Only fixed operation names, sequence numbers and
//! aggregate counts and elapsed microseconds go to stderr. No request data or persistent samples.
use std::sync::{
    atomic::{AtomicU64, Ordering},
    LazyLock,
};
use std::time::Instant;

static ENABLED: LazyLock<bool> =
    LazyLock::new(|| std::env::var("PIPELINE_PERF_TRACE").as_deref() == Ok("1"));
static NEXT: AtomicU64 = AtomicU64::new(1);

pub(crate) struct Timing(Option<(u64, Instant)>);

impl Timing {
    pub(crate) fn start() -> Self {
        Self((*ENABLED).then(|| (NEXT.fetch_add(1, Ordering::Relaxed), Instant::now())))
    }
    pub(crate) fn count(&self, name: &'static str, value: usize) {
        if let Some((id, _)) = self.0 {
            use std::io::Write;
            let _ = writeln!(
                std::io::stderr().lock(),
                "pipeline_perf id={id} counter={name} count={value}"
            );
        }
    }
    pub(crate) fn mark(&self, stage: &'static str) {
        if let Some((id, start)) = self.0 {
            use std::io::Write;
            let _ = writeln!(
                std::io::stderr().lock(),
                "pipeline_perf id={id} stage={stage} elapsed_us={}",
                start.elapsed().as_micros()
            );
        }
    }
}
