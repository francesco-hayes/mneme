# 044: Prompt tuning on real meetings and fixed test transcripts

Status: in progress · PRD: [07](../prds/07-enhanced-notes.md) · Lane: enhance · Depends on: 042 · Owns: the prompt file and test data in `crates/mneme-enhance/`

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

### Prompt version 2 (2026-12-03)

Francesco read the version 1 notes of a real 32-minute meeting, A (no typed notes, Qwen3.5 4B on this Mac), and asked for "you" in place of "the speaker". Three agents then looked at it: a claim-by-claim audit against the transcript, a prompt design, and runs of Qwen3.5 4B through the real pipeline on A and a 19-minute meeting of another kind, B. Their outputs and the meetings stay on Francesco's Mac; only what was learned is here.

What version 1 got wrong on A: of 31 claims, 4 wrong, 2 garbled, 1 invented and 2 credited to the wrong person; "the speaker" throughout; the other person's advice and tools turned into the user's own facts; an order of events reversed; one flat list; Decisions "None recorded" though a decision was reported.

What the runs showed (one greedy run each, so a difference of one to three errors is within noise; changing only the meeting title moved the output a lot):

| Change | Effect |
| --- | --- |
| Write to the user as "you" | Fixed the voice in every run |
| Name the other side and say "keep who said what" | Stopped the other side's advice becoming the user's facts. Relabelling the transcript alone did not |
| Two to five topic sections in meeting order | Replaced the flat list |
| Define action items as commitments | Left only the real items; advice stopped turning into tasks |
| Define decisions, with an example | No effect: every run still wrote "None recorded" |
| Longer outline rules | The model stopped before Decisions and Action items in 3 of 11 runs, which fails the run |
| A 700-word prompt | The model followed the first rules and dropped the later ones |
| Joining each speaker's lines into turns | 33% faster and a shorter prompt, but more claims credited to the wrong person. Not adopted |

Version 2 therefore:
- Writes to the user as "you". The transcript reaches the model as `You:` and the other side's name: the meeting's folder name, or `Them` (PRD 07 changed to allow the folder's name, never its path).
- Asks to keep who said what, to write notes rather than a play-by-play, things in order, short bullets, and two to five topic sections when there are no notes, with the other side's advice under its topic.
- Defines action items as commitments: advice only if the user agreed to it.
- Keeps Decisions and Action items in the same pass, with a reminder after the transcript. If they are missing or out of order, a last, short pass writes them from the finished notes (about 3–7 s) instead of failing the run.
- Puts `- ` in front of plain lines when there were no typed notes, since the model sometimes drops the list markers.
- Stays short: the notes prompt is about 200 words longer than version 1.

Tried on the way and dropped: Decisions and Action items always from the separate pass. It made every section appear, but reading only the notes the model turned the other side's advice into 11 action items instead of 3, and Decisions stayed empty.

Version 2 with Qwen3.5 4B on this Mac (one greedy run each):

| Run | Time | Result |
| --- | --- | --- |
| A, current title | 48 s | "You" throughout; advice credited to the other side; 4 topic sections; the 3 real action items; about 2 small errors (a garbled schedule, one point credited to the wrong side) |
| A, original title | 51 s | Same voice and attribution and the same 3 action items, but one long section (the sections rule ignored) and some play-by-play; about 3 errors |
| B | 29 s | 5 topic sections, 3 action items, one of them a stretch |

What is still weak: Decisions are "None recorded." in every run of every version, even for a choice reported in the meeting; a 4B model seems not to follow that rule. And single runs vary a lot with small input changes, so a version should be judged over several meetings.

### Prompt version 3 (2026-12-03)

Francesco re-enhanced A in the app with version 2 and asked for proper Markdown bullets throughout and an overview at the top, always. Version 3:
- Adds `## Overview` under the title: two or three plain sentences on what the meeting was about and what came out of it, written to the user. The merge pass writes one for the whole meeting.
- Asks for `- ` bullets, and code makes them consistent in every run (`output::tidy_lists`): `*` and `+` markers become `- `, a plain line outside the Overview gets one, and "None recorded." is left as it is. Version 2 added bullets only when there were no typed notes.

With Qwen3.5 4B on this Mac:

| Run | Time | Result |
| --- | --- | --- |
| A, current title | 52 s | Overview of two good sentences; 4 topic sections; but an "Also discussed" section without typed notes that repeats points, and 4 action items, 2 of them advice |
| A, original title | 43 s | Overview; 5 topic sections (version 2 ignored the sections rule on this run); the 3 real action items; about 2 small errors |
| B | 27 s | Overview; 5 topic sections |

Decisions are still "None recorded." everywhere.

### Prompt version 4 (2026-12-03)

Francesco read version 3's notes of A and asked to just improve them. Its remaining slips: an "Also discussed" section without typed notes that repeated points, advice written as orders ("Calibrate expectations…"), two action items that were really advice, a mishearing of a product name, and Decisions empty. Two more real meetings were added to judge by: C (36 minutes, no typed notes) and D (17 minutes, two typed lines, heavy bleed, in a folder named after a topic). On D, version 3 called the other person by the folder's topic name ("You met with <topic>"): a folder is often a topic or a company, not the other person.

Version 4:
- Labels the other side `They` and sends the folder's name as context (`Folder: …`). The notes name the other side by the name said in the call, by the folder's name when it is a role ("your coach"), else "they".
- Writes the other side's advice as theirs, never as an order to the user.
- Takes action items only from what someone said they will do, or a suggestion the user agreed to; advice never.
- Asks to fix obvious mishearings of well-known names (the model did not, in these runs).
- In code: "Also discussed" becomes "Other points" when there were no typed notes, and a bullet of more than 40 words written as several sentences becomes one bullet per sentence. A first try added "say each thing once", after which B and C came out as one paragraph-long bullet per topic; it was dropped.

| Run | v3 | v4 |
| --- | --- | --- |
| A | The folder's name as a label; repeated "Also discussed"; 4 action items, 2 of them advice | Their role from the folder ("your …"); no orders; 2 action items, one of them merged wrongly with another |
| A, original title | 5 sections, 3 action items | 5 sections, 2 action items |
| B | Overview, 5 sections | Overview, 6 sections, no action items |
| C | 3 sections, no action items | 4 sections, no action items |
| D | The folder's topic used as the person's name | Their role, as said in the call; 2 action items |

Across all five v4 runs: no advice written as orders, no "Also discussed" without notes, every bullet one point. Still wrong: Decisions "None recorded." everywhere, the product-name mishearing kept, an occasional garbled point, and action items that move between runs.

### Still to do

- Francesco re-enhances A in the app with version 3 and reads it.
- The test meetings in `tests/data/` and the integration test (scope 1 and 3).
- A script that runs the bundled model over a list of real meetings on this Mac and saves the outputs in an ignored folder, so prompt versions can be compared over several meetings rather than one.
