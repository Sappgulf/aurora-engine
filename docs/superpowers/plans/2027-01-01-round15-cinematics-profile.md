# Round 15 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Match GPU timestamp readbacks to the exact observed frame and give authored playable scenes an optional skippable camera-track intro.

**Architecture:** Render submissions carry the runtime frame ID into the async timer callback. The profiler uses a deterministic join between sampled and presented frame rows before computing GPU pass coverage. The shared editor project and player own cinematic intro duration, lifecycle and input gating; no simulated engine copies.

**Tech Stack:** Existing Rust, wgpu, Rapier, WebAssembly, React, Node and Playwright, no dependencies.

**Spec:** docs/superpowers/specs/2027-01-01-round15-cinematics-profile-design.md

## Global Constraints
- Existing numeric GPU display is asynchronous, never fake absent passes or count repeated samples.
- Existing project files are unchanged when intro is absent. Fixed-rate timing, bounded duration, reduced motion, no input or simulation effects during intro.
- Keep shipped main and installed app intact until all relevant tests and root coordination.

## Review Focus
- Delayed repeated readings: dedup and match by frame, never by arrival row; reject invalid/future IDs, missing pass numerical data, stale capture, inconsistent duplicates.
- Dropped frames: don't pretend sample origins were observed when they weren't.
- Disabled timestamp queries or unavailable mapping: no fabricated zeros.
- Intro skip vs jump, interact or pause, including restart/scene transition and reduced motion.
- Existing no-intro project round-trip, validation and undo.

## Task 1 — GPU timeline
- [x] RED Node: `detail.test.mjs` covers origin frame matching, missing passes, prior/future/unobserved reads, duplicates and contradictions.
- [x] GREEN `timing.mjs` adds `gpuSummary(rows)` and includes it in `summarize`/`timingReport`; `profiler.jsx` shows matched observations with per-pass counts/median/95th percentile and explicit unavailability.
- [x] RED Rust: add `diagnostics.rs` projection test expecting origin identity independent of wall frame. `gpu_timing.rs` tests verify origin preserved by decoding.
- [x] GREEN GPU timer async callback captures originating frame; app supplies exact `Time.frame`; `RenderStats` and diagnostic JSON carry identity/support/pending/submitted without requiring external clients to change old render calls.
- [x] Run Node unit suite, targeted native test and actual browser capture on hardware. Full JS 56/56 after inspector repair; all eight focused Rust regressions passed. Final 120-frame hardware capture joined all ten observed submitted producer samples.

## Task 2 — cinematic intro
- [x] RED Rust project/Player tests proving optional validated setting round-trip, undo, no gameplay progress until end, one-shot skip/handoff and restart.
- [x] GREEN add setting and editor command; use actual active scene title and simulation lifecycle, validated authored duration and camera cues. Input gating handles keyboard/gamepad/touch, reduced motion and transition reset; expose concise UI and state.
- [x] RED/GREEN editor browser test authored scene intro, play and skip, restart, complete/handoff, saved document unaffected.
- [x] Native/WASM build, format/lint checks, full Rust and editor browser suite, verify actual native and web export before any push/install. 609 Rust incl. doctests, 27 browser, 3 real Metal cases; native offline verifier accepts valid intro and rejects invalid cue.

## Task 3 — authoring integrity discovered by hardware gate
- [x] Preserve original human-play failure and explicit document mismatch. Separate unintended overhead crate from the deliberate test route; document the still-open auto-placement issue.
- [x] Serialize rapid transform-axis intent using the exact live acknowledged viewport transform and shared MCP mailbox. Cancel obsolete revision/selection/generation or rejected input without a wrong-object write.
- [x] Verify independent Undo and rejection rollback in real hardware browser. Final full browser suite 27/27 after fix.
