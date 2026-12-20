# ADR 0003: Launcher UI with egui on wgpu

Status: accepted (2026-12-20)

## Context

The launcher (`docs/ARCHITECTURE.md` §14) is Abyssal's own UI, not the
original's. It needs ordinary widgets (tabs, lists, sliders, file dialogs),
all 13 languages including CJK, and the same renderer as the game.

## Decision

- `egui` 0.38 with `egui-winit` and `egui-wgpu` (the official integration),
  rendered on our own wgpu surface code (`abyssal-render`).
- Fonts: egui's default fonts plus a CJK font from the game install
  (`Content/Fonts`) when available, otherwise from system fonts.
- Strings come from Fluent files in `i18n/` (`abyssal-l10n::fluent`).
- File dialogs: `rfd` (XDG portal on Linux).

## Consequences

- Two UI systems exist: egui for the launcher, and the reimplemented original
  GUI for the game (phase 2). They share only the renderer.
