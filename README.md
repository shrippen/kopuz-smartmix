# Smart mix

A [kopuz](https://kopuz.moe) plugin that mixes into the next track on the
beat, the way a DJ would: tempos eased together, bars lined up, the bass
handed over, the outgoing track filtered out.

- With the address of an [AudioMuse-AI](https://github.com/NeptuneHub/AudioMuse-AI)
  server and both songs known to it, its plan plays.
- Otherwise the plugin analyses the tracks on this device: tempo, beats,
  downbeats, phrases and key. That downloads whole tracks and costs battery,
  so on a phone it starts with AudioMuse-AI only.
- Tracks without a steady beat (classical, jazz, choirs) keep kopuz's own
  crossfade.
- Bars of three beats (3/4, waltzes) and other odd bars are recognised and
  crossfade too, even two waltzes in a row: which beat is the first is told by
  kick against snare on even and odd beats, and in 3/4 the two trade places
  every bar. 6/8 with two main beats to a bar is mixed on those.
- An album played in order is never mixed: where a track is followed by the
  next number of the same disc, kopuz plays on without a fade and does not ask
  the plugin ([`continues_album`][album]). Shuffled tracks of one album are
  mixed like any others.

[album]: https://github.com/Kopuz-org/kopuz/blob/8ba8b411390a86fb84c1de77ad6a3d69ca0240fc/daemon/core/src/session/smart_fade.rs#L19-L33

## Install

In kopuz, open **Settings → Plugins**, find **Smart mix** and install it.
Then turn it on under **Settings → Connectivity**.

It needs kopuz 1.1.0 or newer, the first release with the plugin interfaces it
uses (`audio`, `storage`, background `http`, `transition-answer`).

## Settings

| Setting | What it does |
|---|---|
| AudioMuse-AI address, AudioMuse-AI token | The server to ask; empty asks none, so Auto and This device analyse here and AudioMuse-AI mixes nothing |
| Analysis | Auto, AudioMuse-AI only, or this device only |
| Mix length | Auto (the next track's intro, up to 16 bars) or 4, 8, 16, 32 bars. A fixed length that does not fit crossfades; 32 bars need about 75 BPM or more |
| Start at the outro | Begin where the outro starts, ending with the next intro |
| Filter sweep | Thin out the playing track as the next comes in |
| Mid cut, Mid cut on | Lower one track's mids so voices do not clash |
| Hand over the highs | Fade the playing track's cymbals after the bass swap |
| Keys | Mix any keys, or only matching ones; clashing ones crossfade |
| Remembered tracks | How many analyses are kept |

AudioMuse-AI plans its mixes by its own rules and is not told these settings.
Of those that shape a mix, only **Keys** holds for its plans; Mix length, Start
at the outro, Filter sweep, Mid cut, Mid cut on and Hand over the highs apply
to mixes planned on this device.

## Permissions

`library = "read"` (tempo tags), `audio = "read"` (excerpts of the tracks to
analyse), `storage = "own"` (analyses, so each track is analysed once),
`network = ["$server"]` (the AudioMuse-AI address; nothing else is reached).

## Build

```sh
cargo test --workspace
cargo build --release --target wasm32-wasip2
```

`beat/` is the analysis (tempo, beats, downbeats, pitch classes), plain Rust
without dependencies; the plugin around it is `src/`. More in
[ARCHITECTURE.md](ARCHITECTURE.md).

To build against a kopuz checkout that is not released yet, point the SDK at
it in `.cargo/config.toml` (not committed):

```toml
[patch."https://github.com/Kopuz-org/kopuz"]
kopuz-plugin-sdk = { path = "../kopuz/daemon/plugins/sdk" }
```

## Measure your own music

See what the plugin hears in your files, and whether it would mix them:

```sh
# a folder, searched with its subfolders
cargo run --release --example measure -- ~/Music/Album
# a list: .m3u or .txt, one path per line, relative to the list, # for comments
cargo run --release --example measure -- set.m3u
```

Each track gets a row for its start and one for its end:

| Column | Meaning |
|---|---|
| BPM, Tag BPM | Tempo heard; tempo in the file's tag |
| Tempo conf, Bar conf | 0 to 1: how sure the tempo and the bar's first beat are |
| Downbeat | First one at the start, last one at the end (m:ss.ss) |
| Result | `mixed`, or why not. Says nothing about the pair: tempo limits and keys can still crossfade |

Opus files are not decoded.

## License

[EUPL-1.2](LICENSE), like kopuz.
