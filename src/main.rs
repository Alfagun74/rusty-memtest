#![windows_subsystem = "windows"]
#![allow(clippy::items_after_test_module)]

mod gui;

use rusty_memtest::{
    format_bytes, memory_info, planned_target, self_test, RunMode, RunOptions, RunOutcome,
    RunSession, DEFAULT_RESERVE_MB, GIB, MIB,
};
use std::ffi::c_void;
use std::process::ExitCode;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const STD_OUTPUT_HANDLE: u32 = 0xFFFF_FFF5;
const STD_ERROR_HANDLE: u32 = 0xFFFF_FFF4;
const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
const INVALID_HANDLE: isize = -1;

static CTRL_STOP: AtomicBool = AtomicBool::new(false);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetStdHandle(which: u32) -> *mut c_void;
    fn WriteFile(
        handle: *mut c_void,
        buffer: *const u8,
        to_write: u32,
        written: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn AttachConsole(process_id: u32) -> i32;
    fn AllocConsole() -> i32;
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
}

unsafe extern "system" fn ctrl_handler(kind: u32) -> i32 {
    match kind {
        0 | 1 => {
            CTRL_STOP.store(true, Ordering::Release);
            1
        }
        _ => 0,
    }
}

fn handle_is_valid(handle: *mut c_void) -> bool {
    !handle.is_null() && handle as isize != INVALID_HANDLE
}

fn prepare_console() {
    let handle = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    if !handle_is_valid(handle) {
        let attached = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
        if attached == 0 {
            unsafe {
                AllocConsole();
            }
        }
    }
    unsafe {
        SetConsoleCtrlHandler(Some(ctrl_handler), 1);
    }
}

fn write_to(which: u32, text: &str) {
    let mut handle = unsafe { GetStdHandle(which) };
    if !handle_is_valid(handle) {
        handle = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    }
    if !handle_is_valid(handle) {
        return;
    }
    let bytes = text.as_bytes();
    let mut offset = 0usize;
    while offset < bytes.len() {
        let remaining = bytes.len() - offset;
        let count = remaining.min(u32::MAX as usize) as u32;
        let mut written = 0u32;
        let ok = unsafe {
            WriteFile(
                handle,
                bytes[offset..].as_ptr(),
                count,
                &mut written,
                ptr::null_mut(),
            )
        };
        if ok == 0 || written == 0 {
            break;
        }
        offset += written as usize;
    }
}

fn write_stdout(text: &str) {
    write_to(STD_OUTPUT_HANDLE, text);
}

fn write_stderr(text: &str) {
    write_to(STD_ERROR_HANDLE, text);
}

macro_rules! outln {
    () => {
        write_stdout("\n")
    };
    ($($arg:tt)*) => {{
        let mut line = format!($($arg)*);
        line.push('\n');
        write_stdout(&line);
    }};
}

macro_rules! errln {
    () => {
        write_stderr("\n")
    };
    ($($arg:tt)*) => {{
        let mut line = format!($($arg)*);
        line.push('\n');
        write_stderr(&line);
    }};
}

fn usage() -> String {
    format!(
        "Rusty Memtest {version} - 64-bit Windows memory tester

USAGE
  RustyMemtest.exe                          Launch the Windows GUI
  RustyMemtest.exe --auto [options]         Test all unused RAM
  RustyMemtest.exe --mb N [options]         Test a fixed number of MB
  RustyMemtest.exe --selftest               Verify the detector with a real fault
  RustyMemtest.exe --help                   Show this help

OPTIONS
  --auto, --all         Use all free RAM, less the Windows reserve
  --mb N                Test N MB (this can make Windows page other programs)
  --reserve-mb N        MB kept free for Windows in auto mode (default {DEFAULT_RESERVE_MB})
  --threads N           Worker threads (default: all logical CPUs)
  --seconds S           Stop after S seconds of testing
  --version             Print version
  --help                Show this help

EXIT CODES
  0  completed with no detected memory error
  1  usage error
  2  memory error detected
  3  allocation or setup failure
  4  self-test failure

CLI mode attaches to the caller's console. In PowerShell, use Start-Process -Wait
when you need to capture output. The GUI is the default when no arguments are given.",
        version = env!("CARGO_PKG_VERSION")
    )
}

enum Action {
    Help,
    Version,
    SelfTest,
    Run(CliRun),
}

struct CliRun {
    mode: RunMode,
    reserve_mb: u64,
    threads: usize,
    duration: Option<Duration>,
}

fn parse_num<T>(name: &str, value: Option<&String>, what: &str) -> Result<T, String>
where
    T: std::str::FromStr,
{
    let value = value.ok_or_else(|| format!("{name} needs {what}"))?;
    value
        .parse::<T>()
        .map_err(|_| format!("{name} needs {what}, got '{value}'"))
}

fn parse_args(args: &[String]) -> Result<Action, String> {
    let mut mode: Option<RunMode> = None;
    let mut reserve_mb = DEFAULT_RESERVE_MB;
    let mut threads = 0usize;
    let mut duration = None;
    let mut i = 0usize;

    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => return Ok(Action::Help),
            "--version" | "-V" => return Ok(Action::Version),
            "--selftest" => return Ok(Action::SelfTest),
            "--auto" | "--all" => {
                if matches!(mode, Some(RunMode::FixedMb(_))) {
                    return Err("choose either --auto or --mb, not both".into());
                }
                mode = Some(RunMode::Auto);
            }
            "--mb" => {
                if matches!(mode, Some(RunMode::Auto)) {
                    return Err("choose either --auto or --mb, not both".into());
                }
                let value: u64 = parse_num("--mb", args.get(i + 1), "a whole number of MB")?;
                if value == 0 || value > 16_777_216 {
                    return Err("--mb must be between 1 and 16777216".into());
                }
                mode = Some(RunMode::FixedMb(value));
                i += 1;
            }
            "--reserve-mb" => {
                let value: u64 =
                    parse_num("--reserve-mb", args.get(i + 1), "a whole number of MB")?;
                if value > 16_777_216 {
                    return Err("--reserve-mb must be at most 16777216".into());
                }
                reserve_mb = value;
                i += 1;
            }
            "--threads" => {
                threads = parse_num("--threads", args.get(i + 1), "a thread count")?;
                if threads > 64 {
                    return Err("--threads must be between 1 and 64 (or 0 for auto)".into());
                }
                i += 1;
            }
            "--seconds" => {
                let value: f64 = parse_num("--seconds", args.get(i + 1), "a number of seconds")?;
                if !value.is_finite() || value <= 0.0 {
                    return Err("--seconds must be a positive number".into());
                }
                let capped = value.min(31_536_000.0);
                duration = Some(Duration::from_secs_f64(capped));
                i += 1;
            }
            "--console" | "--headless" => {}
            other => return Err(format!("unknown argument '{other}'")),
        }
        i += 1;
    }

    let mode = mode.ok_or_else(|| "no test size selected; use --auto or --mb N".to_string())?;
    Ok(Action::Run(CliRun {
        mode,
        reserve_mb,
        threads,
        duration,
    }))
}

fn progress_width(work: u64, pass_bytes: u64) -> (u64, f64) {
    if pass_bytes == 0 {
        return (0, 0.0);
    }
    let completed = work / pass_bytes;
    let remainder = work % pass_bytes;
    (completed, remainder as f64 * 100.0 / pass_bytes as f64)
}

fn rate(bytes_per_second: f64) -> String {
    if bytes_per_second >= GIB as f64 {
        format!("{:.1} GB/s", bytes_per_second / GIB as f64)
    } else {
        format!("{:.1} MB/s", bytes_per_second / MIB as f64)
    }
}

fn run_cli(cli: CliRun) -> u8 {
    prepare_console();
    let version = env!("CARGO_PKG_VERSION");
    let info = memory_info();
    let options = RunOptions {
        mode: cli.mode,
        reserve_mb: cli.reserve_mb,
        threads: cli.threads,
        duration: cli.duration,
    };
    let target = planned_target(&options);

    outln!("Rusty Memtest {version} - 64-bit memory tester");
    outln!("Installed RAM:  {}", format_bytes(info.total_phys));
    outln!("Available RAM:  {}", format_bytes(info.avail_phys));
    outln!("Available commit: {}", format_bytes(info.avail_commit));
    match cli.mode {
        RunMode::Auto => {
            outln!("Mode: auto, reserve {} MB for Windows", cli.reserve_mb);
        }
        RunMode::FixedMb(mb) => outln!("Mode: fixed {mb} MB"),
    }
    outln!("Target:         {}", format_bytes(target));
    if cli.threads == 0 {
        outln!("Threads:        all logical CPUs");
    } else {
        outln!("Threads:        {}", cli.threads);
    }
    if let Some(duration) = cli.duration {
        outln!("Duration:       {:.1} s", duration.as_secs_f64());
    } else {
        outln!("Duration:       until Ctrl+C");
    }
    outln!();

    let session = RunSession::start(options);
    let shared = Arc::clone(&session.shared);
    let start = Instant::now();
    let mut testing_start = None;
    let mut last_phase = 0u32;
    let mut last_print = start;
    let mut printed_allocation = false;

    loop {
        if CTRL_STOP.load(Ordering::Relaxed) {
            shared.stop.store(true, Ordering::Release);
        }
        let phase = shared.phase();
        if phase != last_phase {
            if phase == 1 {
                outln!("Allocating memory...");
            } else if phase == 2 {
                testing_start = Some(Instant::now());
                let allocated = shared.allocated_bytes.load(Ordering::Acquire);
                let threads = shared.threads.load(Ordering::Acquire);
                outln!(
                    "Allocated {}. Testing with {} thread{}.",
                    format_bytes(allocated),
                    threads,
                    if threads == 1 { "" } else { "s" }
                );
                printed_allocation = true;
                last_print = Instant::now();
            }
            last_phase = phase;
        }

        if shared.finished.load(Ordering::Acquire) {
            break;
        }

        if phase == 2 {
            let now = Instant::now();
            if now.duration_since(last_print) >= Duration::from_secs(1) {
                let work = shared.work.load(Ordering::Relaxed);
                let pass_bytes = shared.pass_bytes.load(Ordering::Relaxed);
                let (completed, percent) = progress_width(work, pass_bytes);
                let pass_number = if percent == 0.0 && completed > 0 {
                    completed
                } else {
                    completed + 1
                };
                let elapsed = testing_start
                    .map(|value| value.elapsed().as_secs_f64())
                    .unwrap_or(1.0)
                    .max(0.001);
                let rate = rate(work as f64 / elapsed);
                outln!(
                    "[{:6.1}s] pass {} {:5.1}% | verified {} at {}",
                    elapsed,
                    pass_number,
                    percent,
                    format_bytes(work),
                    rate
                );
                last_print = now;
            }
        }
        std::thread::sleep(Duration::from_millis(40));
    }

    let outcome = session.finish();
    let elapsed = start.elapsed();
    let allocated = shared.allocated_bytes.load(Ordering::Acquire);
    let target = shared.target_bytes.load(Ordering::Acquire);
    let threads = shared.threads.load(Ordering::Acquire);
    let work = shared.work.load(Ordering::Acquire);
    let pass_bytes = shared.pass_bytes.load(Ordering::Acquire);
    let (completed, percent) = progress_width(work, pass_bytes);
    let testing_elapsed = testing_start
        .map(|value| value.elapsed().as_secs_f64())
        .unwrap_or(0.0);

    if !printed_allocation && allocated > 0 && shared.phase() == 3 {
        outln!("Allocated {}.", format_bytes(allocated));
    }
    outln!();
    outln!("Elapsed: {:.2} s", elapsed.as_secs_f64());
    if allocated > 0 {
        outln!("Memory tested: {}", format_bytes(allocated));
        if allocated < target {
            outln!(
                "Allocation fallback: got {} of {} requested",
                format_bytes(allocated),
                format_bytes(target)
            );
        }
        outln!("Threads: {}", threads);
        outln!(
            "Completed: {} full pass{} + {:.1}% of the next",
            completed,
            if completed == 1 { "" } else { "es" },
            percent
        );
        outln!("Bytes verified: {}", format_bytes(work));
        if testing_elapsed > 0.0 {
            outln!(
                "Verified rate: {}",
                rate(work as f64 / testing_elapsed.max(0.001))
            );
            outln!("Testing time: {:.2} s", testing_elapsed);
        }
    }

    let code = match outcome {
        RunOutcome::Completed => {
            if CTRL_STOP.load(Ordering::Acquire) {
                outln!("Result: stopped by user; no memory errors detected.");
            } else if cli.duration.is_some() {
                outln!("Result: requested duration completed; no memory errors detected.");
            } else {
                outln!("Result: completed; no memory errors detected.");
            }
            outln!("This run does not prove that RAM has no faults. Test longer for confidence.");
            0
        }
        RunOutcome::MemoryError(error) => {
            outln!("Result: MEMORY ERROR DETECTED");
            outln!("Test:     {}", error.test);
            outln!(
                "Offset:   0x{:016x} ({:.2} MB into the allocation)",
                error.offset,
                error.offset as f64 / MIB as f64
            );
            outln!("Expected: 0x{:016x}", error.expected);
            outln!("Read:     0x{:016x}", error.actual);
            if let Some(pattern) = error.pattern {
                outln!("Pattern:  0x{:016x}", pattern);
            }
            outln!("Thread:   {}", error.thread);
            2
        }
        RunOutcome::SetupError(error) => {
            outln!("Result: could not start the test");
            outln!("Error: {}", error.message);
            if error.code != 0 {
                outln!("Windows error code: {}", error.code);
            }
            3
        }
    };
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    #[test]
    fn parses_fixed_run_options() {
        let parsed = parse_args(&args(&[
            "--mb",
            "64",
            "--reserve-mb",
            "128",
            "--threads",
            "4",
            "--seconds",
            "2.5",
        ]))
        .expect("arguments should parse");
        match parsed {
            Action::Run(run) => {
                assert_eq!(run.mode, RunMode::FixedMb(64));
                assert_eq!(run.reserve_mb, 128);
                assert_eq!(run.threads, 4);
                assert_eq!(run.duration, Some(Duration::from_millis(2500)));
            }
            _ => panic!("expected a run action"),
        }
    }

    #[test]
    fn parses_auto_run_defaults() {
        let parsed = parse_args(&args(&["--auto"])).expect("arguments should parse");
        match parsed {
            Action::Run(run) => {
                assert_eq!(run.mode, RunMode::Auto);
                assert_eq!(run.reserve_mb, DEFAULT_RESERVE_MB);
                assert_eq!(run.threads, 0);
                assert!(run.duration.is_none());
            }
            _ => panic!("expected a run action"),
        }
    }

    #[test]
    fn rejects_conflicting_modes_and_limits() {
        assert!(parse_args(&args(&["--auto", "--mb", "1"])).is_err());
        assert!(parse_args(&args(&["--mb", "0"])).is_err());
        assert!(parse_args(&args(&["--threads", "65"])).is_err());
        assert!(parse_args(&args(&["--seconds", "0"])).is_err());
        assert!(parse_args(&args(&["--auto", "surprise"])).is_err());
    }

    #[test]
    fn requires_a_test_size() {
        assert!(parse_args(&args(&["--seconds", "1"])).is_err());
    }

    #[test]
    fn progress_wraps_at_full_passes() {
        assert_eq!(progress_width(0, 100), (0, 0.0));
        assert_eq!(progress_width(100, 100), (1, 0.0));
        assert_eq!(progress_width(125, 100), (1, 25.0));
        assert_eq!(progress_width(250, 100), (2, 50.0));
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|value| value.to_string_lossy().into_owned())
        .collect();

    if args.is_empty() {
        gui::run();
        return ExitCode::SUCCESS;
    }

    match parse_args(&args) {
        Ok(Action::Help) => {
            prepare_console();
            outln!("{}", usage());
            ExitCode::SUCCESS
        }
        Ok(Action::Version) => {
            prepare_console();
            outln!("Rusty Memtest {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Action::SelfTest) => {
            prepare_console();
            outln!("Running detector self-test...");
            match self_test() {
                Ok(message) => {
                    outln!("Self-test: PASS");
                    outln!("{message}");
                    ExitCode::SUCCESS
                }
                Err(message) => {
                    errln!("Self-test: FAIL");
                    errln!("{message}");
                    ExitCode::from(4)
                }
            }
        }
        Ok(Action::Run(cli)) => ExitCode::from(run_cli(cli)),
        Err(message) => {
            prepare_console();
            errln!("error: {message}");
            errln!();
            errln!("{}", usage());
            ExitCode::from(1)
        }
    }
}
