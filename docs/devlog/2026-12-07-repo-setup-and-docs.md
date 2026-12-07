# 2026-12-07 - Repository Setup, Docs Organization & Dev Log Workflow

## Goal
Organize the repository documentation into `docs/`, establish a mandatory per-task dev log workflow, write the root `README.md`, and publish the repository as a public GitHub repository named `rift-ssh`.

## Changes Made
- Moved specification and process docs out of the repository root into `docs/`:
  - `SPEC.md` -> `docs/SPEC.md`
  - `ARCHITECTURE.md` -> `docs/ARCHITECTURE.md`
  - `ROADMAP.md` -> `docs/ROADMAP.md`
  - `CONTRIBUTING.md` -> `docs/CONTRIBUTING.md`
- Kept `AGENTS.md` at the repository root for automatic discovery by AI coding agents, updated all documentation paths, and added the mandatory per-task dev log rule under Agent Execution Protocol.
- Updated internal path references in `docs/ARCHITECTURE.md`, `docs/CONTRIBUTING.md`, and `.github/PULL_REQUEST_TEMPLATE.md`.
- Created `docs/devlog/README.md` (index and entry template) and this initial dev log entry.
- Added `.gitignore` tailored for Rust builds, SQLite vault files (`*.db`), environment files, private keys, and `.cast` recordings.
- Created root `README.md` with project mission, resource targets, feature overview, architecture stack, roadmap summary, and documentation links.
- Initialized Git (`main` branch), committed initial repository structure, and published public repository `meryzennn/rift-ssh` on GitHub.

## Decisions & Notes
- Kept `AGENTS.md` at root so Antigravity and other agent runners load project rules automatically without extra configuration.
- Placed `CONTRIBUTING.md` in `docs/CONTRIBUTING.md` (which GitHub natively detects as a community health file) so the root stays clean alongside `README.md`, `AGENTS.md`, and future `Cargo.toml`.
- Structured dev logs as one file per task inside `docs/devlog/` with an index in `docs/devlog/README.md` to avoid merge conflicts and keep task history easy to browse.

## Verification
- Confirmed all documentation cross-references resolve to the new `docs/` paths.
- Verified clean `git status`, initial Conventional Commit on `main`, and successful push to public repository `https://github.com/meryzennn/rift-ssh`.

## Next Steps
- Begin Phase 1 of `docs/ROADMAP.md`: initialize the Pure Rust Cargo workspace (`rift-crypto`, `rift-vault`, `rift-term`, `rift-pty`, `rift-app`), `mimalloc`, bounded Tokio runtime, and release profile.
