# 2026-12-07 - Adopt tiny-skia Default Renderer & BoundedTokioExecutor

## Goal
Align repository specifications and architecture docs with the verified `#9` spike decision: default `iced` to `tiny-skia` (optional opt-in `wgpu`) and share a single `BoundedTokioExecutor` with `iced`.

## Changes Made
- `AGENTS.md`: updated §2.1 (`tiny-skia` default, optional opt-in `wgpu`) and §2.6 (single bounded Tokio runtime passed to `iced` via custom `BoundedTokioExecutor`).
- `docs/SPEC.md`: updated §1.2 rendering section to `tiny-skia` default with optional `wgpu` build feature.
- `docs/ARCHITECTURE.md`: updated §1, §2, §3, §4, §5.1, and §9 to reflect `tiny-skia` default, run-batched `Canvas` terminal rendering, and `BoundedTokioExecutor`.
- `README.md`: updated project overview, terminal highlight, and Architecture Overview table.

## Decisions & Notes
- Directly implements the `#9` spike recommendation (`docs/devlog/2026-12-07-spike-iced-term-budget.md`): `tiny-skia` achieved 19.52 MiB idle RSS, 51.18 ms cold start, 0.000% idle CPU, 1.11% flood CPU, and 3.18 MiB binary, whereas `wgpu` exceeded both the `< 40 MiB` RAM and `< 300 ms` startup targets (101–199 MiB RSS, 391–2,344 ms start).

## Verification
- Verified LF line endings (`i/lf w/lf`) and cross-doc consistency across `README.md`, `AGENTS.md`, `docs/SPEC.md`, and `docs/ARCHITECTURE.md`.
- Verified all 4 GitHub Actions CI jobs pass on the PR.

## Next Steps
- Implement Phase 1 `#11` (`rift-crypto`) using TDD.
