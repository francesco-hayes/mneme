# 038: Bundled notes engine (llama.cpp as dylibs), Mneme's list and the model file check

Status: todo · PRD: [07](../prds/07-enhanced-notes.md) · Lane: llm · Depends on: 037 · Owns: `crates/mneme-llm/` (new), the notes-model additions in `crates/mneme-transcribe/src/models/` (catalog entries and a downloader entry point that is not Whisper-specific), one `members` line in the root `Cargo.toml` (and a `[patch.crates-io]` entry there if the build script fix needs one)

## Goal

Run a GGUF model on this Mac with Metal, linked the way issue 037 chose, and let the user get one: download the model in Mneme's list, or point at a `.gguf` file already on disk.

## Scope

1. **Linking**, as 037 decided: `llama-cpp-2 = "=0.1.161"` (or a newer exact pin), default features off, features `metal` and `dynamic-link`, so llama.cpp and its ggml are dylibs apart from whisper-rs's static ggml. Fix `llama-cpp-sys-2`'s build script panic under Cargo 1.100's build folder layout (it looks for `<target>/<profile>/deps` one level too high): an upstream pull request, a `[patch.crates-io]` copy with the fix, or a Cargo setting that avoids it. A `mkdir` by hand is not a fix. `spikes/037-llm/` shows what works.
2. **Engine** in `mneme-llm`. Render the model's own chat template with a Jinja engine (for example `minijinja`), not llama.cpp's built-in template matching, which does not know newer formats (it fails on Gemma 4's) and cannot pass `enable_thinking=false`, which Qwen3.5 needs. All `llama-cpp-2` calls in one file (its README warns the API can be misused into undefined behavior). Load a GGUF file with a given context size, generate from a chat-style prompt with greedy or fixed-seed sampling, stream each piece of text to a callback, and stop within a second when the callback or a cancel flag says so. The binding cannot interrupt a decode under way (its issue #1180), so feed the prompt in batches of about 512 tokens and check cancel between batches and between tokens. Loaded for one enhancement and dropped after it: no warm cache. The crate does not depend on `mneme-enhance`; issue 042 connects the two.
3. **Mneme's list.** One catalog entry from 037: Qwen3.5 4B, `Qwen3.5-4B-Q4_K_M.gguf` from `ggml-org/Qwen3.5-4B-GGUF`, 3,032,091,584 bytes, SHA-256 `217002fa8008ef4fc6d548353a3aebef055a96e6ff8e0e2c0953ef8254a89c14`, Apache-2.0, small tier (tier, license, source, file name, size, SHA-256, default context size) next to the Whisper catalog, downloaded by the same downloader: temp file, progress, SHA-256 check, rename into place, delete, cancel. The network stays inside `mneme-transcribe`'s downloader, so the local-only audit does not change here.
4. **Too large.** Read `hw.memsize` and flag the model as too large for the Mac from 037's measured memory: a warning, never a block. The catalog keeps the tier field so the standard and large tiers (a later feature) are added as entries; the memory-based Recommended mark comes with them, and with one model `recommended` is always true.
5. **Model file check.** `inspect_gguf(path)`: reads the GGUF header and metadata (model name, context length) without loading the model; size against about 60% of the Mac's memory gives `tooLarge`; a missing file is its own error with the path. The file is used where it is. The file picker itself is issue 042's.

## Acceptance criteria

- [ ] Unit tests: the too-large flag at its memory boundary; `inspect_gguf` on a valid header, a non-GGUF file, a truncated file and a missing path; catalog entries well formed; a notes model downloads, verifies, cancels and deletes against the existing local test server.
- [ ] Integration test: the small model generates text from a fixed prompt, the same text twice with the same seed, and a cancel stops it within a second. Skips cleanly when the model file is absent.
- [ ] One-process test: Whisper transcribes the committed test WAV, the notes model generates, Whisper transcribes again with the notes model loaded and after it is dropped, and the process exits without aborting (issue 005's exit rule). Skips cleanly without the model files. It must fail if llama.cpp is ever linked statically: show that in the Result by building once without `dynamic-link`.
- [ ] `cargo test -p mneme-llm -p mneme-transcribe`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check` and `scripts/audit-local-only.sh` pass.

## Manual checks

- [ ] Activity Monitor: memory returns to its level before the enhancement once the engine is dropped.

## Result

Not started.
