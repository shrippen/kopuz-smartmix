# Changelog

## Unreleased

### New

- Mix length 32 bars, for techno and house with long intros and outros. It
  analyses twice as much of each track, so tracks are analysed once more.

### Improved

- Songs in 3/4 are told from 4/4 also with a snare or a kick on every beat,
  and crossfade. The log says why a song is not mixed.
- Every track is analysed once more, as stored analyses do not know this yet.
- The settings say which of them only shape mixes planned on this device.

### Fixed

- "Keys: Matching only" now also holds for mixes AudioMuse-AI plans: where
  the keys it measured clash, the tracks crossfade. A song whose key it does
  not know is mixed.
- On slow devices, a mix planned on the device could be dropped without a
  word: both tracks were analysed in one go, and kopuz stops that after 7 s.
  Each track now gets its own go.
- Songs around 70 BPM could crash the plugin while it analysed them, each
  time anew.

### Note

- Builds against kopuz's master of 2026-12-22. It loads in the same kopuz
  versions as 0.1.1, that is 1.1.0 and newer.

## 0.1.1 — 2026-11-29

Builds against kopuz's master now that the plugin APIs it uses are
merged there. Nothing changes in use.

### Note

- Needs a kopuz nightly from 2026-11-30 on.
- Internal clean-up from the code audit. Stored analyses stay valid.

[Compare v0.1.0...v0.1.1](https://github.com/shrippen/kopuz-smartmix/compare/v0.1.0...v0.1.1)

## 0.1.0 — 2026-11-29

First release as a community plugin. It grew in kopuz as Beat mix.

### New

- Mixes into the next track on the beat, as AudioMuse-AI plans it or from
  its own analysis on this device.
- Mix length: auto (the next track's intro) or 4, 8 or 16 bars, with filter
  sweep, mid cut, high swap and an optional key rule.
- Phones start with AudioMuse-AI, so they download no whole tracks to
  analyse.
- Asks AudioMuse-AI itself, with an address and token set in the plugin.

### Note

- Needs a kopuz build with audio access, a plugin store and background HTTP
  for plugins; they are on their way into kopuz.
