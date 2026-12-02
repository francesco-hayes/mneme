//! The fixed list of notes models in Mneme's list (PRD 07): GGUF files the
//! bundled engine (`mneme-llm`) runs, downloaded by the same downloader as
//! the Whisper models.
//!
//! This version ships one model, from the small tier (issue 037). The
//! standard and large tiers come in a later feature as more entries; each
//! entry keeps its tier so they need no change to the type.
//!
//! The size and SHA-256 were read from Hugging Face on 2026-12-02 and never
//! typed from memory, the same way as the Whisper catalog's:
//!
//! - `https://huggingface.co/api/models/<repository>/tree/<revision>` lists
//!   the file with the size and SHA-256 (`lfs.oid`) of its LFS object.
//! - A `HEAD` request on the download URL repeats both in the
//!   `x-linked-size` and `x-linked-etag` headers. They agreed, and match the
//!   values issue 037 checked against the downloaded file.
//!
//! The URL names a commit, not `main`, so a later change to the repository
//! cannot make the checksum stale.

use std::fmt;
use std::sync::LazyLock;

use super::catalog::{MODEL_HOST, ModelSpec};

/// A notes model's size class. The tier says roughly how much memory a model
/// needs, not how good its notes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotesTier {
    /// 3–4B parameters, a 2–3 GB file.
    Small,
    /// 7–8B parameters. None in this version.
    Standard,
    /// 12–14B parameters. None in this version.
    Large,
}

impl NotesTier {
    /// `small`, `standard` or `large`: the names the frontend contract uses.
    pub const fn as_str(self) -> &'static str {
        match self {
            NotesTier::Small => "small",
            NotesTier::Standard => "standard",
            NotesTier::Large => "large",
        }
    }
}

impl fmt::Display for NotesTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One notes model the app can download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesModelSpec {
    /// Stable identifier, for example `qwen3.5-4b`. The id the settings file
    /// (`NotesSource::list.modelId`) and the UI use.
    pub id: String,
    /// Name shown to the user, for example `Qwen3.5 4B`.
    pub name: String,
    pub tier: NotesTier,
    /// The model's license as an SPDX id, shown in Settings.
    pub license: String,
    /// The Hugging Face repository the file comes from.
    pub repository: String,
    /// The commit of [`repository`](Self::repository) the URL is pinned to.
    pub revision: String,
    /// File name inside the notes models folder.
    pub file_name: String,
    /// Where the file is downloaded from. Always HTTPS.
    pub url: String,
    /// Exact size of the file in bytes.
    pub size_bytes: u64,
    /// SHA-256 of the file: 64 lowercase hex characters.
    pub sha256: String,
    /// The context size in tokens the bundled engine loads the model with
    /// by default. Set from issue 037's runs, not the model's maximum:
    /// memory grows with it.
    pub context_tokens: u32,
    /// Peak memory of the model alone at [`context_tokens`](Self::context_tokens),
    /// as measured in issue 037 (weights read into memory, before Whisper's
    /// warm model). What `mneme_llm::too_large` compares with the Mac's
    /// memory.
    pub memory_bytes: u64,
    /// One line on the model, shown under its name.
    pub note: String,
}

impl NotesModelSpec {
    /// The entry as the downloader and [`ModelStore`](super::ModelStore) see
    /// it.
    pub fn download_spec(&self) -> ModelSpec {
        ModelSpec {
            id: self.id.clone(),
            name: self.name.clone(),
            file_name: self.file_name.clone(),
            url: self.url.clone(),
            size_bytes: self.size_bytes,
            sha256: self.sha256.clone(),
            english_only: false,
            retired: false,
            note: self.note.clone(),
        }
    }
}

/// Mneme's list of notes models, smallest first.
pub fn notes_catalog() -> &'static [NotesModelSpec] {
    &NOTES_CATALOG
}

/// The notes catalog entry with this id.
pub fn find_notes_model(id: &str) -> Option<&'static NotesModelSpec> {
    notes_catalog().iter().find(|spec| spec.id == id)
}

static NOTES_CATALOG: LazyLock<Vec<NotesModelSpec>> =
    LazyLock::new(|| NOTES_ENTRIES.iter().map(NotesEntry::to_spec).collect());

struct NotesEntry {
    id: &'static str,
    name: &'static str,
    tier: NotesTier,
    license: &'static str,
    repository: &'static str,
    revision: &'static str,
    file_name: &'static str,
    size_bytes: u64,
    sha256: &'static str,
    context_tokens: u32,
    memory_bytes: u64,
    note: &'static str,
}

impl NotesEntry {
    fn to_spec(&self) -> NotesModelSpec {
        NotesModelSpec {
            id: self.id.to_owned(),
            name: self.name.to_owned(),
            tier: self.tier,
            license: self.license.to_owned(),
            repository: self.repository.to_owned(),
            revision: self.revision.to_owned(),
            file_name: self.file_name.to_owned(),
            url: format!(
                "https://{MODEL_HOST}/{}/resolve/{}/{}",
                self.repository, self.revision, self.file_name
            ),
            size_bytes: self.size_bytes,
            sha256: self.sha256.to_owned(),
            context_tokens: self.context_tokens,
            memory_bytes: self.memory_bytes,
            note: self.note.to_owned(),
        }
    }
}

/// Qwen3.5 4B, picked in issue 037 from four meetings: the most accurate of
/// the small candidates and the only one with the speakers right on every
/// clean meeting. Its memory is the top of the 4.83–4.86 GB peak measured
/// at a 24,576-token context.
const NOTES_ENTRIES: &[NotesEntry] = &[NotesEntry {
    id: "qwen3.5-4b",
    name: "Qwen3.5 4B",
    tier: NotesTier::Small,
    license: "Apache-2.0",
    repository: "ggml-org/Qwen3.5-4B-GGUF",
    revision: "8d43d974efc48399cb58957ad49c8b26bf5a109c",
    file_name: "Qwen3.5-4B-Q4_K_M.gguf",
    size_bytes: 3_032_091_584,
    sha256: "217002fa8008ef4fc6d548353a3aebef055a96e6ff8e0e2c0953ef8254a89c14",
    context_tokens: 24_576,
    memory_bytes: 4_860_000_000,
    note: "Small and fast. Runs with thinking off.",
}];
