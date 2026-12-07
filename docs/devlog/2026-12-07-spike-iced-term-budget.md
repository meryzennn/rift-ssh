# 2026-12-07 - Spike: iced 0.14 + alacritty_terminal + ConPTY RAM/CPU Budget

## Goal
De-risk the strictest architectural constraint before implementing the vault and UI (`#9`): measure a release build of `iced 0.14` + `alacritty_terminal 0.26` + `portable-pty 0.9` (Windows ConPTY PowerShell) + `mimalloc` against our `< 40 MiB` idle RAM, `< 0.5%` idle CPU, `< 5%` flood CPU, `< 300 ms` cold start, and `< 15 MiB` binary size budgets; compare `wgpu` vs `tiny-skia`; verify single Tokio runtime control; and evaluate `iced_term 0.8.0` as a reference renderer.

## Test Setup
- **Hardware & OS:** AMD Ryzen 5 5500 (12 logical cores), NVIDIA GeForce RTX 3050, Windows 11 Pro (`x86_64-pc-windows-msvc`, Rust `1.100.1`, Windows SDK `10.0.28000.0`).
- **Build profile:** `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`, global allocator `mimalloc 0.1.52`.
- **Spike architecture:** Standalone throwaway crate (outside workspace to keep `Cargo.lock` clean) rendering one 100×30 `alacritty_terminal::Term` (`scrolling_history = 5_000`) fed by `powershell.exe -NoLogo -NoProfile` over ConPTY (`portable-pty 0.9`).
  - Reader thread parses 32 KiB chunks into `Term` under `parking_lot::Mutex`, sets an `AtomicBool` dirty flag, and calls `tokio::sync::Notify::notify_one()`.
  - Redraw stream runs on a single `BoundedTokioExecutor` (`worker_threads = min(cores, 4)`), parks completely when idle, and coalesces dirty bursts at 16 ms (~60 Hz cap).
  - `Canvas` renderer uses `canvas::Cache`, reads `Term` directly without cloning `Grid<Cell>`, and batches contiguous same-color character runs per line.
- **Flood workload:** 80,000 lines written via PowerShell `[Console]::WriteLine(...)` = **6,709,303 bytes (~6.40 MiB)** through ConPTY over a 6-second measurement window.

## Measurements

### 1. Renderer & Flood Comparison (Bounded 4-Worker Tokio Executor)

| Metric | Budget | `tiny-skia` | `wgpu` (DX12) | `wgpu` (Vulkan) | `wgpu` (auto probe) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Stripped Binary Size** | `< 15 MiB` | **3.18 MiB** *(both: 7.42 MiB)* | **7.01 MiB** *(both: 7.42 MiB)* | **7.01 MiB** | **7.01 MiB** |
| **Cold First Frame** | `< 300 ms` | **51.18 ms** *(PASS)* | 480.58 ms *(FAIL)* | 391.51 ms *(FAIL)* | 828–2,344 ms *(FAIL)* |
| **Idle RSS (Working Set)** | `< 40 MiB` | **19.52 MiB** *(PASS)* | 101.57 MiB *(FAIL)* | 165.79 MiB *(FAIL)* | 198.89 MiB *(FAIL)* |
| **Idle Private Memory** | — | **18.84 MiB** | 130.11 MiB | 205.94 MiB | 231.03 MiB |
| **OS Threads (idle)** | low | **15** | 26 | 37 | 41 |
| **Idle CPU (6–8s rest)** | `< 0.5%` | **0.000%** (`0.000s`) | 0.022% (`0.016s`) | 0.022% (`0.016s`) | 0.000% |
| **Flood Volume (80k lines)** | — | 6,709,303 B (92 frames) | 6,709,307 B (88 frames) | 6,709,303 B (159 frames) | — |
| **Flood CPU (6s window)** | `< 5%` | **1.11% total** *(13.3% of 1 core)* | 0.89% total *(10.7% of 1 core)* | 1.22% total *(14.6% of 1 core)* | — |
| **Flood Peak RSS** | `< 90 MiB` active | **35.89 MiB** *(PASS)* | 125.19 MiB *(FAIL)* | 182.89 MiB *(FAIL)* | — |

### 2. Single Bounded Tokio Runtime vs `iced` Default `tokio` Executor
- Inspected `iced-0.14.0/src/lib.rs:493` and `iced_futures-0.14.0/src/backend/native/tokio.rs:6–24`:
  - `iced 0.14` requires one executor feature enabled at compile time (`tokio`, `thread-pool`, or `smol`).
  - Its built-in `iced::executor::Default` calls `tokio::runtime::Runtime::new()`, which spawns `num_cpus` worker threads (12 workers on Ryzen 5 5500 -> **23 OS threads** total idle, 20.35 MiB RSS).
  - Passing `.executor::<BoundedTokioExecutor>()` (an 18-line `iced::Executor` impl wrapping `tokio::runtime::Builder::new_multi_thread().worker_threads(min(cores, 4))`) prevents `iced` from constructing the default runtime, dropping idle OS threads from **23 -> 15** (-8 worker threads) and guaranteeing **exactly one** bounded Tokio runtime shared by `iced` tasks/subscriptions and all SSH/SFTP/PTY/HUD tasks (accessible via `tokio::runtime::Handle::current()`).

### 3. `iced_term 0.8.0` Reference Evaluation
- Inspected `iced_term 0.8.0` source (`src/view.rs`, `src/backend.rs`; targets `iced 0.14.0` + `alacritty_terminal 0.25.1`).
- **Useful reference patterns:** `iced::advanced::Widget` + `canvas::Cache`, contiguous same-color background rectangle batching, single/double/triple-click selection, SGR mouse reporting, `alacritty_terminal` regex URL hover.
- **Why we should NOT depend on `iced_term` directly:**
  1. `Backend::internal_sync` clones the **entire `Grid<Cell>`** (including scrollback) on every sync (`src/backend.rs:506`).
  2. `TerminalView::draw` allocates a heap `String` and shapes a `Text` (`Shaping::Advanced`) **per individual character cell** (`src/view.rs:594–606`), whereas run-batching in our spike handles a 6.7 MiB flood in 1.11% CPU on `tiny-skia`.
  3. Hard-wired to local `alacritty_terminal::tty::new()` + `EventLoop` (cannot plug in `russh`, `portable-pty`, Serial, or Telnet).
  4. Emits an event per wakeup with no 16 ms coalescing and uses `.unwrap()`/`.expect()` in production paths.

### 4. Bonus Windows ConPTY Finding (for `#14` / `#15`)
- On startup, Windows ConPTY sends a 4-byte Device Status Report query (`\x1b[6n`) and waits for the terminal emulator to reply with cursor coordinates (`\x1b[1;1R`) before printing the shell prompt.
- `rift-term` MUST forward `alacritty_terminal::event::Event::PtyWrite(String)` back to the PTY/SSH writer immediately; ignoring it stalls PowerShell ConPTY at 4 bytes read.

## Decision: **GO — Use `tiny-skia` as the Default Renderer**
1. **Default to `tiny-skia` (`iced` features: `["tiny-skia", "canvas", "crisp", "tokio"]`, `default-features = false`):**
   - Clears **every** hard budget with comfortable headroom: **19.5 MiB idle RSS** (`< 40 MiB`), **51 ms cold start** (`< 300 ms`), **0.000% idle CPU** (`< 0.5%`), **1.11% flood CPU** (`< 5%`), **35.9 MiB peak flood RSS**, and **3.18 MiB stripped binary** (`< 15 MiB`).
   - Avoids 100–200 MiB GPU driver allocations, 11–26 GPU driver threads, 400–2,300 ms GPU init latency, and cross-driver DX12/Vulkan/Wayland issues.
   - Cuts release compile time and binary size by more than half compared to bundling `wgpu` (`3.18 MiB` vs `7.42 MiB`).
2. **Keep `wgpu` strictly opt-in (optional feature flag, off by default):** `wgpu` DX12 only shaved 0.22% total CPU under an extreme 6.7 MiB flood while costing +82 to +180 MiB idle RAM and 8–40× slower startup. If `wgpu` is ever offered as a user-opt-in GPU build, its separate budget expectations (~110–200 MiB RSS, ~500 ms startup) should be documented explicitly.
3. **Architecture stays on `iced 0.14` + `alacritty_terminal 0.26` + custom run-batched `TerminalView` + single `BoundedTokioExecutor`.** No budget relaxation is needed when defaulting to `tiny-skia`.

## Verification
- All numbers collected from `--release` (fat LTO, stripped) binaries on live Windows 11 Pro hardware with verified 6,709,303-byte ConPTY flood traffic (`pty_bytes_read` & `redraw_count` logged per run).
- Verified `git ls-files --eol` is `i/lf w/lf` and GitHub Actions CI passes on the PR.

## Next Steps
- Align renderer wording (`tiny-skia` default, optional `wgpu`) in `docs/ARCHITECTURE.md` / `docs/SPEC.md` / `AGENTS.md` / `README.md` once confirmed, and proceed to Phase 1 `#11` (`rift-crypto`).
