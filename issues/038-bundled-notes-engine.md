# 038: Bundled notes engine (llama.cpp as dylibs), Mneme's list and the model file check

Status: done · PRD: [07](../prds/07-enhanced-notes.md) · Lane: llm · Depends on: 037 · Owns: `crates/mneme-llm/` (new), the notes-model additions in `crates/mneme-transcribe/src/models/` (catalog entries and a downloader entry point that is not Whisper-specific), one `members` line in the root `Cargo.toml` (and a `[patch.crates-io]` entry there if the build script fix needs one)

## Goal

Run a GGUF model on this Mac with Metal, linked the way issue 037 chose, and let the user get one: download the model in Mneme's list, or point at a `.gguf` file already on disk.

## Scope

1. **Linking**, as 037 decided: `llama-cpp-2 = "=0.1.161"` (or a newer exact pin), default features off, features `metal` and `dynamic-link`, so llama.cpp and its ggml are dylibs apart from whisper-rs's static ggml. Fix `llama-cpp-sys-2`'s build script panic under Cargo 1.100's build folder layout (it looks for `<target>/<profile>/deps` one level too high): an upstream pull request, a `[patch.crates-io]` copy with the fix, or a Cargo setting that avoids it. A `mkdir` by hand is not a fix. `spikes/037-llm/` shows what works.
2. **Engine** in `mneme-llm`. Render the model's own chat template with a Jinja engine (for example `minijinja`), not llama.cpp's built-in template matching, which does not know newer formats (it fails on Gemma 4's) and cannot pass `enable_thinking=false`, which Qwen3.5 needs. All `llama-cpp-2` calls in one file (its README warns the API can be misused into undefined behavior). Load a GGUF file with a given context size, generate from a chat-style prompt with greedy or fixed-seed sampling, stream each piece of text to a callback, and stop within a second when the callback or a cancel flag says so. The binding cannot interrupt a decode under way (its issue #1180), so feed the prompt in batches of about 512 tokens and check cancel between batches and between tokens. Loaded for one enhancement and dropped after it: no warm cache. The crate does not depend on `mneme-enhance`; issue 042 connects the two.
3. **Mneme's list.** One catalog entry from 037: Qwen3.5 4B, `Qwen3.5-4B-Q4_K_M.gguf` from `ggml-org/Qwen3.5-4B-GGUF`, 3,032,091,584 bytes, SHA-256 `217002fa8008ef4fc6d548353a3aebef055a96e6ff8e0e2c0953ef8254a89c14`, Apache-2.0, small tier (tier, license, source, file name, size, SHA-256, default context size) next to the Whisper catalog, downloaded by the same downloader: temp file, progress, SHA-256 check, rename into place, delete, cancel. The network stays inside `mneme-transcribe`'s downloader, so the local-only audit does not change here.
4. **Too large.** Read `hw.memsize` and flag the model as too large for the Mac from 037's measured memory: a warning, never a block. The catalog keeps the tier field so the standard and large tiers (a later feature) are added as entries; the memory-based Recommended mark comes with them, and with one model `recommended` is always true.
5. **Model file check.** `inspect_gguf(path)`: reads the GGUF header and metadata (model name, context length) without loading the model; size against about 60% of the Mac's memory gives `tooLarge`; a missing file is its own error with the path. The file is used where it is. The file picker itself is issue 042's.

## Acceptance criteria

- [x] Unit tests: the too-large flag at its memory boundary; `inspect_gguf` on a valid header, a non-GGUF file, a truncated file and a missing path; catalog entries well formed; a notes model downloads, verifies, cancels and deletes against the existing local test server.
- [x] Integration test: the small model generates text from a fixed prompt, the same text twice with the same seed, and a cancel stops it within a second. Skips cleanly when the model file is absent.
- [x] One-process test: Whisper transcribes the committed test WAV, the notes model generates, Whisper transcribes again with the notes model loaded and after it is dropped, and the process exits without aborting (issue 005's exit rule). Skips cleanly without the model files. It must fail if llama.cpp is ever linked statically: show that in the Result by building once without `dynamic-link`.
- [x] `cargo test -p mneme-llm -p mneme-transcribe`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check` and `scripts/audit-local-only.sh` pass.

## Manual checks

- [ ] Activity Monitor: memory returns to its level before the enhancement once the engine is dropped.

Part of Francesco's try of the debug build on 2026-12-03 (see issue 042's manual checks): everything seemed to work, but whether this check was among those run was not recorded.

## Result

Done 2026-12-02 on macOS 27.0.1, Apple M2 Pro, 32 GB, rustc and Cargo 1.100.0. Models used, already on this Mac and never downloaded: `Qwen3.5-4B-Q4_K_M.gguf` from 037 and Whisper `ggml-tiny.en.bin`.

**Build script fix: a fork, through `[patch.crates-io]`.** `llama-cpp-sys-2` 0.1.161 is still the latest release, and its `build.rs` on `main` (checked 2026-12-02) still takes `OUT_DIR`'s third ancestor as the profile folder. Cargo 1.100 says the new build folder layout "is now always enabled", so no Cargo setting can turn it off. The fix lives in Francesco's fork, [francesco-hayes/llama-cpp-rs](https://github.com/francesco-hayes/llama-cpp-rs/tree/fix-build-dir-layout), branch `fix-build-dir-layout`, commit `e8d8ca4`: the release's own upstream commit (`e7af607e`, from the crate's `.cargo_vcs_info.json`) plus one change to `llama-cpp-sys-2/build.rs`, two functions marked "Mneme patch":

- `get_cargo_target_dir` takes the parent of the nearest `build` folder above `OUT_DIR`. That is right in both layouts (`<profile>/build/<pkg>-<hash>/out` and `<profile>/build/<pkg>/<hash>/out`).
- `link_asset_into` replaces the three hard-link blocks. It skips a folder that does not exist, which is `deps/`: the new layout has no shared `deps` folder. It turns a failed link into a `cargo:warning` instead of a panic.

The root `Cargo.toml` has the `[patch.crates-io]` entry pinned to that commit, with a comment saying when to drop it. The agent first built this as a 40 MB copy of the crate in `vendor/` (1,920 files, almost all llama.cpp source); Francesco chose the fork instead so that copy never entered the repo's history. A fresh checkout fetches the fork and its llama.cpp submodule from GitHub on its first build. No upstream pull request is open yet.

**Built**

- `crates/mneme-llm/` (new). Its dependencies are `llama-cpp-2 =0.1.161` (default features off, `metal` and `dynamic-link`), `minijinja` and `minijinja-contrib` 3.1.0 (`pycompat`), and `libc`. Dev-only: `mneme-transcribe`, `mneme-core`, `hound`, `tempfile`. It does not depend on `mneme-enhance`.
  - `engine.rs` holds every `llama-cpp-2` call. `NotesEngine::load(path, &LoadOptions { context_tokens })` puts all layers on Metal and fails at once if the file has no chat template. `generate(messages, &GenerateOptions, on_text, cancel)` renders the template, tokenizes it, and feeds the prompt in batches. It samples greedily or with a fixed seed (top-k 40, top-p 0.95, temperature, seed). It streams complete UTF-8 pieces to `on_text`, and stops on `cancel` or when `on_text` returns `ControlFlow::Break`. The context is created inside each `generate` and dropped before it returns. Dropping the engine frees the model, so nothing stays warm. The llama.cpp backend is started once per process and its logs are off. `render_prompt` and `count_tokens` (real tokens) are public for 042.
  - **Batch size is 256, not 512.** Reading the prompt at 512 tokens per batch took 0.9–1.1 s per batch here, about 500 tokens a second as 037 measured. That is too close to the one-second cancel promise, and slower Macs would go over it. At 256, reading a 12,920-token prompt took 26.5 s against 26.1 s (2% slower), and the cancel took 0.42 s. `generate` also waits for each batch (`synchronize`) before checking cancel. Without that wait, Metal queued the whole prompt at once and a cancel arrived only after all of it.
  - `template.rs` renders the GGUF's own chat template with minijinja, as `transformers` does. That means `trim_blocks` and `lstrip_blocks`, Python string methods, `raise_exception`, `messages`, `add_generation_prompt`, `enable_thinking` (false by default), `bos_token` and `eos_token`. For Qwen3.5 the rendered prompt ends with `<|im_start|>assistant\n<think>\n\n</think>\n\n`, as checked against the real file.
  - `gguf.rs` holds `inspect_gguf(path)`, in plain Rust with no llama.cpp. It reads the header and metadata (`general.name`, `general.architecture`, `<arch>.context_length`, and whether there is a chat template) and skips everything else by seeking. On the 3 GB file it returns in well under a second. Errors are `NotFound { path }`, `NotGguf`, `Truncated`, `Invalid` and `Io`. `too_large` compares the file size with this Mac's memory.
  - `memory.rs` holds `mac_memory_bytes()` (`sysctlbyname("hw.memsize")`) and `too_large(required, memory)`, which is true when `required` is more than 60% of the memory. The same rule covers both sources. For Mneme's list, `required` is 037's measured peak (`memory_bytes`). For a picked file it is the file size. Qwen3.5 4B (4.86 GB) is under the 8 GB Mac limit of 5.15 GB, so the small model is not flagged on any supported Mac.
- `crates/mneme-transcribe/src/models/notes_catalog.rs` holds `NotesModelSpec` (id, name, tier, license, repository, revision, file name, URL, size, SHA-256, `context_tokens` 24,576, `memory_bytes` 4.86 GB, note), `NotesTier`, `notes_catalog()` and `find_notes_model()`. It has one entry, `qwen3.5-4b`. Its size and SHA-256 were read again from Hugging Face's tree API and a `HEAD` on the URL: they match 037's. The URL is pinned to commit `8d43d974efc48399cb58957ad49c8b26bf5a109c`.
- The non-Whisper downloader entry point is `ModelStore::open_notes(dir)`: the same store, downloader, progress, checksum, rename, delete and cancel over the notes catalog. It needs its own folder, because opening a store deletes `.part` files in its folder. `lib.rs` re-exports the new names.
- The network stays in `mneme-transcribe`'s downloader. `mneme-llm` has no network-capable crate, and the audit passes unchanged.

**Tests**

| Check | Result |
| --- | --- |
| `cargo test -p mneme-llm -p mneme-transcribe` with `MNEME_TEST_NOTES_MODEL` and `MNEME_TEST_MODEL` set | All pass. mneme-llm: 21 unit, 7 in `tests/generate.rs`, 1 in `tests/one_process.rs`, 1 doc test. mneme-transcribe: 117 unit (4 new notes tests) and its existing suites. Greedy reply: "The capital of France is Paris." twice. The seeded reply was the same twice. Cancel during the reply: 2–5 ms. Cancel while reading a 12,920-token prompt: 0.42 s |
| The same without the variables | Every model test prints `SKIPPED …` and passes |
| One process | Whisper transcribes the speech WAV, Qwen generates, Whisper transcribes again with Qwen loaded and again after it is dropped, and the process exits 0 |
| **Static link** (`features = ["metal"]`, built once, then put back) | `cargo test` **built fine** with 355 `duplicate symbol` linker warnings. `tests/one_process.rs` then aborted: `ggml.c:5573: GGML_ASSERT(a->op == GGML_OP_FLASH_ATTN_EXT) failed`, `signal: 6, SIGABRT`, exit 101. That is the crash 037 saw, now a failing test |
| Break-it checks (one at a time, then restored) | No cancel check before prompt batches: the prompt cancel test failed (25.4 s). `>=` instead of `>` in `too_large`: three boundary tests failed |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo fmt --all -- --check` | clean |
| `scripts/audit-local-only.sh` | passed, unchanged |

All test text was written for the tests. Nothing came from real meetings.

**For 042: shipping the dylibs**

- A binary that links `mneme-llm` loads six dylibs through `@rpath`, under the names `libllama.0.dylib`, `libllama-common.0.dylib`, `libggml.0.dylib`, `libggml-base.0.dylib`, `libggml-cpu.0.dylib` and `libggml-metal.0.dylib` (16 MB in all). It has no rpath of its own. `cargo test` and `cargo run` find the dylibs because Cargo puts its link search paths on `DYLD_FALLBACK_LIBRARY_PATH`. A built app will not.
- Where Cargo puts them: the patched build script hard-links them into `target/<profile>/` (for example `target/release/`, or `target/<triple>/release/` with `--target`), next to the app binary. Each is a real file `lib*.0.6.0.dylib` or `lib*.0.26.0.dylib` plus `.0` and plain symlinks. The originals are in `target/<profile>/build/llama-cpp-sys-2/<hash>/out/lib/`.
- 042 needs to copy the six real files into `Mneme.app/Contents/Frameworks/` under their `.0.dylib` names (or copy the `.0` symlinks with `cp -L`). It needs to add `-Wl,-rpath,@executable_path/../Frameworks` to the app binary from `src-tauri/build.rs`, and to sign and notarize the six with the app.

**Not done or not verified**

- **Activity Monitor (manual, for Francesco):** check that memory returns to its level before the enhancement once the engine is dropped. Not checked here. The code drops the context at the end of each `generate` and the model with the engine.
- Cancel timing was measured on an M2 Pro only. A slower Mac reads the prompt more slowly, so its worst case is about two of these 256-token batches.
- The first model load in a new process after a build compiles Metal's shader libraries for a few seconds, as 037 found. A real model on a short, odd prompt can loop: one test prompt ("three colours… and nothing else") made Qwen3.5 4B repeat its answer with stray `</think>` tags, so the test prompt was changed. 040's output checks exist for that kind of failure.
- Fresh builds print two harmless warnings from the patched build script: `cc::Tool::env` is deprecated, and "common feature was enabled, but no common library was found". The second happens because `llama-cpp-2` turns on the sys crate's default `common` feature. Neither fails clippy.
- No upstream pull request or issue was opened for the build script.
