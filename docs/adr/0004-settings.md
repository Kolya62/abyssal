# ADR 0004: abyssal settings file

Status: accepted (2026-12-20)

## Context

The launcher and the game share settings (install path, language, graphics,
performance, audio, diagnostics). The original keeps its own settings in
`config_player.xml` inside the install, which we never write.

## Decision

- Crate `abyssal-config`, file `config.toml` in the platform config folder
  (`~/.config/abyssal/` on Linux, `%AppData%\abyssal\` on Windows).
- Serde with defaults for every field, so old or partial files keep working;
  unknown keys are ignored. A broken file is renamed to `config.toml.broken`
  and defaults are used (reported in the launcher).
- On first run, values that also exist in the original (language for now;
  later key bindings and volumes) are imported once from `config_player.xml`.
- The language is stored as the original's identifier (`"Russian"`), so it
  maps directly to game texts; the launcher's Fluent language is derived from it
  (`i18n/languages.toml`).

## Consequences

- abyssal never changes the original's settings; switching between the two
  games keeps each one's own configuration.
