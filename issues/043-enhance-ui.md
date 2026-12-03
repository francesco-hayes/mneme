# 043: Enhanced notes in the UI, against the mock first

Status: done · PRD: [07](../prds/07-enhanced-notes.md), [05](../prds/05-ui.md) · Lane: ui · Depends on: — (the PRD 07 contract) · Owns: `src/` except `src/lib/api/tauri.ts`; the contract additions in `src/lib/api/types.ts`, `mock.ts`, `mockSeed.ts` and the PRD 05 contract block

## Goal

Every enhanced-notes screen change, built and tested in the browser against the mock before the backend exists.

## Scope

1. **Contract.** Add PRD 07's types and methods to `types.ts` and the PRD 05 block. The mock implements all of it: streams canned text over a few seconds, refuses while recording, cancels on `startMeeting`, refuses an unapproved host with `needsHostApproval`, keeps enhanced text per meeting, and goes out of date when notes are saved. A `?mock=enhanced` scenario seeds an enhanced meeting, an out-of-date one and a server source.
2. **Meeting, after.** Enhance notes button beside Transcript (Re-enhance after the first run, "Out of date" beside it when it applies). With no source set up, pressing it explains that a notes model is needed and opens that Settings section. Disabled with the reason while recording or while another meeting enhances.
3. **My notes / Enhanced switch** above the editor, shown once enhanced notes exist or are being written; Enhanced opens when it exists. Enhanced text in the same CodeMirror editor, autosaving through `saveEnhancedNotes`. Where it ran shown under the text.
4. **While it runs:** text streams into the Enhanced view, a progress line ("Enhancing… 1:12", with the section count when split) and Cancel. My notes stay editable.
5. **Ask before replacing** edited enhanced notes; **host dialog** naming the host the first time a meeting would go to it.
6. **Home:** a small mark on meetings with enhanced notes.
7. **Settings, Notes model:** the three sources as a choice. Mneme's list with its one model's size, license and a too-large warning, download and delete (the existing model row and progress). Model file with the picked path and a "Model file not found" state. Server with base URL, model name, context size (with the note that some servers, Ollama by default, cut long prompts silently), optional API key and Test. At the bottom, the "where notes go" line, the note that LM Studio or Ollama may keep a model loaded during meetings, and "Enhance notes automatically after each meeting", off by default.
8. **Errors** in the existing inline style, naming the cause.

## Acceptance criteria

- [x] Component tests: button states (none, running, done, out of date, recording, another meeting running, no source); the switch appears and picks Enhanced; streaming text and Cancel; the replace prompt; the host dialog then a retry; the Home mark; each Settings source, Test filling the model name, the where-notes-go line for loopback, private and remote hosts; auto-enhance off by default.
- [x] Mock tests for the rules above.
- [x] Seen in the browser preview with `?mock=enhanced` in light and dark mode and at the minimum window size, with no console errors.
- [x] `pnpm test`, `pnpm lint` and `pnpm build` pass (lint: see Verification for one file outside this lane).

## Manual checks

None here; the real-app checks are in 042.

## Result

Built 2026-12-02 from `a8affd2` (`feature/037-enhanced-notes`), on a worktree branch, against the mock only.

### What was built

- **Contract** (`src/lib/api/types.ts` and the PRD 05 block, kept identical): PRD 07's types and methods, `hasEnhanced` on `MeetingSummary`, `enhanced` on `Meeting`, `notesSource`, `autoEnhance` and `approvedHosts` on `Settings`. Three additions the screens needed, noted here as the contract rule asks and spelled out under the PRD 05 block:
  - `getEnhancedNotes` returns `EnhancedNotes` (`text`, `source`, `model`, `ranOn`, `generatedAt`, `edited`) instead of a string, so the view can say where the notes were made.
  - `getModelFile(path)`: the saved model file's details again, or null for "Model file not found".
  - `enhanceMeeting` also rejects with the code `needsReplaceConfirm` when the enhanced notes were edited and `replaceEdited` was not passed (PRD 07 only named `needsHostApproval`).
  - Also written down there: `enhanceMeeting` resolves once the run starts; `running` is sent about once a second (a window opened mid-run learns of it from the next tick); a run ends with `done`, `error` (with the reason, including "cancelled because a meeting started"), or after `cancelEnhance` the status from before; a notes save that makes the result out of date sends an `outOfDate` state.
- **Mock** (`mock.ts`, `mockSeed.ts`): all of the above. Canned, invented text streamed in 20 parts over four seconds (`enhance` option), sections for a meeting with over 100 transcript lines, refusals (recording or starting, another run, no source, list model not downloaded, model file missing, no notes and no transcript, `needsHostApproval` for a non-loopback host not in `approvedHosts`, `needsReplaceConfirm`), cancel on `startMeeting` and `mock.startFromOutside`, `cancelEnhance`, enhanced text per meeting with `edited`, out of date when the notes change, the title taken from the suggestion for a meeting still on its default title. Mneme's list holds Qwen3.5 4B (3,032,091,584 bytes and Apache-2.0 from issue 037; the id `qwen3.5-4b` is the mock's own until 038), downloaded and deleted through the existing download calls and progress event; `tooLarge` is an option. `chooseModelFile`, `getModelFile`, `testNotesServer` (HTTPS rule), `setNotesServerKey` (kept out of the settings; `hasApiKey` follows), `approveHost`, and `updateSettings` checks for a server source. Controls: `failNextEnhance`, `setNextModelFile`, `removeModelFile`, `notesServerKey`. `?mock=enhanced`: the standup enhanced on this Mac, planning enhanced through a server, edited and out of date, and `http://studio.local:1234/v1` as the source, not approved yet.
- **Shared rules** (`src/lib/notesSource.ts`): host kind (loopback, private, remote), the HTTPS rule, the host that needs approving (`URL.host`, so with the port), the where-notes-go line and the where-it-ran line. Used by the screens and the mock.
- **State** (`src/state/enhance.ts`, `EnhanceProvider.tsx`): the one subscription to `onEnhanceState` and `onEnhanceText`, above the screens; the run in progress app-wide, and per meeting the last known status, error, streamed text and finished-run count.
- **Meeting, after** (`MeetingScreen.tsx`, `src/screens/meeting/`): `EnhanceButton` beside Transcript (Enhance notes / Re-enhance / Enhancing…, "Out of date", "Not while recording", "Enhancing another meeting", the full reason on hover). `useEnhanceAction` and `EnhanceQuestions`: no source → a dialog that opens Settings at Notes model; the host dialog naming the host, then the retry; the replace dialog. `NotesSwitch` (My notes / Enhanced, read as tabs; both editors stay mounted, one hidden). `EnhancedNotesView`: progress line ("Enhancing… 0:12 · Section 2 of 3") with Cancel over a read-only editor that the text streams into; afterwards the same CodeMirror editor, autosaved through `saveEnhancedNotes` (`enhancedAutosave.ts`, edits saved before a new run and the autosave dropped so old text is never saved over new), and "Enhanced on this Mac with …" / "Enhanced by host with …" under it. Refusals and failed runs show inline ("Could not enhance the notes: …", "Enhancing stopped: …" with Retry). A suggested title reaches the title field (`announceTitle`). `NotesEditor` gained `readOnly` and `text`, and its `data-notes-editor` attribute carries the label.
- **Home**: "Enhanced" with a small sparkle in the row's detail line.
- **Settings** (`settings/NotesModelSection.tsx`): the three sources as radio buttons (nothing chosen until one is). Mneme's list saves at once and shows the model in the existing `ModelRow` (size, license, download progress, Delete with a confirmation, the too-large warning). Model file: Choose File…, then name, path, size and context; "Model file not found: path" for a saved file that moved. Server: address, model with Test (fills the name and lists what the server has), context size with the Ollama note, optional API key (Keychain; Remove Key), Use This Server. At the bottom the where-notes-go line, the LM Studio / Ollama memory note for a server on this Mac, and "Enhance notes automatically after each meeting", off by default. Navigation's settings route takes `section: "notes-model"` to scroll there and explain.
- **Narrow windows**: below 900 px the Enhance button is its icon (its words for screen readers and the tooltip; out of date tints the icon), and below 760 px the Transcript button drops its line count, so the title keeps some room at the 640 × 480 minimum.
- `src/lib/api/tauri.ts`: `tsc` cannot pass with a new `Api` member missing, so it got the narrowest stubs: the commands reject with "Enhanced notes are not available in this build yet.", `listNotesModels` gives `[]`, `getEnhancedNotes` gives null, the two subscriptions never fire. Issue 042 replaces them. The UI treats a meeting or settings without the new fields as "none" / no source.

### Verification

| Command | Outcome |
| --- | --- |
| `pnpm test` | 486 pass, 28 files. New: `mock.enhance.test.ts` (22), `MeetingEnhance.test.tsx` (18), `NotesModelSection.test.tsx` (13), `notesSource.test.ts` (4), a navigation test and a Tauri placeholder test. Existing tests updated for the new fields (settings equality, the Tauri method count, two radio queries scoped to the Whisper picker). |
| `pnpm build` | Clean. |
| `eslint .` | Clean. |
| `prettier --check .` | Everything in this change is formatted. It fails on `spikes/037-llm/prompts/v0.md`, which fails the same way at `a8affd2` and belongs to the spike lane, so it was left alone. |

Seen in the browser preview (Vite on a spare port, `?mock=enhanced`): Home's marks, the standup's Enhanced side with the where-it-ran line, Re-enhance → the studio.local:1234 dialog → Send → text streaming with "Enhancing… 0:01" and Cancel; Settings' Notes model with the server fields, Mneme's list with the model row, and the where-notes-go line; planning's out-of-date icon and an inline refusal. Light and dark, at 1280 wide and at 640 × 480 (where the top bar was too tight at first, fixed as above). No console errors.

### Not verified

- Anything against the real backend: 042 builds it, and the real-app checks are there.
- The window's real look in WKWebView (the preview is Chromium), including the native radio buttons and the `datalist` of server models.
- A window reloaded during a run shows the run only from the next `running` tick; there is no call to ask for the current run.

### Follow-ups

- 042: implement the contract as written under the PRD 05 block, or correct the mock and that text where it differs; replace the `tauri.ts` placeholders. Consider a `getEnhanceState()` so a reloaded window knows about a run at once.
- PRD 07's API block still shows `getEnhancedNotes` returning a string and lacks `getModelFile` and `needsReplaceConfirm`; it is not in this lane, so it was not edited.
- 038: the notes model's real catalog id (the mock uses `qwen3.5-4b`).
- The mock section of `CONTRIBUTING.md` could list `?mock=enhanced` and the new mock controls (not in this lane).
