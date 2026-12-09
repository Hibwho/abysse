# Contributing to Abysse

Thanks for your interest. Bug reports, ideas, translations and code are all welcome.

## Reporting a bug

Open an issue with:
- what you did, what you expected, what happened;
- your Windows version;
- a screenshot if it is visual. Check that it shows no private file names.

## Building

```
cargo build            # debug build
cargo test             # unit tests
cargo build --release  # optimized build, target\release\abysse.exe
```

Close a running Abysse before building: Windows locks the executable while it runs.

## Code conventions

- The code, its comments and the configuration keys are in **French**, the language the project started in.
  Contributions in English are fine; keep identifiers consistent with the file you edit.
- `cargo check` and `cargo clippy` should report no warnings, and `cargo test` must pass.
- Every text shown to the user goes through `tr("…")` or `trf("…", &[…])` (see `src/i18n.rs`). The French text is
  the key; add its English translation to `lang/en.toml`. A test fails if a key is missing.
- Colors come from `theme::pal()` and settings from `theme::zoom()` / `config::Reglages`, not from constants, so
  that themes and the Settings screen keep working.
- Long work (reading folders, copying, thumbnails, search) runs on a background thread, never on the UI thread.

## Adding a translation

Copy `lang/en.toml` to `lang/xx.toml` (ISO 639-1 code), translate the values (keep `{placeholders}` as they are),
and load it in `src/i18n.rs` next to English. You can test it without rebuilding: put the file in
`%APPDATA%\abysse\lang\` and choose it in Settings.

## License

By contributing, you agree that your contribution is released under the
[GPL-3.0-or-later](LICENSE), like the rest of the project.
