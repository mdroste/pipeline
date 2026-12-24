//! Reads the description at the start of a GGUF model file.
//!
//! The file comes from another app or the internet, so nothing in it is
//! trusted: every count and length is checked against a limit and against the
//! file's own size before it is used. The weights are never read.

use std::io::{BufReader, Read, Seek};

/// The specification allows keys of 64 KB. Real ones are under 100 bytes.
const LONGEST_KEY: u64 = 64 * 1024;
/// Chat templates run to about 20 KB.
const LONGEST_TEXT: u64 = 1024 * 1024;
const MOST_ENTRIES: u64 = 10_000;
/// Large vocabularies have about half a million entries.
const MOST_ITEMS: u64 = 20_000_000;
/// Headers run to about 20 MB, nearly all of it vocabulary.
const LONGEST_HEADER: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub architecture: String,
    /// `model`, or `mmproj` for the part that reads images.
    pub kind: String,
    /// Parameters as the publisher writes them, such as `28B`.
    pub size_label: String,
    pub parameter_count: Option<u64>,
    /// The most tokens the model was built to read.
    pub context_length: Option<u64>,
    pub has_chat_template: bool,
    /// The template has a place for tools.
    pub tools: bool,
    /// Reads images by itself, or is the file that does.
    pub vision: bool,
    /// Makes embeddings or drafts for another model instead of answering.
    pub helper: bool,
    /// Files the model is split into.
    pub parts: Option<u64>,
    /// The same model file has the same number wherever it is kept.
    pub fingerprint: u64,
}

impl Header {
    /// Whether a person could hold a conversation with it.
    pub fn chats(&self) -> bool {
        self.has_chat_template
            && !self.helper
            && self.architecture != "clip"
            && matches!(self.kind.as_str(), "" | "model")
    }
}

#[derive(Debug, PartialEq)]
enum Value {
    Text(String),
    Number(u64),
    Yes(bool),
    /// Passed over: a list, a fraction, or text too long to be of use.
    Other(u64),
}

struct Reader<R> {
    inner: BufReader<R>,
    /// Bytes left before the header is too long to be one.
    left: u64,
}

type Outcome<T> = Result<T, String>;

fn broken() -> String {
    "This isn’t a complete GGUF file.".into()
}

impl<R: Read + Seek> Reader<R> {
    fn bytes<const N: usize>(&mut self) -> Outcome<[u8; N]> {
        self.spend(N as u64)?;
        let mut bytes = [0; N];
        self.inner.read_exact(&mut bytes).map_err(|_| broken())?;
        Ok(bytes)
    }

    fn spend(&mut self, bytes: u64) -> Outcome<()> {
        self.left = self.left.checked_sub(bytes).ok_or_else(broken)?;
        Ok(())
    }

    fn u32(&mut self) -> Outcome<u32> {
        Ok(u32::from_le_bytes(self.bytes()?))
    }

    fn u64(&mut self) -> Outcome<u64> {
        Ok(u64::from_le_bytes(self.bytes()?))
    }

    fn skip(&mut self, bytes: u64) -> Outcome<()> {
        self.spend(bytes)?;
        let bytes = i64::try_from(bytes).map_err(|_| broken())?;
        self.inner.seek_relative(bytes).map_err(|_| broken())
    }

    fn text(&mut self, limit: u64) -> Outcome<Option<String>> {
        let length = self.u64()?;
        if length > limit {
            self.skip(length)?;
            return Ok(None);
        }
        self.spend(length)?;
        let mut bytes = vec![0; length as usize];
        self.inner.read_exact(&mut bytes).map_err(|_| broken())?;
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    fn value(&mut self, kind: u32) -> Outcome<Value> {
        Ok(match kind {
            0 => Value::Number(self.bytes::<1>()?[0].into()),
            2 => Value::Number(u16::from_le_bytes(self.bytes()?).into()),
            4 => Value::Number(self.u32()?.into()),
            10 => Value::Number(self.u64()?),
            1 => signed(i8::from_le_bytes(self.bytes()?).into()),
            3 => signed(i16::from_le_bytes(self.bytes()?).into()),
            5 => signed(i32::from_le_bytes(self.bytes()?).into()),
            11 => signed(i64::from_le_bytes(self.bytes()?)),
            6 => Value::Other(self.u32()?.into()),
            12 => Value::Other(self.u64()?),
            7 => Value::Yes(self.bytes::<1>()?[0] != 0),
            8 => match self.text(LONGEST_TEXT)? {
                Some(text) => Value::Text(text),
                None => Value::Other(LONGEST_TEXT),
            },
            9 => Value::Other(self.list()?),
            _ => return Err(broken()),
        })
    }

    /// Passes over a list and returns its length. Lists inside lists aren't
    /// used by any model, so one is refused rather than followed.
    fn list(&mut self) -> Outcome<u64> {
        let kind = self.u32()?;
        let count = self.u64()?;
        if count > MOST_ITEMS {
            return Err(broken());
        }
        let width = match kind {
            0 | 1 | 7 => 1,
            2 | 3 => 2,
            4..=6 => 4,
            10..=12 => 8,
            8 => {
                for _ in 0..count {
                    let length = self.u64()?;
                    self.skip(length)?;
                }
                return Ok(count);
            }
            _ => return Err(broken()),
        };
        self.skip(count * width)?;
        Ok(count)
    }
}

fn signed(number: i64) -> Value {
    u64::try_from(number).map_or(Value::Other(number.unsigned_abs()), Value::Number)
}

/// Reads the header of a file `size` bytes long.
pub fn read(file: impl Read + Seek, size: u64) -> Outcome<Header> {
    use std::hash::{Hash as _, Hasher as _};
    let mut reader = Reader {
        inner: BufReader::with_capacity(256 * 1024, file),
        left: size.min(LONGEST_HEADER),
    };
    if &reader.bytes::<4>()? != b"GGUF" || !(2..=3).contains(&reader.u32()?) {
        return Err(broken());
    }
    let tensors = reader.u64()?;
    let entries = reader.u64()?;
    if entries > MOST_ENTRIES {
        return Err(broken());
    }
    let mut header = Header::default();
    let mut known = std::collections::hash_map::DefaultHasher::new();
    (size, tensors, entries).hash(&mut known);
    let mut causal = true;
    let mut pooled = false;
    for _ in 0..entries {
        let key = reader.text(LONGEST_KEY)?.ok_or_else(broken)?;
        let kind = reader.u32()?;
        let value = reader.value(kind)?;
        key.hash(&mut known);
        match &value {
            Value::Text(text) => text.hash(&mut known),
            Value::Number(number) | Value::Other(number) => number.hash(&mut known),
            Value::Yes(yes) => yes.hash(&mut known),
        }
        match (key.as_str(), value) {
            ("general.architecture", Value::Text(text)) => header.architecture = text,
            ("general.type", Value::Text(text)) => header.kind = text,
            ("general.size_label", Value::Text(text)) => header.size_label = text,
            ("general.parameter_count", Value::Number(count)) => {
                header.parameter_count = Some(count);
            }
            ("split.count", Value::Number(parts)) => header.parts = Some(parts),
            ("tokenizer.chat_template", Value::Text(template)) => {
                header.has_chat_template = !template.trim().is_empty();
                header.tools = template.contains("tools");
            }
            // A long template is still a template.
            ("tokenizer.chat_template", Value::Other(_)) => header.has_chat_template = true,
            ("clip.has_vision_encoder", Value::Yes(yes)) => header.vision = yes,
            (key, Value::Number(tokens)) if key.ends_with(".context_length") => {
                header.context_length = Some(tokens).filter(|tokens| *tokens > 0);
            }
            (key, Value::Yes(false)) if key.ends_with(".attention.causal") => causal = false,
            (key, Value::Number(1..)) if key.ends_with(".pooling_type") => pooled = true,
            (key, Value::Number(1..)) if key.ends_with(".vision.block_count") => {
                header.vision = true;
            }
            _ => (),
        }
    }
    header.helper = !causal || pooled;
    header.fingerprint = known.finish();
    Ok(header)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;

    pub(crate) enum Entry {
        Text(&'static str, String),
        Number(&'static str, u32),
        Yes(&'static str, bool),
        Words(&'static str, u32),
    }

    fn text(out: &mut Vec<u8>, text: &str) {
        out.extend((text.len() as u64).to_le_bytes());
        out.extend(text.as_bytes());
    }

    /// A model file with these entries and `weights` bytes after them.
    pub(crate) fn file(entries: &[Entry], weights: usize) -> Vec<u8> {
        let mut out = b"GGUF".to_vec();
        out.extend(3u32.to_le_bytes());
        out.extend(1u64.to_le_bytes());
        out.extend((entries.len() as u64).to_le_bytes());
        for entry in entries {
            match entry {
                Entry::Text(key, value) => {
                    text(&mut out, key);
                    out.extend(8u32.to_le_bytes());
                    text(&mut out, value);
                }
                Entry::Number(key, value) => {
                    text(&mut out, key);
                    out.extend(4u32.to_le_bytes());
                    out.extend(value.to_le_bytes());
                }
                Entry::Yes(key, value) => {
                    text(&mut out, key);
                    out.extend(7u32.to_le_bytes());
                    out.push(u8::from(*value));
                }
                Entry::Words(key, count) => {
                    text(&mut out, key);
                    out.extend(9u32.to_le_bytes());
                    out.extend(8u32.to_le_bytes());
                    out.extend(u64::from(*count).to_le_bytes());
                    for word in 0..*count {
                        text(&mut out, &format!("w{word}"));
                    }
                }
            }
        }
        out.resize(out.len() + weights, 0);
        out
    }

    /// A small chat model, as published.
    pub(crate) fn chat_model(name: &str) -> Vec<u8> {
        file(
            &[
                Entry::Text("general.architecture", "qwen3".into()),
                Entry::Text("general.type", "model".into()),
                Entry::Text("general.name", name.into()),
                Entry::Text("general.size_label", "0.6B".into()),
                Entry::Number("qwen3.context_length", 40_960),
                Entry::Words("tokenizer.ggml.tokens", 500),
                Entry::Text(
                    "tokenizer.chat_template",
                    "{%- if tools %}{{ tools }}{% endif %}".into(),
                ),
            ],
            4_096,
        )
    }

    pub(crate) fn image_reader() -> Vec<u8> {
        file(
            &[
                Entry::Text("general.architecture", "clip".into()),
                Entry::Text("general.type", "mmproj".into()),
                Entry::Yes("clip.has_vision_encoder", true),
            ],
            1_024,
        )
    }

    fn header(bytes: &[u8]) -> Outcome<Header> {
        read(Cursor::new(bytes), bytes.len() as u64)
    }

    #[test]
    fn a_chat_model_says_what_it_can_do() {
        let model = header(&chat_model("Qwen3 0.6B")).unwrap();
        assert!(model.chats() && model.tools && !model.vision);
        assert_eq!(model.context_length, Some(40_960));
        assert_eq!(model.size_label, "0.6B");
        assert_eq!(model, header(&chat_model("Qwen3 0.6B")).unwrap());
        let other = header(&chat_model("Another")).unwrap();
        assert_ne!(model.fingerprint, other.fingerprint);
    }

    #[test]
    fn a_helper_file_is_not_a_model_to_talk_to() {
        let eyes = header(&image_reader()).unwrap();
        assert!(eyes.vision && !eyes.chats());
        let template = || Entry::Text("tokenizer.chat_template", "{{ messages }}".into());
        // A draft model carries its big sibling's template.
        let draft = [
            Entry::Text("general.architecture", "dflash".into()),
            Entry::Yes("dflash.attention.causal", false),
            template(),
        ];
        assert!(!header(&file(&draft, 0)).unwrap().chats());
        let embedding = [
            Entry::Text("general.architecture", "qwen3".into()),
            Entry::Number("qwen3.pooling_type", 3),
            template(),
        ];
        assert!(!header(&file(&embedding, 0)).unwrap().chats());
        let base = [Entry::Text("general.architecture", "llama".into())];
        assert!(!header(&file(&base, 0)).unwrap().chats());
    }

    #[test]
    fn a_damaged_or_hostile_file_is_refused_without_reading_far() {
        let whole = chat_model("m");
        for cut in [0, 3, 10, 24, 60, 400] {
            assert!(header(&whole[..cut]).is_err(), "{cut}");
        }
        assert!(header(b"PK\x03\x04 not a model at all, but long enough").is_err());
        // A length far past the end of the file.
        let mut long = file(&[Entry::Text("general.name", "m".into())], 0);
        let at = 24;
        long[at..at + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(header(&long).is_err());
        // More entries than any model has.
        let mut many = whole.clone();
        many[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(header(&many).is_err());
    }
}
