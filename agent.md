# Working rules for this repository

The rules for all shrippen repositories are in `RULES.md` (writing, code, commits, bug
fixes, repository). It is a synced copy from the rules repository; do not edit it here.
This file holds only what is particular to this repository.

## Smart mix – project knowledge

A kopuz community plugin (WASM component, `wasm32-wasip2`) that plans the transition into
the next track. kopuz asks it through the `transition` export; the plugin answers a plan
(deck curves sampled every `step`) and may ask to be asked again.

- `src/` – the plugin: `lib.rs` (AudioMuse-AI first, else the local plan), `host.rs` (the
  host calls behind a trait, so the logic runs natively against a fake), `analysis.rs`
  (excerpts → stored beats), `grid.rs`, `phrase.rs`, `plan.rs`, `style.rs` (settings),
  `key.rs`, `record.rs` (the stored analysis, format `v1`).
- `beat/` – tempo, beats, downbeats and pitch classes of a mono PCM excerpt. No
  dependencies, no I/O; the plugin is its only user.
- `kopuz-plugin.toml` – the manifest. Field labels and help follow kopuz's own settings:
  short options, one plain sentence. Permissions here must match the index entry.

## Depends on kopuz

- `kopuz-plugin-sdk` comes from `Kopuz-org/kopuz` by Git. The host APIs it uses (`audio`,
  `storage`, `audiomuse`, `library.tempos`, `transition-answer`, `default-phone`,
  `audio-if`) are proposed upstream; until they are merged the build needs the local patch
  in `.cargo/config.toml` (README) and CI fails at the SDK.
- Commit `Cargo.lock` once the SDK resolves from Git.
- kopuz holds only abstract host mechanics; anything about mixing belongs here.

## Checks

`pipx run tools/structure-check.py && cargo fmt --all -- --check && cargo clippy --workspace
--all-targets -- -D warnings && cargo test --workspace && cargo build --release --target
wasm32-wasip2` before each commit. CI runs the same on GitHub and reports `github / test`
to Gitea.

## Release

A tag `v<version>` (the manifest's version) builds `plugin.wasm` on GitHub and attaches it
with `kopuz-plugin.toml` and `index-entry.json`, the entry for `Kopuz-org/plugins`. The
`CHANGELOG.md` section of the version is required. Proposing the entry upstream is the
owner's call.

## Temporary files

`CARGO_TARGET_DIR=~/.cache/claude/kopuz-smartmix-target`, not `/tmp`.
