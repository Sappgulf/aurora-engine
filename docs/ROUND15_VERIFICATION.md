# Round 15 verification

Scope: GPU timestamp producer-frame correlation, optional authored playable camera intro, and repair of a rapid inspector transform-axis write race found by hardware playtesting. This is tested on Apple M1/Metal and Chromium WebGPU; it is not a claim of cross-platform hardware parity or superior engine frame rate.

## Exact release-candidate checks

| Gate | Result |
|---|---|
| Native Rust workspace (all features) | 606 unit/integration tests + 3 doctests, 0 failed; 5 intentional opt-in ignores in default invocation |
| Native format and all-target/all-feature Clippy (`-D warnings`) | Passed |
| WASM workspace check and all-target Clippy (`-D warnings`) | Passed |
| Fresh optimized WebAssembly and native player build | Passed |
| Editor Node regression suite | 56 passed |
| Chromium hardware editor suite | 27 passed; included desktop/phone, 4K WebGPU, both exports, game and MCP workflows |
| Native Metal opt-in GPU tests | 3 passed (AA, ray-shadow caster visibility and linear mip readback) |
| Native offline scene verifier | Valid Lost Beacon intro accepted; cue beyond authored duration rejected |

The default five ignores include the three separately rerun GPU cases, an extended six-seed bot stress and an asset-generator check. The final Round 15 Chromium run completed the actual seeded 60-minute simulated gameplay journey; the previous Round 14 native extended stress completed all six seeds, but the distinct Round 15 six-seed opt-in was not rerun.

The default workspace suite's four loopback-only server tests were blocked by sandbox ephemeral socket permissions on the first attempt; running that exact suite with its permitted local loopback fixture passed every non-ignored test. The complete final browser gate follows a preserved 25/26 run and a stronger isolated failing document precondition. That precondition revealed an actual prior editor bug, where setting X then Z could replace X with a stale component from React props. The final UI uses a correlated frame acknowledgement and authoritative transform merge; both the original human jump/collect journey and independent axis/Undo/rejection test passed isolated and in the full gate. The unrelated preset spacing behavior still permits a crate to spawn overhead; the deliberate fixture now places that crate elsewhere.

## GPU capture evidence

Final hardware capture: 120 observed frames (29–148), 10 affirmative submitted producer frames, 10 unique matched delayed readbacks (36–144), no conflicts and no pending last query. Earlier targeted capture matched 9 of 10 submitted frames with one pending query; both represent the actual available evidence, not a 120-sample GPU profile.

| Pass | Unique samples | Median (ms) | P95 (ms) |
|---|---:|---:|---:|
| Shadow | 0 | unavailable | unavailable |
| Mesh | 10 | 1.517 | 2.171 |
| Sprites | 10 | 3.930 | 6.734 |
| Post effects | 10 | 4.306 | 7.144 |

These pass intervals are measured under the specific fixture and differ between runs. No FPS extrapolation, comparable competitor benchmark or physical Windows validation is implied.

## Candidate artifacts (SHA-256)

- Native player: `2bd3c9d6f2a1a1e5d0ac9abec145f4a6f0bbcc0f37fac7a37573a71ac4c6f391`
- WebAssembly player: `35b2f25af2902bab805b164da3f3dbb3ef2f6850fb89d7fcd7904eaeeded5bc8`
- Editor UI JS: `b35713b05f97c651f2a0ae85d88f13367e625268d5172388a4a06d53e6426e4e`
