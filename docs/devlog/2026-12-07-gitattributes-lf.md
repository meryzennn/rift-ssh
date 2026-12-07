# 2026-12-07 - Enforce LF Line Endings

## Goal
Stop Windows `core.autocrlf=true` from turning working-copy files into CRLF before any Rust code exists.

## Changes Made
- Added `.gitattributes` with `* text=auto eol=lf`.
- `AGENTS.md` §7: line-ending rule, including adding a CRLF rule when `.bat` / `.cmd` files are introduced.

## Decisions & Notes
- The repository already stored every file as LF, so no renormalization commit was needed; only local working copies were CRLF.
- No CRLF exceptions yet because the repo has no `.bat` / `.cmd` files.

## Verification
- `git ls-files --eol` shows `i/lf w/lf` for every tracked file.
- `git add --renormalize .` produced no changes.

## Next Steps
- Phase 0 issues #1 (toolchain) and #2 (nonce reuse).
