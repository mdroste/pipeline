//! How much memory a model needs with a given window, measured by the engine
//! itself without loading the weights. It takes about a second.

use super::install::Programs;
use crate::local_models::store::Stored;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

const MIB: u64 = 1024 * 1024;
/// What the server uses beside the model, for the estimate made without it.
pub const BESIDE: u64 = 1_500_000_000;

/// Bytes for the model, its window, the server's prompt memory, and the part
/// that reads images, which the engine's own measurement leaves out.
pub async fn needed(
    programs: &Programs,
    model: &Stored,
    window: u64,
    prompt_memory_mib: u64,
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<u64, String> {
    let size = |path: &std::path::Path| std::fs::metadata(path).map_or(0, |about| about.len());
    let eyes = model.eyes.as_deref().map_or(0, size);
    let beside = prompt_memory_mib * MIB
        + if eyes > 0 {
            eyes + eyes / 5 + 500 * MIB
        } else {
            0
        };
    let changed = std::fs::metadata(&model.file).and_then(|about| about.modified());
    let changed = changed.map_err(|_| "This model’s file can’t be read. Choose another model.")?;
    let name = (model.file.clone(), changed, window);
    /// A file, when it last changed, and a window.
    type Measured = (std::path::PathBuf, std::time::SystemTime, u64);
    static KNOWN: LazyLock<Mutex<HashMap<Measured, u64>>> = LazyLock::new(Default::default);
    let known = |name: &_| {
        let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        known.get(name).copied()
    };
    if let Some(bytes) = known(&name) {
        return Ok(bytes + beside);
    }
    let mut command = std::process::Command::new(&programs.measure);
    command.arg("--model").arg(&model.file);
    command.args(["--ctx-size", &window.to_string(), "--parallel", "1"]);
    command.args(["--fit", "off", "-lv", "5"]);
    let output = crate::run_scope::blocking(move || {
        let limit = Duration::from_secs(60);
        crate::process::run_bounded_independent_until(&mut command, limit, 4 * 1024 * 1024, || {
            stop.has_changed().unwrap_or(true)
        })
    })
    .await?;
    let said = String::from_utf8_lossy(&output.stderr);
    let bytes = match breakdown(&said) {
        Some(bytes) => bytes,
        // Without a measurement, assume the most a model can need: its file,
        // and as much again as a long window of a large model takes.
        None if said.contains("unknown model architecture") => {
            return Err(format!("{} is a newer kind of model than this version of Pipeline can run. Use it in LM Studio or Ollama, or update Pipeline.", model.name))
        }
        None => {
            let file = model.facts.bytes.unwrap_or_else(|| size(&model.file));
            file + file / 10 + window * 130_000 + BESIDE
        }
    };
    let mut all = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() > 200 {
        all.clear();
    }
    all.insert(name, bytes);
    Ok(bytes + beside)
}

/// Adds up the engine's own table, where each device's line has its total as
/// `self = model + context + compute`, in MiB.
fn breakdown(said: &str) -> Option<u64> {
    static ROW: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(\d+)\s*=\s*(\d+)\s*\+\s*(\d+)\s*\+\s*(\d+)").expect("a valid pattern")
    });
    let mut total = 0;
    let mut rows = 0;
    let lines = said
        .lines()
        .filter(|line| line.contains("memory_breakdown_print") && line.contains("|   - "));
    for line in lines {
        let row = ROW.captures_iter(line).find_map(|row| {
            let number = |at: usize| row[at].parse::<u64>().ok();
            let (all, parts) = (number(1)?, number(2)? + number(3)? + number(4)?);
            // The table rounds each part by itself.
            (all.abs_diff(parts) <= 3).then_some(all)
        });
        total += row?;
        rows += 1;
    }
    (rows > 0).then_some(total * MIB)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The engine's table for Qwen3.5 0.8B with a 32K window, build b13672.
    const TABLE: &str = "0.00 I common_memory_breakdown_print: | memory breakdown [MiB]  | total    free    self   model   context   compute    unaccounted |
0.00 I common_memory_breakdown_print: |   - MTL0 (Apple M4 Pro) | 38338 = 38338 + (1692 =   763 +     403 +     525) +       -1691 |
0.00 I common_memory_breakdown_print: |   - Host                |                   337 =   257 +       0 +      80                |";

    #[test]
    fn the_engines_own_table_is_added_up() {
        assert_eq!(breakdown(TABLE), Some((1692 + 337) * MIB));
        assert_eq!(breakdown("no table"), None);
        // A table in another form isn't guessed at.
        assert_eq!(
            breakdown("x memory_breakdown_print: |   - MTL0 | 12 |"),
            None
        );
    }
}
