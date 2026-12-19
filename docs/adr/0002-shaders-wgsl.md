# ADR 0002: Shaders in WGSL

Status: accepted (2026-12-20). Replaces the GLSL/shaderc draft.

## Context

wgpu compiles shaders with `naga` (pure Rust) to SPIR-V for Vulkan. WGSL is its
native language; GLSL input exists but is less complete. Using shaderc would add
a C++ build dependency, painful on Windows.

## Decision

- Shaders are WGSL files in `crates/abyssal-render/shaders/`, embedded with
  `include_str!` and validated by naga when the pipeline is created. A unit test
  parses and validates every shader with naga, so errors show up in
  `cargo test`, not at runtime.
- Each shader file carries the licence header (`cargo xtask license-check`).
- The original's `.xnb` effects are visual references only.

## Consequences

- No native build dependency for shaders.
