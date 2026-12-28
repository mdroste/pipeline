//! The atomic completion record for a logical Review wave. Small waves keep
//! the original JSON format. A large wave publishes a digest and size only
//! after the final (merged or assembled) answers have landed beside it.
use super::{MAX_RECOVERY_CONTEXT_BYTES, MAX_REPORT_BYTES};
use crate::models::StepOutput;
use std::io::{BufReader, Read};
use std::path::Path;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    checkpoint_version: u32,
    steps: Vec<String>,
    outputs: Option<Vec<StepOutput>>,
    digest: Option<String>,
    bytes: Option<u64>,
}

pub(crate) fn publish(
    temp: tempfile::NamedTempFile,
    destination: &Path,
    steps: &[String],
) -> Result<(), String> {
    publish_with_limit(temp, destination, steps, MAX_RECOVERY_CONTEXT_BYTES as u64)
}

fn publish_with_limit(
    temp: tempfile::NamedTempFile,
    destination: &Path,
    steps: &[String],
    inline_limit: u64,
) -> Result<(), String> {
    let bytes = temp.as_file().metadata().map_err(|e| e.to_string())?.len();
    if bytes <= inline_limit {
        crate::safety::persist_file(temp, destination).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let (digest, size) =
        crate::sha256::reader(temp.reopen().map_err(|e| e.to_string())?.take(bytes + 1))
            .map_err(|e| e.to_string())?;
    if size != bytes {
        return Err("Wave changed during checkpoint publication".into());
    }
    let data = destination.with_extension("answers");
    crate::safety::persist_file(temp, &data).map_err(|e| e.to_string())?;
    let parent = destination.parent().ok_or("Missing checkpoint folder")?;
    #[cfg(unix)]
    std::fs::File::open(parent)
        .and_then(|dir| crate::safety::sync_file(&dir))
        .map_err(|e| e.to_string())?;
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Invalid checkpoint name")?;
    super::write_text_atomic(
        parent,
        name,
        &serde_json::to_vec(&serde_json::json!({
            "checkpointVersion": 2, "steps": steps, "digest": digest, "bytes": bytes
        }))
        .map_err(|e| e.to_string())?,
    )
}

struct CheckedReader<R> {
    reader: R,
    hash: crate::sha256::Hasher,
    bytes: u64,
}

impl<R: Read> Read for CheckedReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let n = self.reader.read(buffer)?;
        self.hash.update(&buffer[..n]);
        self.bytes += n as u64;
        Ok(n)
    }
}

fn decode(
    path: &Path,
    remaining: &mut u64,
    expected: Option<(u64, &str)>,
) -> Result<Record, String> {
    let file = crate::safety::open_regular_file(path)?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err("Unexpected shared wave file".into());
        }
    }
    let size = metadata.len();
    if expected.is_some_and(|(n, _)| n != size) {
        return Err("Incorrect wave size".into());
    }
    *remaining = remaining
        .checked_sub(size)
        .ok_or("Wave checkpoints exceed the recovery limit")?;
    let mut checked = CheckedReader {
        reader: file.take(size + 1),
        hash: crate::sha256::Hasher::new(),
        bytes: 0,
    };
    let record =
        serde_json::from_reader(BufReader::new(&mut checked)).map_err(|e| e.to_string())?;
    if checked.bytes != size || expected.is_some_and(|(_, digest)| checked.hash.hex() != digest) {
        return Err("Wave contents do not match their completion record".into());
    }
    Ok(record)
}

pub(super) fn read(
    path: &Path,
    remaining: &mut u64,
) -> Result<(Vec<String>, Vec<StepOutput>), String> {
    let mut record = decode(path, remaining, None)?;
    if record.checkpoint_version == 2 {
        let bytes = record.bytes.ok_or("Missing wave size")?;
        let digest = record.digest.ok_or("Missing wave digest")?;
        let answers = decode(
            &path.with_extension("answers"),
            remaining,
            Some((bytes, &digest)),
        )?;
        if answers.steps != record.steps {
            return Err("Wrong steps in wave".into());
        }
        record = answers;
    }
    let outputs = record.outputs.ok_or("Incomplete wave")?;
    if record.checkpoint_version != 1
        || record.steps.is_empty()
        || outputs.iter().any(|o| {
            !record
                .steps
                .iter()
                .any(|step| o.step_id.split('/').next() == Some(step.as_str()))
        })
    {
        return Err("Invalid checkpoint version or step identity".into());
    }
    Ok((record.steps, outputs))
}

pub(super) const RECOVERY_BYTES: u64 = MAX_REPORT_BYTES as u64 + super::MAX_MANIFEST_BYTES as u64;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_wave_recovery_requires_a_complete_matching_payload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wave_0000.json");
        let steps = vec!["review".to_owned()];
        let outputs = [StepOutput {
            step_id: "review".into(),
            raw_text: "final merged answer".into(),
            ..Default::default()
        }];
        let bytes = serde_json::to_vec(
            &serde_json::json!({"checkpointVersion":1,"steps":steps,"outputs":outputs}),
        )
        .unwrap();
        // Legacy waves can also exceed the former context limit.
        std::fs::write(&path, &bytes).unwrap();
        let mut budget = RECOVERY_BYTES;
        assert_eq!(
            read(&path, &mut budget).unwrap().1[0].raw_text,
            "final merged answer"
        );
        let temp = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        std::fs::write(temp.path(), &bytes).unwrap();
        publish_with_limit(temp, &path, &steps, 10).unwrap();
        assert_eq!(
            read(&path, &mut budget).unwrap().1[0].raw_text,
            "final merged answer"
        );
        let mut short = bytes.len() as u64;
        assert!(read(&path, &mut short).is_err());
        let body = path.with_extension("answers");
        let replaced = String::from_utf8(bytes).unwrap().replace("final", "other");
        std::fs::write(&body, replaced).unwrap();
        assert!(read(&path, &mut budget).is_err());
        std::fs::remove_file(body).unwrap();
        assert!(read(&path, &mut budget).is_err());
    }
}
