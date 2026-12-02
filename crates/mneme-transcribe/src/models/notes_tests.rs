//! Tests of the notes catalog and of notes model downloads. Downloads run
//! against [`TestServer`] on 127.0.0.1 with a made-up "model", like the
//! Whisper download tests in `tests.rs`, so none of them uses the network.

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tempfile::TempDir;

use super::catalog::MODEL_HOST;
use super::download::{DownloadProgress, DownloadState, NetPolicy, hex, part_path};
use super::error::ModelError;
use super::notes_catalog::{NotesModelSpec, NotesTier, find_notes_model, notes_catalog};
use super::store::ModelStore;
use super::test_server::{Reply, TestServer};

const SOON: Duration = Duration::from_secs(10);

fn test_policy() -> NetPolicy {
    NetPolicy {
        allow_plain_http_to_loopback: true,
        resolve_timeout: Duration::from_secs(5),
        connect_timeout: Duration::from_secs(5),
        response_timeout: Duration::from_secs(5),
        read_timeout: Duration::from_secs(60),
    }
}

/// Bytes that start like a GGUF file and then do not repeat.
fn fake_gguf(len: usize) -> Vec<u8> {
    let mut state: u32 = 7;
    let mut bytes: Vec<u8> = b"GGUF".to_vec();
    bytes.extend((4..len).map(|_| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 8) as u8
    }));
    bytes
}

/// A notes catalog entry for `body` at `url`, otherwise like the real one.
fn notes_spec_for(url: String, body: &[u8]) -> NotesModelSpec {
    NotesModelSpec {
        url,
        size_bytes: body.len() as u64,
        sha256: hex(&Sha256::digest(body)),
        ..notes_catalog()[0].clone()
    }
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn notes_catalog_entries_are_well_formed() {
    let catalog = notes_catalog();
    assert!(!catalog.is_empty());
    let mut ids = HashSet::new();
    let mut file_names = HashSet::new();
    for spec in catalog {
        assert!(ids.insert(spec.id.as_str()), "{} is listed twice", spec.id);
        assert!(file_names.insert(spec.file_name.as_str()));
        assert!(!spec.name.is_empty() && !spec.note.is_empty());
        assert!(spec.file_name.ends_with(".gguf"), "{}", spec.file_name);
        assert!(!spec.file_name.contains('/'));
        assert_eq!(
            spec.url,
            format!(
                "https://{MODEL_HOST}/{}/resolve/{}/{}",
                spec.repository, spec.revision, spec.file_name
            )
        );
        assert_eq!(spec.revision.len(), 40, "{} is pinned to a commit", spec.id);
        assert!(spec.revision.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(spec.sha256.len(), 64);
        assert!(
            spec.sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        // Licenses that let an open-source app download the model (PRD 07).
        assert!(
            ["Apache-2.0", "MIT"].contains(&spec.license.as_str()),
            "{}",
            spec.license
        );
        assert!(spec.size_bytes > 1_000_000_000);
        // Memory covers at least the weights.
        assert!(spec.memory_bytes > spec.size_bytes);
        assert!(spec.context_tokens >= 8_192);
        assert_eq!(find_notes_model(&spec.id), Some(spec));
    }
    // A store over the catalog accepts it.
    let dir = TempDir::new().unwrap();
    let store = ModelStore::open_notes(dir.path()).unwrap();
    assert_eq!(store.list().len(), catalog.len());
    assert!(store.list().iter().all(|model| !model.installed));
}

#[test]
fn the_small_model_is_the_one_issue_037_picked() {
    let spec = find_notes_model("qwen3.5-4b").expect("the small model is listed");
    assert_eq!(spec.tier, NotesTier::Small);
    assert_eq!(spec.tier.as_str(), "small");
    assert_eq!(spec.repository, "ggml-org/Qwen3.5-4B-GGUF");
    assert_eq!(spec.file_name, "Qwen3.5-4B-Q4_K_M.gguf");
    assert_eq!(spec.size_bytes, 3_032_091_584);
    assert_eq!(
        spec.sha256,
        "217002fa8008ef4fc6d548353a3aebef055a96e6ff8e0e2c0953ef8254a89c14"
    );
    assert_eq!(spec.license, "Apache-2.0");
    assert_eq!(spec.context_tokens, 24_576);
    let download = spec.download_spec();
    assert_eq!(download.id, spec.id);
    assert_eq!(download.url, spec.url);
    assert!(!download.english_only && !download.retired);
}

/// A notes model downloads, verifies and deletes, then a second download is
/// cancelled and leaves nothing behind.
#[test]
fn a_notes_model_downloads_verifies_cancels_and_deletes() {
    let server = TestServer::start();
    let dir = TempDir::new().unwrap();
    let body = fake_gguf(300_000);
    server.route("/qwen.gguf", Reply::Ok(body.clone()));
    let spec = notes_spec_for(server.url("/qwen.gguf"), &body);
    let store =
        ModelStore::open_notes_with_policy(dir.path(), std::slice::from_ref(&spec), test_policy())
            .unwrap();

    let handle = store.start_download(&spec.id, |_| {}).unwrap();
    let path = handle.wait().expect("the download succeeds");
    assert_eq!(path, dir.path().join(&spec.file_name));
    assert_eq!(fs::read(&path).unwrap(), body);
    assert_eq!(store.installed_path(&spec.id).unwrap(), path);
    store.verify(&spec.id).expect("the checksum matches");

    store.delete(&spec.id).unwrap();
    assert!(!store.is_installed(&spec.id));
    assert_eq!(files_in(dir.path()), [] as [&str; 0]);

    // Cancel while the server holds back the rest of the file.
    let pause_after = 100_000;
    server.route(
        "/qwen.gguf",
        Reply::Gated {
            body: body.clone(),
            pause_after,
        },
    );
    let (sender, events) = mpsc::channel::<DownloadProgress>();
    let handle = store
        .start_download(&spec.id, move |event| {
            let _ = sender.send(event);
        })
        .unwrap();
    let part = part_path(dir.path(), &spec.download_spec());
    let deadline = Instant::now() + SOON;
    while fs::metadata(&part).map(|m| m.len()).ok() != Some(pause_after as u64) {
        assert!(Instant::now() < deadline, "the .part file never filled");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(store.cancel_download(&spec.id));
    assert_eq!(handle.wait(), Err(ModelError::Cancelled));
    assert_eq!(files_in(dir.path()), [] as [&str; 0]);
    let last = events.try_iter().last().expect("events arrived");
    assert_eq!(last.state, DownloadState::Cancelled);
    assert_eq!(last.model_id, spec.id);
}

/// The real small model, when a copy is on this Mac, has the catalog's size.
/// Set `MNEME_TEST_NOTES_MODEL` to its path. Only the size is compared:
/// hashing 3 GB in a debug build takes about a minute.
#[test]
fn a_local_notes_model_has_its_catalog_size() {
    let path = std::env::var_os("MNEME_TEST_NOTES_MODEL").map(std::path::PathBuf::from);
    let Some(path) = path.filter(|path| path.is_file()) else {
        let _ = writeln!(
            std::io::stderr(),
            "SKIPPED a_local_notes_model_has_its_catalog_size: MNEME_TEST_NOTES_MODEL is not \
             set to a file"
        );
        return;
    };
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let Some(spec) = notes_catalog().iter().find(|spec| spec.file_name == name) else {
        let _ = writeln!(
            std::io::stderr(),
            "SKIPPED a_local_notes_model_has_its_catalog_size: {name} is not in the catalog"
        );
        return;
    };
    assert_eq!(fs::metadata(&path).unwrap().len(), spec.size_bytes);
}
