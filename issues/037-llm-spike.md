# 037: Spike: llama.cpp beside whisper.cpp, the small-tier model, speed and memory

Status: in progress · PRD: [07](../prds/07-enhanced-notes.md) · Lane: spike · Depends on: — · Owns: `spikes/037-llm/` (outside the workspace, never shipped), this file

## Goal

Answer the questions the rest of enhanced notes is built on, before any of it is built into the app: how the bundled engine is linked, which small-tier model is in Mneme's list, and how fast and how large it is on real meetings. Prompt quality is judged separately, through LM Studio's server, so it does not wait for the engine.

## Scope

Done in four parts, in this order. Part 1 is reported to Francesco before anything else is built.

1. **Linking.** whisper-rs and a llama.cpp binding (likely `llama-cpp-2`) each build their own copy of ggml. In one test binary in `spikes/037-llm/`, outside the Cargo workspace, try in this order and stop at the first that works:
   1. Both copies side by side. Links, loads a Whisper model and a GGUF model in one process, runs each once with Metal, and exits cleanly.
   2. One shared ggml built for both.
   3. llama.cpp's server as a bundled sidecar process, talked to over stdin/stdout or a socket bound to localhost only.
   Also check how actively the bindings crate is maintained, as issue 005 did for whisper-rs.
2. **Model.** Pick one small-tier model (3–4B) from candidates run on real meetings from this Mac. The standard and large tiers are a later feature (decided 2026-11-25). Licenses must allow an open-source app to download them (Apache-2.0 or MIT preferred). Record its source URL, file name, size and SHA-256, copied from the source. Ask before every download, naming the model and its size.
3. **Speed and memory.** For the pick, at one and two hours of transcript: time to first token, total time, peak memory with Whisper's warm model loaded, and the context size used. The context size chosen here becomes the bundled engine's default.
4. **Prompt draft.** A first prompt, judged on real meetings through LM Studio's local server on this Mac (Francesco starts it). Saved as `spikes/037-llm/prompt-draft.md` for issue 040 to adopt.

## Acceptance criteria

- [x] Part 1: each option tried is recorded with what was run and what happened (build errors, symbol clashes, runtime behavior). One is chosen, and what it changes in PRD 07 is written down.
- [x] Part 1: maintenance check of the chosen bindings crate recorded (releases, llama.cpp version tracked, activity, open macOS/Metal issues).
- [x] Part 2: the small-tier model picked, with license, source, file name, size and SHA-256 from the source.
- [ ] Part 3: a table of measured time and memory for the pick at one and two hours on this Mac, replacing the PRD's small-tier estimates.
- [ ] Part 4: `prompt-draft.md` exists, with notes on what it got wrong on the meetings it was tried on.
- [ ] Nothing in `crates/`, `src-tauri/` or `src/` changes. `scripts/audit-local-only.sh` passes.

## Manual checks

- [ ] Parts 2–4 use real meetings from this Mac. The real-call check of the Me and Them labels in [known-gaps.md](../docs/known-gaps.md) should be done first, so mislabeled lines are not mistaken for model errors.

## Result

### Part 1: linking (2026-11-25)

macOS 27.0.1, Apple M2 Pro, 32 GB, rustc 1.100.0, cmake 4.4.5, Command Line Tools only. Test binary: `spikes/037-llm/` (its own `[workspace]`, not a member of Mneme's). It runs Whisper, then the LLM, then Whisper again with the LLM still loaded, then the LLM again, drops the LLM, runs Whisper a third time, drops everything and exits. No model was downloaded: Whisper used `tiny.en` and `large-v3-turbo` from `crates/mneme-transcribe/models/`, and the LLM used two GGUF files already in LM Studio's folder (Qwen3-Embedding-0.6B Q8_0, 0.6 GB, and a 9B Qwen-based chat model at Q6_K, 7.4 GB).

Versions: `whisper-rs` 0.16.0 (whisper.cpp 1.8.3, **ggml 0.9.5**), `llama-cpp-2` 0.1.161 (libllama 0.6.0, **ggml 0.26.0**). Both with Metal.

| Option | What happened | Verdict |
| --- | --- | --- |
| 1a. Both static (the binding's default) | `cargo build` **finishes**: the 355 duplicate ggml symbols are only linker *warnings*, and the linker keeps whisper.cpp's copy. Whisper then runs correctly; llama.cpp aborts building its first graph, `GGML_ASSERT(a->op == GGML_OP_FLASH_ATTN_EXT)` in `ggml.c`, because its code is calling ggml 0.9.5's functions. Log: `spikes/037-llm/option1-static.log` (local only). | Fails. Dangerous, because the build looks fine. |
| 1b. Both side by side, llama.cpp as dylibs (`llama-cpp-2` feature `dynamic-link`) | No duplicate symbols. llama.cpp and its ggml become six dylibs (`libllama`, `libllama-common`, `libggml`, `libggml-base`, `libggml-cpu`, `libggml-metal`, about 16 MB). `libllama` binds ggml through the two-level namespace to its own dylibs (`libggml-base/_ggml_flash_attn_ext`); the main binary binds no ggml symbol from them, so Whisper keeps its static 0.9.5. Whisper transcribed the test WAV correctly before, during and after the LLM; the 9B model gave sensible, identical text on two runs at about 22 tokens/s on Metal; the process exited 0 both times (no exit abort). | **Works. Chosen.** |
| 2. One shared ggml | Not tried, because 1b worked. It would mean building whisper.cpp 1.8.3 against ggml 0.26.0, 17 minor versions apart; `whisper-rs-sys` has no system-ggml option, so it needs a fork. | Not needed. |
| 3. Sidecar `llama-server` | Not tried, because 1b worked. Still the fallback if the in-process engine proves unstable on long meetings; with stdin/stdout it would not trip the audit's socket check, a localhost socket would. | Fallback only. |

Two problems with 1b, both with workarounds:

- **Build script bug.** `llama-cpp-sys-2`'s `build.rs` finds the target folder as `OUT_DIR`'s third ancestor. Cargo 1.100's build folder (`target/release/build/<crate>/<hash>/out`) is one level deeper, so it hard-links the dylibs into `target/release/build/` and then panics on a missing `deps` folder. Workaround for the spike: `mkdir -p target/release/build/deps`. Still the same on the crate's `main` branch today. 038 needs a sturdier fix: report it upstream, or have `src-tauri/build.rs` create the folder.
- **Finding the dylibs at run time.** The binary links them as `@rpath/...` with no rpath set, and `/usr/bin/time` drops `DYLD_LIBRARY_PATH` (macOS strips `DYLD_*` for system binaries). For the spike: `install_name_tool -add_rpath <lib dir>` then `codesign -f -s -`. In the app they belong in `Mneme.app/Contents/Frameworks/` with an rpath of `@executable_path/../Frameworks`, and are signed and notarized with the app.

Other things seen:

- The first llama.cpp load in a fresh process after a build compiled about 36 Metal libraries (one to four seconds each in the log) before loading; the second run's model load took 1.0 s against 3.8 s. Same kind of first-load cost as Whisper's (issue 030).
- `peak memory footprint` read 2.15 GB with the 7.4 GB model loaded, because llama.cpp memory-maps the model file and those pages are not counted. Part 3 needs another measure (`vmmap --summary` or `footprint` during generation).
- `llama-cpp-2`'s tree has no network-capable crate. `scripts/audit-local-only.sh` passes (the spike is outside the workspace).

### Maintenance check: `llama-cpp-2`

Checked on 2026-11-25 against crates.io and the GitHub API.

| Question | Finding |
| --- | --- |
| Where it lives | `github.com/utilityai/llama-cpp-rs`, Apache-2.0 (the crates are `MIT OR Apache-2.0`). Not archived. 678 stars, 272 forks. |
| Releases | Frequent: 8 releases from 2026-08-05 to 2026-11-03 (0.1.154 to 0.1.161), every one to four weeks. Latest on crates.io: 0.1.161, 2026-11-03. |
| llama.cpp it tracks | 0.1.161 vendors libllama 0.6.0 with ggml 0.26.0. `main` has since moved to llama.cpp's 0.9.0 (commit of 2026-11-11), not yet released. Upstream llama.cpp's latest build is b12728 (2026-11-25). It keeps up, a few weeks behind. |
| Who | Founded by MarcusDunn (892 commits); most recent work by madsmtm (last push 2026-11-19), plus dependabot and a release bot. More than one active maintainer, unlike whisper-rs. |
| Open issues | 69. macOS/Metal ones that touch us: **#484** "Runtime exception when using along whisper-rs" (open since 2024; the maintainer calls the ggml symbol clash a known issue they cannot fix, and users report it working only when the two ggml versions happen to match), which is exactly 1a above; **#1180** asks for `llama_set_abort_callback`, so a decode under way cannot be interrupted yet. Cancel within a second therefore means feeding the prompt in batches (for example 512 tokens) and checking between batches. |
| The crate's own warning | Its README says it is "not safe": the llama.cpp API can be misused into undefined behavior. Keep all of it inside one file of `mneme-llm`, as with `whisper.rs`. |

Verdict: fit to depend on, pinned exactly (`=0.1.161`), with `dynamic-link` on and default features off.

### What this changes in PRD 07 (proposed, not yet edited)

- **Bundled engine:** "How the bundled engine is linked" is decided: in process, llama.cpp as dylibs beside the statically linked whisper.cpp. The "Spike first" list can say so and keep the sidecar as the fallback.
- **New requirement for 038:** a test that runs Whisper and the notes model in one process, so a change that turns static linking back on fails a test instead of crashing users. A clean build is no proof: 1a builds.
- **Bundling and signing:** six dylibs (about 16 MB) go in `Contents/Frameworks/`, signed and notarized with the app. That touches the release scripts and the Tauri bundle config (`bundle.macOS.frameworks`); 038 should list them in Owns, or a release follow-up issue should.
- **Cancel:** "cancel can stop it within a second" holds only between decode batches until the binding exposes the abort callback (#1180). The prompt is fed in batches.
- **Risks table:** "Two copies of ggml" becomes "solved by dynamic linking; a static build links but crashes, so it is guarded by a test".

**Decided by Francesco on 2026-11-25:** separate copies (1b) for now. One shared ggml was weighed and set aside. whisper.cpp v1.9.6 and llama.cpp's latest build both use ggml 1.0.0, and whisper.cpp has `WHISPER_USE_SYSTEM_GGML`, but neither binding supports sharing, so it would mean our own Whisper bindings; it would also tie every llama.cpp upgrade to whisper.cpp's. Revisit it if whisper-rs is replaced (the fallback named in issue 005).

### Part 2: models (started 2026-11-25)

**Candidates.** Licenses and files were read from Hugging Face's API on 2026-11-25; sizes and SHA-256 are the repositories' own LFS values, not measured. All of them are ungated. GGUF builds come from the model maker's own repository or llama.cpp's `ggml-org` where one exists; otherwise from `unsloth`, which is a third party.

| Tier | Model | License | Released | GGUF source | File | Size | SHA-256 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Small | Ministral 3 3B Instruct 2512 | Apache-2.0 | 2025-10 | `mistralai/Ministral-3-3B-Instruct-2512-GGUF` (maker) | `Ministral-3-3B-Instruct-2512-Q4_K_M.gguf` | 2.15 GB | `9ed150d4367e68df0ac8e1540f6ddc65b42d0ee26378329d1ecbca60f93fc5f8` |
| Small | Granite 4.2 3B | Apache-2.0 | 2026-08 | `ibm-granite/granite-4.2-3b-GGUF` (maker) | `granite-4.2-3b-Q4_K_M.gguf` | 2.24 GB | `e0406663965846ae22a403456eb826ccce5f450840491f71952f18a7cb78e7d5` |
| Small | Qwen3.5 4B | Apache-2.0 | 2026-02 | `ggml-org/Qwen3.5-4B-GGUF` | `Qwen3.5-4B-Q4_K_M.gguf` | 3.03 GB | `217002fa8008ef4fc6d548353a3aebef055a96e6ff8e0e2c0953ef8254a89c14` |
| Standard | Ministral 3 8B Instruct 2512 | Apache-2.0 | 2025-10 | `mistralai/Ministral-3-8B-Instruct-2512-GGUF` (maker) | `Ministral-3-8B-Instruct-2512-Q4_K_M.gguf` | 5.20 GB | `33e7a72cf5e6e2cfc2f2847075acc013d68bba023e35310cef86b5cf8fdca761` |
| Standard | Granite 4.2 8B | Apache-2.0 | 2026-08 | `ibm-granite/granite-4.2-8b-GGUF` (maker) | `granite-4.2-8b-Q4_K_M.gguf` | 5.35 GB | `16a9369d0805f80b7377d25d87f937a90c05dc04ad79173a52001e42c9aab311` |
| Standard | Qwen3.5 9B | Apache-2.0 | 2026-02 | `unsloth/Qwen3.5-9B-GGUF` (third party; no maker or ggml-org build) | `Qwen3.5-9B-Q4_K_M.gguf` | 5.68 GB | `03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8` |
| Large | Ministral 3 14B Instruct 2512 | Apache-2.0 | 2025-10 | `mistralai/Ministral-3-14B-Instruct-2512-GGUF` (maker) | `Ministral-3-14B-Instruct-2512-Q4_K_M.gguf` | 8.24 GB | `824e0f3373e69b84f2cae46fdcb9bd1ebc6ab3bfc7acc125d818b7b8178cc613` |
| Large | Gemma 4 12B it | Apache-2.0 | 2026-05 | `ggml-org/gemma-4-12B-it-GGUF` | `gemma-4-12B-it-Q4_0.gguf` | 7.22 GB | `3712b9bd32cae83a22f67ee7a4466d8d7a4f21646ac8a07d19bf9418e8767a70` |

Set aside: Phi-4 mini and Phi-4 (MIT, but from 2024–25, and Phi-4 mini has only third-party GGUF builds), Qwen3 14B (replaced by Qwen3.5), Gemma 4 E4B (4.59 GB at Q4_0, too large for the small tier), and the MoE models (Gemma 4 26B-A4B, Qwen3.6 35B-A3B, gpt-oss-20b), whose files are 12 GB or more.

**Already on this Mac** (in LM Studio, as MLX 4-bit, so usable through LM Studio's server for judging quality but not in Mneme's engine): Qwen3.5 4B, Qwen3.5 9B, Gemma 4 12B, Gemma 4 26B-A4B.

**Real meetings available:** four, of 17, 18, 32 and 36 minutes. None is an hour long, so part 3's one- and two-hour runs will join real transcripts end to end (fine for speed and memory, not for quality). Whether these were real calls with headphones, so that Me and Them are labeled right, is not known.

**Scope narrowed (Francesco, 2026-11-25):** this version ships one small-tier model; the standard and large rows above stay as notes for the later feature. The three small candidates were downloaded into `spikes/037-llm/models/` (gitignored); all three SHA-256 values matched.

**How they were run.** `spikes/037-llm/src/bin/enhance.rs` loads a GGUF with `llama-cpp-2` 0.1.161 on Metal, fills `spikes/037-llm/prompts/v0.md` with a meeting's title, date, notes and transcript (no note times yet), applies the model's chat template, feeds the prompt in 512-token batches and generates greedily, up to 2,048 new tokens. Same prompt for all three. Output went to `spikes/037-llm/out/` (gitignored: it holds meeting content). Two real meetings: an 18-minute one (6,200–7,200 prompt tokens depending on the tokenizer) and a 36-minute one (14,900–16,900). Both have almost no typed notes, so this compares notes written from the transcript alone, not how well a model keeps the user's outline. A check for speaker bleed (the same words as Me and Them within five seconds) found none in either meeting, and the content reads the right way round.

| Model | 18 min: total time | 36 min: total time (prompt / generation) | Followed the format | Facts |
| --- | --- | --- | --- | --- |
| Ministral 3 3B | 25 s | 52 s (41 s at 403 tok/s / 11 s at 35 tok/s) | Yes | 18 min: accurate, thinner, one time span rounded down. 36 min: **mixed up the speakers**, crediting the other person with the user's own news; action items garbled (one person told to keep themselves informed). |
| Granite 4.2 3B | 55 s | 90 s | **No** | Copied the transcript back out until the token limit, on both meetings and with and without an empty thinking block. The formatted prompt was checked and is correct (`<\|im_start\|>assistant` follows the user turn). Out. |
| Qwen3.5 4B | 39 s | 63 s (35 s at 480 tok/s / 26 s at 35 tok/s) | Mostly | The richest notes, speakers right on both. Every number and name checked against the transcript was there (prices, counts, people, places, dates). Errors: misattributed one aside (a guess by Them about the user's past became a fact about Them); read a garbled phrase as something specific; turned "two weeks away from" into "two weeks into"; listed plans as action items on the 18-minute meeting; on the 36-minute one, left out the Decisions and Action items sections and echoed the prompt's "My notes / Transcript" headings. |

First-round pick was Qwen3.5 4B, with Ministral 3 3B as the runner-up (a speaker mix-up is the worst kind of error for meeting notes).

**Second round: Qwen3.5 4B against Gemma 4 E4B on all four meetings** (asked for by Francesco; size and performance matter). Gemma 4 E4B: `ggml-org/gemma-4-E4B-it-GGUF`, `gemma-4-E4B-it-Q4_0.gguf`, 4.59 GB, Apache-2.0, SHA-256 `a555b900214b477d8880e7832e0b8925e139b0159640036b09fe472b6f2097f2` (matched). Same prompt, context 24,576 tokens, the model read into memory instead of mapped (`SPIKE_NO_MMAP=1`), so the peak footprint from `/usr/bin/time -l` counts the weights. Script: `spikes/037-llm/run-compare.sh`.

Meetings are named here by length only: A (18 min), B (36 min), C (32 min), D (17 min); the first round used A and B. The bleed check run on C and D found that **meeting D has heavy speaker bleed**: 112 pairs of near-identical lines labeled Me and Them within five seconds, about a third of its long lines. C has none. So three meetings are clean and D shows what happens without headphones. (The details of what each model got right and wrong in each meeting are kept out of the repo, which is public, in `spikes/037-llm/out/`.)

| | Qwen3.5 4B | Gemma 4 E4B |
| --- | --- | --- |
| File | 3.03 GB | 4.59 GB |
| Peak memory, all four meetings | **4.83–4.86 GB** | 7.76–7.80 GB |
| A, 18 min (7.2k tokens) | 38 s | 40 s |
| C, 32 min (13.6–13.8k) | 46 s | 64 s |
| B, 36 min (16.9–17.2k) | 61 s | 73 s |
| D, 17 min with bleed (12.0–12.2k) | 81 s, **failed**: copied the transcript out to the 2,048-token limit | 58 s, good notes |
| Prompt reading | 480–580 tok/s | 350–440 tok/s |
| Writing | 34–38 tok/s | 32–36 tok/s |
| Speakers right on clean meetings | 3 of 3 | 2 of 3: on A it calls the user "the other person" and credits the user's own news to them |
| Other errors found | A: one aside misattributed, a garbled phrase misread, plans listed as action items. B: a time relation turned around; Decisions and Action items sections missing. C: one claim about a company that the transcript did not make. | C: two different periods of work merged into one claim, and the detail the transcript gave left out. D: put transcript lines under "My notes" as if typed by the user; carried garbled words through. |
| Runs in llama.cpp as pinned | Yes | Only with a hand-built prompt: llama.cpp's built-in template matching does not know Gemma 4's turn format (`<\|turn>user … <turn\|>`) and returns an error |

**Recommendation: Qwen3.5 4B.** On the three clean meetings it is the more accurate of the two, the only one with the speakers right every time, 20–35% faster on the longer ones, and it needs 3 GB less memory. That decides it for Macs with 8 or 16 GB, where Gemma's 7.8 GB plus Whisper's warm model would not fit comfortably. Its one hard failure was the meeting with bleed, which is an audio problem that headphones prevent (v1 already recommends them). 040 should handle that case anyway: drop a line that repeats the other speaker's line within a few seconds before building the prompt, and treat output that copies transcript lines as a failed run instead of saving it. Gemma 4 E4B is the fallback if part 4's prompt work cannot make Qwen reliable.

**Decided by Francesco on 2026-11-25: Qwen3.5 4B** is the small-tier model in Mneme's list: `ggml-org/Qwen3.5-4B-GGUF`, file `Qwen3.5-4B-Q4_K_M.gguf`, 3,032,091,584 bytes, SHA-256 `217002fa8008ef4fc6d548353a3aebef055a96e6ff8e0e2c0953ef8254a89c14`, Apache-2.0. Thinking off (empty thought block, or `enable_thinking=false` once templates are rendered with Jinja).

Memory is at a 24,576-token context; a smaller context for shorter meetings uses less. Peak memory did not change with meeting length because the context size was fixed.

**Found on the way, for 038 and 040:**

- **Tokens per meeting are about twice the PRD's estimate.** The 36-minute transcript is 16,459 tokens with Ministral's tokenizer and 16,915 with Qwen's: the `[hh:mm:ss] Me:` prefix on every line costs tokens. That puts one hour near 27,000 tokens and two hours near 55,000, against the PRD's 12,000 and 25,000. The long-meeting split and the default context size should be set from these numbers, and 040 might shorten the timestamps it sends (for example minutes only).
- **Thinking models.** Qwen3.5's template starts with a thought unless told not to. The spike appends an empty `<think>\n\n</think>` block after the assistant header; the template's own way is `enable_thinking=false`.
- **Chat templates are Jinja.** `llama-cpp-2`'s `apply_chat_template` uses llama.cpp's built-in template matching, not a Jinja engine, so it cannot pass options like `enable_thinking`. It worked for all three models here; 038 should still render the model's own template with a Jinja engine (the binding's docs point to `minijinja`) so a new model does not depend on llama.cpp recognizing its template.
- **Memory.** `peak memory footprint` read 0.7–2.8 GB, but it does not count the memory-mapped model file, so it is not the number to put in the PRD. Part 3 measures it properly.

Parts 3–4 not started.
