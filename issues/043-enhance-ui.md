# 043: Enhanced notes in the UI, against the mock first

Status: todo · PRD: [07](../prds/07-enhanced-notes.md), [05](../prds/05-ui.md) · Lane: ui · Depends on: — (the PRD 07 contract) · Owns: `src/` except `src/lib/api/tauri.ts`; the contract additions in `src/lib/api/types.ts`, `mock.ts`, `mockSeed.ts` and the PRD 05 contract block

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

- [ ] Component tests: button states (none, running, done, out of date, recording, another meeting running, no source); the switch appears and picks Enhanced; streaming text and Cancel; the replace prompt; the host dialog then a retry; the Home mark; each Settings source, Test filling the model name, the where-notes-go line for loopback, private and remote hosts; auto-enhance off by default.
- [ ] Mock tests for the rules above.
- [ ] Seen in the browser preview with `?mock=enhanced` in light and dark mode and at the minimum window size, with no console errors.
- [ ] `pnpm test`, `pnpm lint` and `pnpm build` pass.

## Manual checks

None here; the real-app checks are in 042.

## Result

Not started.
