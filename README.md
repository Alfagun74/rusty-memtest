<p align="center">
  <img src="assets/banner.svg" alt="Rusty Memtest — classic memory testing, rebuilt in Rust" width="100%">
</p>

<h1 align="center">Rusty Memtest</h1>

<p align="center">
  <strong>The direct descendant of the classic 32-bit Windows memory tester.</strong><br>
  Rebuilt from scratch in Rust for 64-bit Windows. Fully open source under MIT.<br>
  One process. One binary. All unused RAM.
</p>

<p align="center">
  <a href="https://github.com/alfagun74/rusty-memtest/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/alfagun74/rusty-memtest/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-2ea44f?style=flat-square"></a>
  <a href="https://github.com/alfagun74/rusty-memtest/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/alfagun74/rusty-memtest?style=flat-square&color=0ea5e9"></a>
  <img alt="Platform: Windows 10/11 x64" src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D6?style=flat-square">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable-f97316?style=flat-square&logo=rust&logoColor=white">
</p>

---

**Rusty Memtest** is the direct descendant of the classic 32-bit Windows memory tester. It keeps the simple idea that made the original useful: use the RAM Windows is not using, test it all, and stop on the first bad bit. Then it replaces the 32-bit allocation wall with one 64-bit allocation, every logical CPU, and a clear report if something goes wrong.

There is no installer and no runtime to install. It is a single executable with zero third-party crates, written in Rust. The full source is open under the [MIT License](LICENSE).

<p align="center">
  <img src="docs/screenshot.png" alt="Rusty Memtest running a memory test" width="776">
</p>
<p align="center"><sub>A custom-size run in progress. The default is "Test all unused RAM" — one 64-bit allocation, all free RAM, all logical CPUs.</sub></p>

## Better than a patched 32-bit binary

| | Classic 32-bit tester | Rusty Memtest |
|---|---|---|
| Process | 32-bit x86 | 64-bit x64 |
| All-RAM mode | Still bound by a 32-bit address space and large contiguous allocations | One allocation spanning all free RAM less a configurable reserve |
| More than 4 GB | Needs extra copies or special tricks | One process handles it |
| Workers | Run more copies by hand | All logical CPUs, one process |
| Source | Closed binary | Complete Rust source |
| License | Closed | MIT |
| On an error | Shows a failure message | Stops, explains what happened, gives next steps, and saves a report |

No extra copies. No 2–3.5 GB wall. No guesswork about how many instances to start.

## Features

- **Use all unused RAM in one process.** One 64-bit `VirtualAlloc` commit. No 4 GB address-space wall.
- **All logical CPUs.** The allocation is split into disjoint slices and tested in parallel.
- **Guided by default.** Plain-language controls, a confirmation before an all-RAM run, keyboard shortcuts, and an in-app help page.
- **Actionable errors.** A memory error produces a full report with expected/read values, the failing offset, and a "What to do next" list. The report is saved automatically to Documents or Desktop.
- **A real detector self-test.** `--selftest` injects a single-bit fault into real allocated RAM and checks that it is reported at the exact offset.
- **One binary, zero crates.** No installer, no bundled runtime, no third-party packages. Static CRT and a small Win32 GUI.
- **CLI in the same EXE.** Scripted runs, fixed sizes, thread counts, time limits, exit codes.
- **MIT licensed.** Read it, change it, ship it.

## Download and run

1. Download **`RustyMemtest.exe`** from [Releases](https://github.com/alfagun74/rusty-memtest/releases/latest).
2. Run it on Windows 10 or 11 x64. No administrator rights are needed.
3. Save your work and close other apps. On the first run, leave **Test all unused RAM (recommended)** checked and press **Start Test**.
4. Leave it running. Press **Stop** (or `Esc`) when you are done.

**Run it longer than you think.** The test repeats forever until you stop it. Thirty minutes is a reasonable quick check; an overnight run has a much better chance of finding an intermittent fault. The memory is released as soon as you stop.

### If you get a memory error

The test stops and opens a report. The report is also saved as `RustyMemtest-error-YYYYMMDD-HHMMSS-mmm.txt` in your Documents folder (or Desktop / user profile / temp folder if Documents is unavailable). The same report is available later under **View report**.

A memory error means the tester wrote a value and read back a different value. That is a hardware-level mismatch, not a Windows error. Follow these steps:

1. Restart the PC and run the test again. If the error returns, treat it as real.
2. If you can, test one RAM module at a time. Reseat modules and try different slots.
3. Turn off XMP/EXPO or other memory overclocking in BIOS/UEFI, then retest.
4. Back up important files. If errors continue, contact the PC or memory manufacturer.

Press `Ctrl+C` on the report dialog to copy its text. The **How to use** button explains the whole flow at any time.

## How it chooses memory

With **Test all unused RAM** selected, the target is:

```text
min(available physical RAM - Windows reserve,
    available commit headroom - 256 MB of commit headroom)
```

The reserve defaults to **512 MB** and is editable. Raise it if Windows feels sluggish during the test. Lower it to put more RAM under test. If Windows refuses the full allocation, Rusty Memtest falls back to the largest size it can commit and shows the actual amount tested.

The test is intentionally greedy. Other applications may page out while it runs, even though the available physical and commit headroom are respected. Save your work first.

Sizes in the UI use binary MB/GB: `1 MB = 1,048,576 bytes`.

## What it tests

One round is 15 verification passes over every allocated byte:

| Test | What it looks for |
|---|---|
| Address pattern | Address decoding errors and aliased locations |
| Solid / checkerboard patterns | Stuck bits and coupling between adjacent cells |
| Walking bit | Data-bit and bus issues, cycling through all 64 bit positions across rounds |
| Random address-mixed pattern | Crosstalk and intermittent faults that constant patterns miss |
| Moving inversion | Coupling and pattern-transition faults |
| Block copy and verify | Errors in the copy path and in storage at both locations |
| Decay / retention | Values that change after a short pause |

The run continues until you stop it. The first mismatch stops every worker and becomes the report.

## Command line

`RustyMemtest.exe` is both the GUI and the CLI. Run it with arguments from a terminal:

```powershell
# Use all free RAM minus 512 MB, stop after 60 seconds
.\RustyMemtest.exe --auto --seconds 60

# Test 8 GB with 8 worker threads
.\RustyMemtest.exe --mb 8192 --threads 8 --seconds 300

# Verify the detector with a real injected fault
.\RustyMemtest.exe --selftest

# Show all options
.\RustyMemtest.exe --help
```

Because the executable is a Windows GUI subsystem binary, use `Start-Process -Wait` when you need PowerShell to wait for it and capture output:

```powershell
$out = Join-Path $env:TEMP 'rusty.out'
$a = Start-Process .\RustyMemtest.exe -ArgumentList '--auto','--seconds','60' -Wait -PassThru -RedirectStandardOutput $out
Get-Content $out
```

| Option | Meaning |
|---|---|
| `--auto`, `--all` | Use all free RAM, less the Windows reserve |
| `--mb N` | Test a fixed number of MB |
| `--reserve-mb N` | Keep N MB free for Windows in auto mode (default 512) |
| `--threads N` | Worker threads, 1–64 (0 or omitted means all logical CPUs) |
| `--seconds S` | Stop after S seconds of testing |
| `--selftest` | Inject a single-bit fault in real RAM and verify detection |
| `--help`, `--version` | Show help or version |

Exit codes: **0** completed with no detected error, **1** usage error, **2** memory error detected, **3** allocation/setup failure, **4** self-test failure.

## What it cannot test

Like any normal Windows program, Rusty Memtest can only test RAM that Windows gives it. It cannot see:

- memory reserved by firmware, the kernel, or the hypervisor;
- memory-mapped I/O or device memory;
- memory Windows will not allocate to a user-mode process.

It is not a boot-time memory tester. On machines where every byte matters, combine it with a firmware-level test. Even a long clean run does not mathematically prove RAM is perfect; it improves confidence.

## Lineage

The classic release this project succeeds was a compact 32-bit MFC application. Reverse engineering showed why changing one number was not enough:

- the manual size field is clamped to 4000 MB;
- **all-unused-RAM mode still had to fit two half-size allocations into a 32-bit address space**;
- once that space is full, the only advice the old program could give was to launch more copies by hand.

Rusty Memtest is the direct descendant of that tool, rebuilt around a 64-bit allocation and a modern, understandable error flow. No original code or branding is included. The full technical write-up is in [docs/lineage.md](docs/lineage.md).

## Build from source

Requirements:

- Windows 10/11 x64
- Stable Rust with the MSVC toolchain
- Visual Studio Build Tools with the MSVC linker and Windows SDK

```powershell
git clone https://github.com/alfagun74/rusty-memtest.git
cd rusty-memtest
cargo build --release --locked
# -> target\release\RustyMemtest.exe
```

Checks used in CI:

```powershell
cargo fmt --all -- --check
cargo clippy --release --all-targets -- -D warnings
cargo test --release
.\target\release\RustyMemtest.exe --selftest
```

The build uses `+crt-static` and embeds an application manifest for common controls v6 and per-monitor DPI. `Cargo.toml` has no dependencies.

## Project layout

```text
src/lib.rs     allocation, parallel test engine, detector self-test
src/main.rs    CLI, argument parsing, entry point
src/gui.rs     Win32 GUI, help, confirmations, error report flow
app.manifest   common controls v6 + PerMonitorV2 DPI
build.rs       embeds the manifest with the MSVC linker
Cargo.toml     package and release profile
```

## Verification

- Unit tests cover argument parsing, target selection, progress math, and the detector self-test.
- `--selftest` allocates real memory, runs a complete round, corrupts one bit, and verifies that the exact byte offset is reported.
- The GUI has been exercised for start/stop, the all-RAM confirmation, the help dialog, and the complete error-report flow.
- CI builds, lints, tests, and runs the self-test on Windows.

Reports from real runs are valuable. Include the saved error report when [opening an issue](https://github.com/alfagun74/rusty-memtest/issues).

## License

MIT © 2026 Alper Alkan. See [LICENSE](LICENSE).

<p align="center"><sub>No byte left unchecked.</sub></p>
