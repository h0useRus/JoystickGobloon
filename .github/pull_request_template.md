<!--
Thanks for the pull request! Please point it at the `dev` branch (not `main`).
The title is a Conventional Commit, like the commits: `fix(gob-engine): curve applied before the vJoy output`.
New here? .github/CONTRIBUTING.md explains everything in a few minutes.
-->

## What and why

<!-- What changes for the player, in plain words, and why. Screenshots or a short clip for anything you can see. -->

Fixes #

## How I tested it

<!-- What you tried, on which system, with which controllers. "Only CI" is a fine answer for small changes. -->

- [ ] Windows
- [ ] Linux

## Checklist

<!-- Tick what applies; skip what doesn't fit your change. CI checks the first two for you anyway. -->

- [ ] `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass
- [ ] Commit messages are Conventional Commits (`type(scope): summary`, scope = the crate)
- [ ] New or changed texts in the app are in every `lang/*.ftl` file (English is fine in the others, say so below)
- [ ] The website (`site/`) is updated if players see or do something differently
