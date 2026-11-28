# Review guide

Every PR is reviewed before it is merged (skill `pr-review`): by a new Claude agent of the
type `reviewer`, or `reviewer-leicht` for short text changes, and PR-Agent on `/review`.
The reviewer gets the PR's intent, its diff, the repository and this file. The owner does
not read code; this review is the second reader.

## What failure looks like here

- **The mix sounds wrong:** kick on snare (wrong downbeat parity), beat 1 on beat 3, a
  tempo halved or doubled, a mix that starts mid-phrase, or a plan where none should be
  (no steady beat, one album, clashing keys with "Matching only").
- **The plan is refused:** curves of one deck of different lengths, more than 8192
  samples, a negative time, a step of 0. kopuz then crossfades and logs it.
- **It is too slow:** a call that runs past kopuz's 7 s limit, or analysis repeated for a
  track that is stored.
- **It breaks the stored analyses:** a change to `record.rs` that reads old records wrong.
- **It asks for more:** a new permission in `kopuz-plugin.toml` without saying why.

## What to check in particular

- A bug fix comes with a test that failed before it.
- Settings: short options, one plain sentence of help, the phone default kept.
- Nothing here that kopuz should hold instead, and nothing in kopuz that this plugin should.

## Skip

- `RULES.md` and `tools/structure-check.py` (synced copies).

## How to report

- Every finding names file and line and what goes wrong. No guess without evidence.
- Each finding gets one label: **Wichtig** (one of the failures above, or a broken rule),
  **Kleinigkeit** (worth fixing, does not block) or **Bestand** (was there before).
