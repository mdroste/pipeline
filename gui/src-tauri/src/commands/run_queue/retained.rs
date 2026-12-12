//! The queue owns each response until dismissal or pruning. Compress on
//! completion so a window in Workspace need not fetch or keep the paper.
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use serde_json::Value;
use std::io::Read;

pub(super) enum Retained {
    Packed(Vec<u8>),
    Original(Value),
}
impl Retained {
    pub(super) fn new(value: Value) -> Self {
        let mut writer = GzEncoder::new(Vec::new(), Compression::fast());
        let encoded = {
            use std::io::Write;
            let mut buffer = std::io::BufWriter::with_capacity(64 * 1024, &mut writer);
            serde_json::to_writer(&mut buffer, &value).is_ok() && buffer.flush().is_ok()
        };
        if encoded {
            if let Ok(bytes) = writer.finish() {
                return Self::Packed(bytes);
            }
        }
        Self::Original(value)
    }
    pub(super) fn json(&self) -> Result<String, String> {
        match self {
            Self::Original(value) => serde_json::to_string(value).map_err(|e| e.to_string()),
            Self::Packed(bytes) => {
                let mut text = String::new();
                GzDecoder::new(&bytes[..])
                    .read_to_string(&mut text)
                    .map_err(|e| e.to_string())?;
                Ok(text)
            }
        }
    }
}
#[test]
fn retains_the_exact_json_after_multiple_reads() {
    let value = serde_json::json!({"run_id":"abc","extracted_text":"Δoutput\n".repeat(50000),"report":{"steps":[1.23,true,null]}});
    let expected = value.to_string();
    let kept = Retained::new(value);
    assert!(matches!(&kept,Retained::Packed(data) if data.len()<expected.len()));
    assert_eq!(kept.json().unwrap(), expected);
    assert_eq!(kept.json().unwrap(), expected);
}
