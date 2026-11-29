# Changelog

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
