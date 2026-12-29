# tinyasr, vendored

Speech recognition for gob-voice, unmodified from https://github.com/dkaraush/tinyasr at commit
`8bdecc4d2bdd3eb53f3c7961372f8b102ea86dd0` (2026-12-28): `src/`, `Cargo.toml`, `README.md` and the
licenses. Ours are only this file, `rustfmt.toml` (keeps `cargo fmt --all` off these files) and the
`[lints.rust]` table at the end of `Cargo.toml`.

A copy, because the repository carries every model in its history (about 2 GB for a cargo git
dependency) and the release on crates.io (0.1.0) has no `set_context_phrases` yet, which voice
commands depend on.

To update: copy the same files from a newer commit, then set `COMMIT` and the models' sizes and
SHA-256 in `crates/gob-voice/src/models.rs`, and check with the `speech_bench` example that
commands are still recognized as well (`PHRASE_SCORE` in `crates/gob-voice/src/recognizer.rs`).
Go back to crates.io once a release has `set_context_phrases`.
