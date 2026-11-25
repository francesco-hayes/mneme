# 044: Prompt tuning on real meetings and fixed test transcripts

Status: todo · PRD: [07](../prds/07-enhanced-notes.md) · Lane: enhance · Depends on: 042 · Owns: the prompt file and test data in `crates/mneme-enhance/`

## Goal

Notes good enough to trust: the user's outline kept, nothing invented, decisions and action items right. Judged on real meetings, and held in place by a small fixed set of transcripts in the repo.

## Scope

1. A small set of short test meetings in `crates/mneme-enhance/tests/data/`: notes, timeline and transcript, written for the purpose (no real meeting content in the repo). Each lists what the enhanced notes must contain (an action item, a decision) and must not (a name or number not in the inputs).
2. Tune the prompt on three real meetings from this Mac (about 15 minutes, one hour, close to two hours) with the recommended model and through LM Studio. Each change bumps the prompt version.
3. Integration test: the recommended model enhances one fixed meeting and finds the expected action item. Skips cleanly when the model file is absent.

## Acceptance criteria

- [ ] Test data committed, with what each case expects.
- [ ] The integration test passes with the recommended model and skips without it.
- [ ] A short note in the Result per real meeting: time taken, what was invented or missed, what changed in the prompt.
- [ ] `cargo test -p mneme-enhance`, clippy and fmt pass.

## Manual checks

- [ ] The three real meetings, enhanced with the bundled engine and Wi-Fi off, read by Francesco for invented facts.

## Result

Not started.
