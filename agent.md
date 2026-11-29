# Working rules for this repository

The rules for all shrippen repositories are in `RULES.md` (writing, code, commits, bug
fixes, repository). It is a synced copy from the rules repository; do not edit it here.
This file holds only what is particular to this repository.

## Smart mix – project knowledge

A kopuz community plugin (WASM component, `wasm32-wasip2`) that plans the transition into
the next track. kopuz asks it through the `transition` export; the plugin answers a plan
(deck curves sampled every `step`) and may ask to be asked again.

- `kopuz-plugin.toml` – the manifest. Field labels and help follow kopuz's own settings:
  short options, one plain sentence. Permissions here must match the index entry.

## Structure

Building blocks, layers (who may call whom), where new things go and known deviations are
in `ARCHITECTURE.md`, only there. Read it before new code; a change to the structure changes
the file in the same PR.

## Depends on kopuz

- `kopuz-plugin-sdk` is pinned to a commit of the fork `shrippen/kopuz`. The host APIs it
  uses (`audio`, `storage`, background `http`, `library.tempos`, `transition-answer`,
  `default-phone`, `audio-if`) are proposed upstream (Kopuz-org/kopuz #1121–#1126, #1133). Once
  merged, point the SDK back at `Kopuz-org/kopuz` and update `Cargo.lock`.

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
