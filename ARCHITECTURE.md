# Architecture

How this repository is meant to be built. Where the code differs today is listed under
"Known deviations". Change this file in the PR that changes the structure.

## What it does

For people who play music with kopuz: when one track ends, the plugin tells kopuz how to mix
into the next one on the beat. It asks the person's AudioMuse-AI server for its plan and otherwise
analyses both tracks itself; when neither works, kopuz keeps its own crossfade.

## Building blocks

| Path | Its one task |
|---|---|
| `kopuz-plugin.toml` | The manifest: what the plugin may use in kopuz and the settings kopuz shows for it. |
| `src/lib.rs` | The entry kopuz calls. Decides whose plan plays (AudioMuse-AI, this device, none) and says why a pair is not mixed. |
| `src/host.rs` | The seam to kopuz: every host call (audio excerpt, store, tempo tags, AudioMuse-AI's plan) as one trait, with the real host behind it. Holds the AudioMuse-AI client and the background HTTP under it. |
| `src/audiomuse.rs` | The AudioMuse-AI client: its requests (fade points, transition, tempo), started in the background and collected over later calls, and its answers as a plan. Knows the network only through its `Net` trait. Beside it, `src/audiomuse/bounded.rs` is the size-limited map behind its caches and `src/audiomuse/tests.rs` holds its tests with the fake network; `tests/fixtures/audiomuse-transition.json` is a real answer they read. |
| `src/analysis.rs` | Gets the beats at one end of a track: from the store if known, else from an excerpt through `beat/`, then stores them. Judges whether a result can be trusted. |
| `src/record.rs` | The analysis of one track end (`EndBeats`) and its stored binary form with a format version. |
| `src/key.rs` | The musical key of an excerpt and whether two keys mix. |
| `src/style.rs` | The settings, read once into typed values with the manifest's defaults. |
| `src/plan.rs` | The transition plan: speeds, volumes and band curves that put each bar of the ending track on a bar of the next. |
| `src/phrase.rs` | Where in the outro the mix starts and how many bars it lasts, from each bar's loudness. |
| `src/grid.rs` | Straightens a bar grid that keeps one tempo, so small timing scatter is not played as speed changes. |
| `beat/` | Its own crate: tempo, beats, downbeats and pitch classes of a mono sound excerpt. Pure signal processing. |
| `examples/measure/` | Stands where `lib.rs` stands: runs `analysis.rs` on audio files and prints what it finds and whether it would mix. Not part of the plugin. |
| `scripts/`, `tools/` | Release helpers and the structure check. Not part of the plugin. |

## Layers

```text
              kopuz asks: transition(A, B)
                         |
 entry        src/lib.rs
                 |                    |
 steps        analysis.rs          plan.rs
                 |                    |
 helpers         |                 phrase.rs   grid.rs
                 |                    |
 data         record.rs -> key.rs  style.rs     (read by the tiers above)
 ------------------------------------------------------------------
 edges        host.rs -> kopuz                  beat/  (own crate)
              called by lib.rs and              called by analysis.rs
              analysis.rs only                  and key.rs only
                 |
              audiomuse.rs
              called by host.rs only
```

- A block calls only blocks below it, never sideways into another step and never upwards.
  Data blocks may use each other: a stored record holds a key from `key.rs`.
  `analysis.rs` and `plan.rs` do not know each other; `lib.rs` hands the one's result to the
  other.
- Every host call goes through the trait in `host.rs`. Only `lib.rs` and `analysis.rs` hold
  a host; they take it as a parameter, so tests run them natively against a fake.
- `audiomuse.rs` is used by `host.rs` only. It reaches the network through its own `Net`
  trait, which `host.rs` implements with kopuz's background HTTP, so tests run it natively
  against a fake. It never sees the settings: `host.rs` hands it the address and token.
- `plan.rs`, `phrase.rs`, `grid.rs`, `key.rs`, `record.rs` and `style.rs` are pure: values
  in, values out, no host, no clock, no state.
- The SDK's data types (the plan, the settings) may be used anywhere in `src/`. Logging
  (`info!`, `warn!`) is the one host call allowed outside `host.rs`; native builds drop it.
- `beat/` has no dependencies and no I/O and knows nothing of kopuz, the plugin or its
  settings. It never imports from `src/`.
- kopuz holds only abstract mechanics (decode an excerpt, keep bytes, play curves).
  Anything about mixing is decided here, never proposed as host logic.
- The plugin keeps no state between calls except its settings, read once when kopuz opens
  it, what it writes to the host's store, and the AudioMuse-AI requests running for the pair
  asked last (`audiomuse.rs`), which kopuz keeps while the instance lives. A call never waits
  for them: it starts one, or collects what has come in.

## Where new things go

| Change | Touch |
|---|---|
| A new setting | `kopuz-plugin.toml` (field), `src/style.rs` (typed value, default), the block that reads it, the settings table in `README.md` |
| How the mix sounds (fades, bass swap, filter, mids) | `src/plan.rs` |
| Where the mix starts or how long it lasts | `src/phrase.rs`; the lengths to pick from in `src/style.rs`, which also set how many bars `src/analysis.rs` keeps |
| Which tracks are mixed at all (trust, key rule, AudioMuse-AI or local) | `src/lib.rs`; the trust thresholds in `src/analysis.rs`, and `beat::CONFIDENT` for a track without a tempo tag |
| Better tempo, beat or downbeat detection | `beat/` only |
| Key detection or which keys go together | `src/key.rs` |
| Store more per track | `src/record.rs` (raise the format version; the store key follows it) |
| Another AudioMuse-AI request, or reading its answers differently | `src/audiomuse.rs` (and the fake in `src/audiomuse/tests.rs`) |
| Use another host API | `src/host.rs` (trait, real host), the fakes in the tests of `src/lib.rs` and `src/analysis.rs`, the permission in `kopuz-plugin.toml` and its reason under "Permissions" in `README.md` |
| Handle unsteady grids differently | `src/grid.rs` |

## Known deviations

None.
