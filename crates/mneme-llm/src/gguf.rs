//! The model file check (PRD 07, "Model file"): reads a GGUF file's header
//! and metadata without loading the model, in plain Rust.
//!
//! GGUF (versions 2 and 3, little-endian) starts with the magic `GGUF`, a
//! `u32` version, a `u64` tensor count and a `u64` count of metadata
//! entries. Each entry is a key (a `u64` length and UTF-8 bytes), a `u32`
//! value type and the value. Only the few values needed are kept; the rest,
//! including the tokenizer's arrays of a quarter of a million strings, are
//! skipped by seeking, so the check reads well under a megabyte of a
//! multi-gigabyte file. Tensor data is never touched.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek};
use std::path::{Path, PathBuf};

use crate::error::GgufError;
use crate::memory::{mac_memory_bytes, too_large};

const MAGIC: &[u8; 4] = b"GGUF";

/// More metadata entries than any real file has; a count above it means the
/// header is corrupt.
const MAX_ENTRIES: u64 = 1 << 20;

/// Longest key accepted. Keys are short dotted names.
const MAX_KEY_BYTES: u64 = 64 * 1024;

/// Longest string value kept in memory (model names). Longer strings, such
/// as chat templates, are skipped.
const MAX_KEPT_STRING_BYTES: u64 = 4 * 1024;

/// How deep arrays of arrays may nest.
const MAX_ARRAY_DEPTH: u32 = 4;

/// What the check found in a model file. Field for field the frontend's
/// `ModelFileInfo`, plus the architecture and whether there is a chat
/// template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GgufInfo {
    /// The file, as given.
    pub path: PathBuf,
    /// `general.name` from the metadata, else the file name without
    /// `.gguf`.
    pub name: String,
    /// `general.architecture`, for example `qwen35`.
    pub architecture: Option<String>,
    /// The context length the model was trained for
    /// (`<architecture>.context_length`). The engine is loaded with a
    /// smaller context; this is the most the model can take.
    pub context_tokens: Option<u64>,
    /// The file's size in bytes.
    pub size_bytes: u64,
    /// True when the file has a chat template (`tokenizer.chat_template`),
    /// which the engine needs to build a prompt.
    pub has_chat_template: bool,
    /// The file is larger than [`MEMORY_SHARE_PERCENT`](crate::MEMORY_SHARE_PERCENT)
    /// of this Mac's memory. A warning, not a block. False when the memory
    /// cannot be read.
    pub too_large: bool,
}

/// Reads the GGUF header and metadata of `path` without loading the model,
/// and flags a file larger than about 60% of this Mac's memory.
///
/// The file is read where it is and never changed. Errors: a missing file
/// is [`GgufError::NotFound`] with the path, a file that is not GGUF is
/// [`GgufError::NotGguf`], one that ends inside its metadata is
/// [`GgufError::Truncated`].
pub fn inspect_gguf(path: impl AsRef<Path>) -> Result<GgufInfo, GgufError> {
    inspect_with_memory(path.as_ref(), mac_memory_bytes())
}

/// [`inspect_gguf`] with the Mac's memory given, for tests.
pub(crate) fn inspect_with_memory(
    path: &Path,
    mac_memory: Option<u64>,
) -> Result<GgufInfo, GgufError> {
    let io_error = |error: &io::Error| GgufError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    };
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(GgufError::NotFound {
                path: path.to_path_buf(),
            });
        }
        Err(error) => return Err(io_error(&error)),
    };
    if !metadata.is_file() {
        return Err(GgufError::Invalid {
            path: path.to_path_buf(),
            reason: "it is not a file".to_owned(),
        });
    }
    let size_bytes = metadata.len();
    let file = File::open(path).map_err(|e| io_error(&e))?;
    let mut reader = Reader {
        inner: BufReader::new(file),
        len: size_bytes,
    };
    let header = read_header(&mut reader).map_err(|problem| problem.into_error(path))?;

    let name = header
        .name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| file_stem(path));
    let context_tokens = header.architecture.as_ref().and_then(|arch| {
        header
            .context_lengths
            .get(&format!("{arch}.context_length"))
            .copied()
    });
    Ok(GgufInfo {
        path: path.to_path_buf(),
        name,
        architecture: header.architecture,
        context_tokens,
        size_bytes,
        has_chat_template: header.has_chat_template,
        too_large: mac_memory.is_some_and(|memory| too_large(size_bytes, memory)),
    })
}

fn file_stem(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    match name.strip_suffix(".gguf") {
        Some(stem) => stem.to_owned(),
        None => name,
    }
}

#[derive(Default)]
struct Header {
    name: Option<String>,
    architecture: Option<String>,
    /// Every `*.context_length` value, by key; the architecture may come
    /// after it.
    context_lengths: HashMap<String, u64>,
    has_chat_template: bool,
}

/// What went wrong while reading, before the path is attached.
#[derive(Debug)]
enum Problem {
    NotGguf,
    Truncated,
    Invalid(String),
    Io(io::Error),
}

impl Problem {
    fn into_error(self, path: &Path) -> GgufError {
        let path = path.to_path_buf();
        match self {
            Problem::NotGguf => GgufError::NotGguf { path },
            Problem::Truncated => GgufError::Truncated { path },
            Problem::Invalid(reason) => GgufError::Invalid { path, reason },
            Problem::Io(error) => GgufError::Io {
                path,
                message: error.to_string(),
            },
        }
    }
}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Problem::Truncated
        } else {
            Problem::Io(error)
        }
    }
}

/// A buffered file that knows its length, so a skip past the end is caught
/// (seeking past the end of a file succeeds).
struct Reader {
    inner: BufReader<File>,
    len: u64,
}

impl Reader {
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], Problem> {
        let mut buffer = [0_u8; N];
        self.inner.read_exact(&mut buffer)?;
        Ok(buffer)
    }

    fn u32(&mut self) -> Result<u32, Problem> {
        Ok(u32::from_le_bytes(self.bytes()?))
    }

    fn u64(&mut self) -> Result<u64, Problem> {
        Ok(u64::from_le_bytes(self.bytes()?))
    }

    fn position(&mut self) -> Result<u64, Problem> {
        Ok(self.inner.stream_position()?)
    }

    /// Skips `count` bytes, failing as truncated if that passes the end.
    fn skip(&mut self, count: u64) -> Result<(), Problem> {
        let position = self.position()?;
        let end = position.checked_add(count).ok_or(Problem::Truncated)?;
        if end > self.len {
            return Err(Problem::Truncated);
        }
        let offset = i64::try_from(count).map_err(|_| Problem::Truncated)?;
        self.inner.seek_relative(offset)?;
        Ok(())
    }

    /// Reads a string's length and checks the string fits in the file.
    fn string_len(&mut self) -> Result<u64, Problem> {
        let len = self.u64()?;
        let remaining = self.len.saturating_sub(self.position()?);
        if len > remaining {
            return Err(Problem::Truncated);
        }
        Ok(len)
    }

    fn string(&mut self, max: u64, what: &str) -> Result<String, Problem> {
        let len = self.string_len()?;
        if len > max {
            return Err(Problem::Invalid(format!("{what} is {len} bytes long")));
        }
        let mut bytes = vec![0_u8; usize::try_from(len).expect("checked against max")];
        self.inner.read_exact(&mut bytes)?;
        String::from_utf8(bytes).map_err(|_| Problem::Invalid(format!("{what} is not UTF-8")))
    }
}

/// GGUF value types.
mod kind {
    pub const U8: u32 = 0;
    pub const I8: u32 = 1;
    pub const U16: u32 = 2;
    pub const I16: u32 = 3;
    pub const U32: u32 = 4;
    pub const I32: u32 = 5;
    pub const F32: u32 = 6;
    pub const BOOL: u32 = 7;
    pub const STRING: u32 = 8;
    pub const ARRAY: u32 = 9;
    pub const U64: u32 = 10;
    pub const I64: u32 = 11;
    pub const F64: u32 = 12;
}

/// The size of a fixed-size value type, or `None` for strings and arrays.
fn fixed_size(value_type: u32) -> Result<Option<u64>, Problem> {
    Ok(Some(match value_type {
        kind::U8 | kind::I8 | kind::BOOL => 1,
        kind::U16 | kind::I16 => 2,
        kind::U32 | kind::I32 | kind::F32 => 4,
        kind::U64 | kind::I64 | kind::F64 => 8,
        kind::STRING | kind::ARRAY => return Ok(None),
        other => return Err(Problem::Invalid(format!("unknown value type {other}"))),
    }))
}

fn read_header(reader: &mut Reader) -> Result<Header, Problem> {
    let mut magic = [0_u8; 4];
    let mut got = 0;
    while got < magic.len() {
        match reader.inner.read(&mut magic[got..])? {
            0 => break,
            count => got += count,
        }
    }
    if magic[..got] != MAGIC[..got] || got == 0 {
        return Err(Problem::NotGguf);
    }
    if got < magic.len() {
        return Err(Problem::Truncated);
    }
    let version = reader.u32()?;
    if !(2..=3).contains(&version) {
        return Err(Problem::Invalid(format!(
            "GGUF version {version} is not supported"
        )));
    }
    let _tensor_count = reader.u64()?;
    let entries = reader.u64()?;
    if entries > MAX_ENTRIES {
        return Err(Problem::Invalid(format!(
            "it claims {entries} metadata entries"
        )));
    }

    let mut header = Header::default();
    for _ in 0..entries {
        let key = reader.string(MAX_KEY_BYTES, "a metadata key")?;
        let value_type = reader.u32()?;
        match (key.as_str(), value_type) {
            ("general.name", kind::STRING) => {
                header.name = Some(read_or_skip_string(reader)?);
            }
            ("general.architecture", kind::STRING) => {
                header.architecture = Some(reader.string(MAX_KEPT_STRING_BYTES, key.as_str())?);
            }
            ("tokenizer.chat_template", kind::STRING) => {
                header.has_chat_template = true;
                skip_value(reader, value_type, 0)?;
            }
            (key, kind::U32 | kind::U64 | kind::I32 | kind::I64)
                if key.ends_with(".context_length") =>
            {
                let value = match value_type {
                    kind::U32 | kind::I32 => u64::from(reader.u32()?),
                    _ => reader.u64()?,
                };
                header.context_lengths.insert(key.to_owned(), value);
            }
            _ => skip_value(reader, value_type, 0)?,
        }
    }
    Ok(header)
}

/// A name, or an empty string for one too long to keep.
fn read_or_skip_string(reader: &mut Reader) -> Result<String, Problem> {
    let len = reader.string_len()?;
    if len > MAX_KEPT_STRING_BYTES {
        reader.skip(len)?;
        return Ok(String::new());
    }
    let mut bytes = vec![0_u8; usize::try_from(len).expect("checked against the limit")];
    reader.inner.read_exact(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn skip_value(reader: &mut Reader, value_type: u32, depth: u32) -> Result<(), Problem> {
    if let Some(size) = fixed_size(value_type)? {
        return reader.skip(size);
    }
    if value_type == kind::STRING {
        let len = reader.string_len()?;
        return reader.skip(len);
    }
    // An array: element type, count, elements.
    if depth >= MAX_ARRAY_DEPTH {
        return Err(Problem::Invalid("arrays are nested too deeply".to_owned()));
    }
    let element_type = reader.u32()?;
    let count = reader.u64()?;
    match fixed_size(element_type)? {
        Some(size) => reader.skip(count.checked_mul(size).ok_or(Problem::Truncated)?),
        None => {
            // Each element takes at least 8 bytes (a string length, or an
            // array's type and count), which bounds the loop by the file.
            let remaining = reader.len.saturating_sub(reader.position()?);
            if count > remaining / 8 {
                return Err(Problem::Truncated);
            }
            for _ in 0..count {
                skip_value(reader, element_type, depth + 1)?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Builds GGUF bytes.
    #[derive(Default)]
    struct Builder {
        entries: Vec<u8>,
        count: u64,
    }

    impl Builder {
        fn key(&mut self, key: &str, value_type: u32) -> &mut Self {
            self.entries.extend((key.len() as u64).to_le_bytes());
            self.entries.extend(key.as_bytes());
            self.entries.extend(value_type.to_le_bytes());
            self.count += 1;
            self
        }

        fn string(&mut self, key: &str, value: &str) -> &mut Self {
            self.key(key, kind::STRING);
            self.raw_string(value)
        }

        fn raw_string(&mut self, value: &str) -> &mut Self {
            self.entries.extend((value.len() as u64).to_le_bytes());
            self.entries.extend(value.as_bytes());
            self
        }

        fn u32(&mut self, key: &str, value: u32) -> &mut Self {
            self.key(key, kind::U32);
            self.entries.extend(value.to_le_bytes());
            self
        }

        fn string_array(&mut self, key: &str, values: &[&str]) -> &mut Self {
            self.key(key, kind::ARRAY);
            self.entries.extend(kind::STRING.to_le_bytes());
            self.entries.extend((values.len() as u64).to_le_bytes());
            for value in values {
                self.raw_string(value);
            }
            self
        }

        fn f32_array(&mut self, key: &str, values: &[f32]) -> &mut Self {
            self.key(key, kind::ARRAY);
            self.entries.extend(kind::F32.to_le_bytes());
            self.entries.extend((values.len() as u64).to_le_bytes());
            for value in values {
                self.entries.extend(value.to_le_bytes());
            }
            self
        }

        fn build(&self, tensor_bytes: usize) -> Vec<u8> {
            let mut bytes = MAGIC.to_vec();
            bytes.extend(3_u32.to_le_bytes());
            bytes.extend(1_u64.to_le_bytes());
            bytes.extend(self.count.to_le_bytes());
            bytes.extend(&self.entries);
            bytes.extend(std::iter::repeat_n(0_u8, tensor_bytes));
            bytes
        }
    }

    fn qwen_like() -> Builder {
        let mut builder = Builder::default();
        builder
            .string("general.architecture", "qwen35")
            .string("general.name", "Qwen3.5-4B")
            .u32("qwen35.block_count", 32)
            .u32("qwen35.context_length", 262_144)
            .f32_array("qwen35.rope.freqs", &[1.0, 2.0])
            .string_array("tokenizer.ggml.tokens", &["a", "bc", "<|im_end|>"])
            .string("tokenizer.chat_template", "{{ messages }}");
        builder
    }

    fn write(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.path().join(name);
        std::fs::File::create(&path)
            .unwrap()
            .write_all(bytes)
            .unwrap();
        path
    }

    #[test]
    fn a_valid_header_gives_the_name_and_context_length() {
        let dir = tempfile::TempDir::new().unwrap();
        let bytes = qwen_like().build(1_000);
        let path = write(&dir, "model.gguf", &bytes);

        let info = inspect_with_memory(&path, Some(1 << 40)).unwrap();

        assert_eq!(info.path, path);
        assert_eq!(info.name, "Qwen3.5-4B");
        assert_eq!(info.architecture.as_deref(), Some("qwen35"));
        assert_eq!(info.context_tokens, Some(262_144));
        assert_eq!(info.size_bytes, bytes.len() as u64);
        assert!(info.has_chat_template);
        assert!(!info.too_large);
    }

    #[test]
    fn the_size_against_memory_gives_too_large() {
        let dir = tempfile::TempDir::new().unwrap();
        let bytes = qwen_like().build(1_000);
        let path = write(&dir, "model.gguf", &bytes);
        let size = bytes.len() as u64;
        // 60% of `memory` is exactly the size: not too large; one byte less
        // memory and it is. Unknown memory never flags.
        let memory = size * 100 / 60;
        assert_eq!(memory * 60, size * 100, "the fixture's size divides evenly");
        assert!(!inspect_with_memory(&path, Some(memory)).unwrap().too_large);
        assert!(
            inspect_with_memory(&path, Some(memory - 1))
                .unwrap()
                .too_large
        );
        assert!(!inspect_with_memory(&path, None).unwrap().too_large);
    }

    #[test]
    fn without_a_name_the_file_name_is_used() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut builder = Builder::default();
        // The context length before the architecture still counts.
        builder
            .u32("llama.context_length", 8_192)
            .string("general.architecture", "llama");
        let path = write(&dir, "My Model-Q4.gguf", &builder.build(0));

        let info = inspect_with_memory(&path, None).unwrap();

        assert_eq!(info.name, "My Model-Q4");
        assert_eq!(info.context_tokens, Some(8_192));
        assert!(!info.has_chat_template);
    }

    #[test]
    fn a_file_that_is_not_gguf_is_refused() {
        let dir = tempfile::TempDir::new().unwrap();
        let cases: [(&str, &[u8]); 3] = [
            ("whisper.bin", b"lmgg\x00\x00\x00\x00 a ggml file"),
            ("notes.md", b"# Meeting\n"),
            ("empty.gguf", b""),
        ];
        for (name, bytes) in cases {
            let path = write(&dir, name, bytes);
            assert_eq!(
                inspect_with_memory(&path, None),
                Err(GgufError::NotGguf { path }),
                "{name}"
            );
        }
    }

    #[test]
    fn a_truncated_file_is_refused_at_every_cut() {
        let dir = tempfile::TempDir::new().unwrap();
        // No tensor data, so every cut falls inside the header or metadata.
        let bytes = qwen_like().build(0);
        for cut in 1..bytes.len() {
            let path = write(&dir, "cut.gguf", &bytes[..cut]);
            assert_eq!(
                inspect_with_memory(&path, None),
                Err(GgufError::Truncated { path }),
                "cut at {cut} of {}",
                bytes.len()
            );
        }
        let path = write(&dir, "whole.gguf", &bytes);
        assert!(inspect_with_memory(&path, None).is_ok());
    }

    #[test]
    fn a_missing_path_is_its_own_error_with_the_path() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("moved.gguf");
        let error = inspect_gguf(&path).unwrap_err();
        assert_eq!(error, GgufError::NotFound { path: path.clone() });
        assert_eq!(
            error.to_string(),
            format!("Model file not found: {}", path.display())
        );
    }

    #[test]
    fn corrupt_counts_and_types_are_invalid_not_a_crash() {
        let dir = tempfile::TempDir::new().unwrap();

        let mut huge_count = MAGIC.to_vec();
        huge_count.extend(3_u32.to_le_bytes());
        huge_count.extend(0_u64.to_le_bytes());
        huge_count.extend(u64::MAX.to_le_bytes());
        let path = write(&dir, "count.gguf", &huge_count);
        assert!(matches!(
            inspect_with_memory(&path, None),
            Err(GgufError::Invalid { .. })
        ));

        let mut bad_type = Builder::default();
        bad_type.key("general.weird", 99);
        let path = write(&dir, "type.gguf", &bad_type.build(16));
        assert!(matches!(
            inspect_with_memory(&path, None),
            Err(GgufError::Invalid { .. })
        ));

        // An array claiming more strings than the file could hold.
        let mut big_array = Builder::default();
        big_array.key("tokenizer.ggml.tokens", kind::ARRAY);
        big_array.entries.extend(kind::STRING.to_le_bytes());
        big_array.entries.extend(u64::MAX.to_le_bytes());
        let path = write(&dir, "array.gguf", &big_array.build(0));
        assert!(matches!(
            inspect_with_memory(&path, None),
            Err(GgufError::Truncated { .. })
        ));

        let mut version_one = MAGIC.to_vec();
        version_one.extend(1_u32.to_le_bytes());
        version_one.extend([0_u8; 16]);
        let path = write(&dir, "v1.gguf", &version_one);
        assert!(matches!(
            inspect_with_memory(&path, None),
            Err(GgufError::Invalid { .. })
        ));
    }

    /// The real small model, when `MNEME_TEST_NOTES_MODEL` points at it.
    #[test]
    fn the_real_notes_model_reads_without_loading() {
        let Some(path) = crate::test_model_path("the_real_notes_model_reads_without_loading")
        else {
            return;
        };
        let started = std::time::Instant::now();
        let info = inspect_gguf(&path).unwrap();
        assert!(info.has_chat_template);
        assert!(info.context_tokens.is_some_and(|tokens| tokens >= 32_768));
        assert!(!info.name.is_empty());
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }
}
