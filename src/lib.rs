//! Core engine for Rusty Memtest.
//!
//! The engine allocates one large private commit with `VirtualAlloc` and runs
//! destructive pattern tests across it in parallel. On 64-bit Windows the
//! address space and contiguous-allocation limits that constrain the classic
//! 32-bit memory tester no longer apply.

use std::ffi::c_void;
use std::io;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const MIB: u64 = 1024 * 1024;
pub const GIB: u64 = 1024 * MIB;
pub const DEFAULT_RESERVE_MB: u64 = 512;

const COMMIT_HEADROOM: u64 = 256 * MIB;
const MIN_ALLOCATION: u64 = MIB;
const CHUNK_BYTES: usize = MIB as usize;
const MAX_THREADS: usize = 64;
const MIN_SEGMENT: usize = MIB as usize;

/// Number of verification passes performed by one full test round.
///
/// The round is: address, eight solid/checker patterns, walking bit, random,
/// moving inversion (two passes), block copy, and decay.
pub const TESTS_PER_ROUND: u64 = 15;

const MEM_COMMIT: u32 = 0x0000_1000;
const MEM_RESERVE: u32 = 0x0000_2000;
const MEM_RELEASE: u32 = 0x0000_8000;
const PAGE_READWRITE: u32 = 0x04;

const PHASE_ALLOCATING: u32 = 1;
const PHASE_TESTING: u32 = 2;
const PHASE_DONE: u32 = 3;

#[repr(C)]
struct MemoryStatusExRaw {
    dw_length: u32,
    dw_memory_load: u32,
    ull_total_phys: u64,
    ull_avail_phys: u64,
    ull_total_page_file: u64,
    ull_avail_page_file: u64,
    ull_total_virtual: u64,
    ull_avail_virtual: u64,
    ull_avail_extended_virtual: u64,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusExRaw) -> i32;
    fn VirtualAlloc(address: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    fn VirtualFree(address: *mut c_void, size: usize, kind: u32) -> i32;
    fn GetLastError() -> u32;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MemoryInfo {
    pub total_phys: u64,
    pub avail_phys: u64,
    pub total_commit: u64,
    pub avail_commit: u64,
}

pub fn memory_info() -> MemoryInfo {
    let mut raw: MemoryStatusExRaw = unsafe { std::mem::zeroed() };
    raw.dw_length = std::mem::size_of::<MemoryStatusExRaw>() as u32;
    let ok = unsafe { GlobalMemoryStatusEx(&mut raw) };
    if ok == 0 {
        return MemoryInfo::default();
    }
    MemoryInfo {
        total_phys: raw.ull_total_phys,
        avail_phys: raw.ull_avail_phys,
        total_commit: raw.ull_total_page_file,
        avail_commit: raw.ull_avail_page_file,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    /// Use all free physical RAM Windows will let a process commit, less reserve.
    Auto,
    /// Test this many MB, even if it means Windows may page other processes.
    FixedMb(u64),
}

#[derive(Clone, Debug)]
pub struct RunOptions {
    pub mode: RunMode,
    pub reserve_mb: u64,
    /// Zero means use logical processor count.
    pub threads: usize,
    /// Stop cleanly after this much testing time. Allocation time is excluded.
    pub duration: Option<Duration>,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            mode: RunMode::Auto,
            reserve_mb: DEFAULT_RESERVE_MB,
            threads: 0,
            duration: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SetupError {
    pub message: String,
    pub code: u32,
}

#[derive(Clone, Debug)]
pub struct MemoryError {
    pub test: &'static str,
    /// Byte offset from the start of the allocated region.
    pub offset: u64,
    pub expected: u64,
    pub actual: u64,
    pub pattern: Option<u64>,
    pub thread: u32,
}

#[derive(Clone, Debug)]
pub enum RunOutcome {
    Completed,
    SetupError(SetupError),
    MemoryError(MemoryError),
}

pub struct RunShared {
    pub stop: AtomicBool,
    pub phase: AtomicU32,
    pub finished: AtomicBool,
    pub work: AtomicU64,
    pub pass_bytes: AtomicU64,
    pub target_bytes: AtomicU64,
    pub allocated_bytes: AtomicU64,
    pub reserve_bytes: AtomicU64,
    pub threads: AtomicU32,
    pub error: Mutex<Option<MemoryError>>,
    pub setup_error: Mutex<Option<SetupError>>,
}

impl RunShared {
    pub fn new() -> Self {
        Self {
            stop: AtomicBool::new(false),
            phase: AtomicU32::new(PHASE_ALLOCATING),
            finished: AtomicBool::new(false),
            work: AtomicU64::new(0),
            pass_bytes: AtomicU64::new(0),
            target_bytes: AtomicU64::new(0),
            allocated_bytes: AtomicU64::new(0),
            reserve_bytes: AtomicU64::new(0),
            threads: AtomicU32::new(0),
            error: Mutex::new(None),
            setup_error: Mutex::new(None),
        }
    }

    pub fn phase(&self) -> u32 {
        self.phase.load(Ordering::Acquire)
    }

    pub fn error_snapshot(&self) -> Option<MemoryError> {
        lock_unpoison(&self.error).clone()
    }

    pub fn setup_error_snapshot(&self) -> Option<SetupError> {
        lock_unpoison(&self.setup_error).clone()
    }

    pub fn outcome(&self) -> RunOutcome {
        if let Some(error) = self.error_snapshot() {
            return RunOutcome::MemoryError(error);
        }
        if let Some(error) = self.setup_error_snapshot() {
            return RunOutcome::SetupError(error);
        }
        RunOutcome::Completed
    }
}

impl Default for RunShared {
    fn default() -> Self {
        Self::new()
    }
}

pub struct RunSession {
    pub shared: Arc<RunShared>,
    join: Option<JoinHandle<()>>,
}

impl RunSession {
    pub fn start(options: RunOptions) -> Self {
        let shared = Arc::new(RunShared::new());
        let worker_shared = Arc::clone(&shared);
        let join = std::thread::Builder::new()
            .name("memory-test-controller".into())
            .spawn(move || worker(options, worker_shared))
            .ok();
        if join.is_none() {
            *lock_unpoison(&shared.setup_error) = Some(SetupError {
                message: "could not start the controller thread".into(),
                code: 0,
            });
            shared.phase.store(PHASE_DONE, Ordering::Release);
            shared.finished.store(true, Ordering::Release);
        }
        Self { shared, join }
    }

    pub fn is_finished(&self) -> bool {
        self.shared.finished.load(Ordering::Acquire)
    }

    pub fn join(&mut self) {
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }

    pub fn finish(mut self) -> RunOutcome {
        self.join();
        self.shared.outcome()
    }
}

fn lock_unpoison<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The byte count the engine intends to allocate for these options.
pub fn planned_target(options: &RunOptions) -> u64 {
    compute_target(options)
}

/// Human-readable binary size, for UI and CLI output.
pub fn format_bytes(bytes: u64) -> String {
    if bytes >= GIB {
        format!("{:.1} GB", bytes as f64 / GIB as f64)
    } else if bytes >= MIB {
        format!("{:.1} MB", bytes as f64 / MIB as f64)
    } else {
        format!("{bytes} bytes")
    }
}

fn compute_target(options: &RunOptions) -> u64 {
    let target = match options.mode {
        RunMode::FixedMb(mb) => mb.saturating_mul(MIB),
        RunMode::Auto => {
            let info = memory_info();
            let reserve = options.reserve_mb.saturating_mul(MIB);
            let physical = info.avail_phys.saturating_sub(reserve);
            let commit = info.avail_commit.saturating_sub(COMMIT_HEADROOM);
            physical.min(commit)
        }
    };
    target & !7
}

fn allocate_largest_fit(target: u64) -> (*mut u8, usize, u32) {
    let mut attempt = target & !7;
    if attempt == 0 {
        return (ptr::null_mut(), 0, 0);
    }
    loop {
        let raw = unsafe {
            VirtualAlloc(
                ptr::null_mut(),
                attempt as usize,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        };
        if !raw.is_null() {
            return (raw.cast::<u8>(), attempt as usize, 0);
        }
        let error = unsafe { GetLastError() };
        if attempt <= MIN_ALLOCATION {
            return (ptr::null_mut(), 0, error);
        }
        let step = (attempt / 20).max(16 * MIB);
        let mut next = attempt.saturating_sub(step) & !7;
        if next < MIN_ALLOCATION {
            next = MIN_ALLOCATION;
        }
        if next >= attempt {
            return (ptr::null_mut(), 0, error);
        }
        attempt = next;
    }
}

struct Allocation {
    ptr: *mut u8,
    len: usize,
}

impl Allocation {
    fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for Allocation {
    fn drop(&mut self) {
        unsafe {
            VirtualFree(self.ptr.cast::<c_void>(), 0, MEM_RELEASE);
        }
    }
}

fn finish_worker(shared: &RunShared) {
    shared.phase.store(PHASE_DONE, Ordering::Release);
    shared.finished.store(true, Ordering::Release);
}

fn worker(options: RunOptions, shared: Arc<RunShared>) {
    shared.phase.store(PHASE_ALLOCATING, Ordering::Release);
    let target = compute_target(&options);
    shared.target_bytes.store(target, Ordering::Release);
    let reserve_bytes = match options.mode {
        RunMode::Auto => options.reserve_mb.saturating_mul(MIB),
        RunMode::FixedMb(_) => 0,
    };
    shared.reserve_bytes.store(reserve_bytes, Ordering::Release);

    if target < MIN_ALLOCATION {
        *lock_unpoison(&shared.setup_error) = Some(SetupError {
            message: if target == 0 {
                "Windows reports no usable free RAM (or no commit headroom).".into()
            } else {
                "Less than 1 MB is available to test.".into()
            },
            code: 0,
        });
        finish_worker(&shared);
        return;
    }

    let (ptr, allocated, last_error) = allocate_largest_fit(target);
    if ptr.is_null() || allocated < MIN_ALLOCATION as usize {
        let os_message = if last_error == 0 {
            String::new()
        } else {
            io::Error::from_raw_os_error(last_error as i32).to_string()
        };
        *lock_unpoison(&shared.setup_error) = Some(SetupError {
            message: if os_message.is_empty() {
                "VirtualAlloc could not allocate the requested memory.".into()
            } else {
                format!("VirtualAlloc could not allocate the requested memory: {os_message}")
            },
            code: last_error,
        });
        finish_worker(&shared);
        return;
    }

    let mut allocation = Allocation {
        ptr,
        len: allocated,
    };
    shared
        .allocated_bytes
        .store(allocated as u64, Ordering::Release);

    if shared.stop.load(Ordering::Acquire) {
        drop(allocation);
        finish_worker(&shared);
        return;
    }

    let threads = resolve_threads(allocated, options.threads);
    shared.threads.store(threads as u32, Ordering::Release);
    let pass_bytes = (allocated as u64).saturating_mul(TESTS_PER_ROUND);
    shared.pass_bytes.store(pass_bytes, Ordering::Release);
    shared.phase.store(PHASE_TESTING, Ordering::Release);

    let deadline = options.duration.map(|duration| Instant::now() + duration);
    let buffer = allocation.as_mut_slice();
    run_parallel_tests(buffer, threads, &shared, deadline);

    drop(allocation);
    finish_worker(&shared);
}

fn resolve_threads(len: usize, requested: usize) -> usize {
    let logical = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1);
    let wanted = if requested == 0 { logical } else { requested };
    let max_by_size = (len / MIN_SEGMENT).max(1);
    wanted.clamp(1, MAX_THREADS).min(max_by_size).max(1)
}

fn run_parallel_tests(
    buffer: &mut [u8],
    threads: usize,
    shared: &RunShared,
    deadline: Option<Instant>,
) {
    let len = buffer.len();
    let threads = threads.max(1).min(len.max(1));
    let segment = (len / threads) & !63;
    let segment = if segment == 0 { len } else { segment };
    let base = buffer.as_mut_ptr();

    std::thread::scope(|scope| {
        for thread_index in 0..threads {
            let start = thread_index * segment;
            let end = if thread_index + 1 == threads {
                len
            } else {
                start + segment
            };
            if start >= len {
                break;
            }
            let pointer = unsafe { base.add(start) } as usize;
            let length = end - start;
            let offset = start as u64;
            let virtual_base = pointer as u64;
            scope.spawn(move || {
                let slice = unsafe { std::slice::from_raw_parts_mut(pointer as *mut u8, length) };
                let context = Context {
                    shared,
                    thread: thread_index as u32,
                    global_offset: offset,
                    va_base: virtual_base,
                    deadline,
                };
                run_worker_slice(slice, &context);
            });
        }
    });
}

struct Context<'a> {
    shared: &'a RunShared,
    thread: u32,
    global_offset: u64,
    va_base: u64,
    deadline: Option<Instant>,
}

impl Context<'_> {
    fn should_stop(&self) -> bool {
        if self.shared.stop.load(Ordering::Relaxed) {
            return true;
        }
        match self.deadline {
            Some(deadline) => Instant::now() >= deadline,
            None => false,
        }
    }

    fn add_work(&self, bytes: u64) {
        self.shared.work.fetch_add(bytes, Ordering::Relaxed);
    }

    fn record_error(
        &self,
        test: &'static str,
        offset: u64,
        expected: u64,
        actual: u64,
        pattern: Option<u64>,
    ) {
        let error = MemoryError {
            test,
            offset,
            expected,
            actual,
            pattern,
            thread: self.thread,
        };
        {
            let mut slot = lock_unpoison(&self.shared.error);
            if slot.is_none() {
                *slot = Some(error);
            }
        }
        self.shared.stop.store(true, Ordering::Release);
    }
}

fn run_worker_slice(slice: &mut [u8], context: &Context<'_>) {
    let mut round = 0u64;
    while !context.should_stop() {
        if !run_round(slice, context, round) {
            break;
        }
        round = round.wrapping_add(1);
    }
}

fn run_round(slice: &mut [u8], context: &Context<'_>, round: u64) -> bool {
    if !test_address(slice, context) {
        return false;
    }
    for pattern in PATTERNS {
        if !test_solid(slice, context, "solid/checkerboard", pattern) {
            return false;
        }
    }
    if !test_walking(slice, context, round) {
        return false;
    }
    if !test_random(slice, context, round) {
        return false;
    }
    if !test_moving_inversion(slice, context, round) {
        return false;
    }
    if !test_copy(slice, context) {
        return false;
    }
    if !test_decay(slice, context, round) {
        return false;
    }
    true
}

const PATTERNS: [u64; 8] = [
    0x5555_5555_5555_5555,
    0xAAAA_AAAA_AAAA_AAAA,
    0x0000_0000_0000_0000,
    0xFFFF_FFFF_FFFF_FFFF,
    0x3333_3333_3333_3333,
    0xCCCC_CCCC_CCCC_CCCC,
    0x0F0F_0F0F_0F0F_0F0F,
    0xF0F0_F0F0_F0F0_F0F0,
];

fn mix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

fn address_pattern(virtual_address: u64, seed: u64) -> u64 {
    mix64(virtual_address ^ seed)
}

fn write_pass<F>(slice: &mut [u8], context: &Context<'_>, expected: F) -> bool
where
    F: Fn(usize) -> u64,
{
    let len = slice.len();
    let mut chunk_start = 0usize;
    while chunk_start < len {
        if context.should_stop() {
            return false;
        }
        let chunk_end = (chunk_start + CHUNK_BYTES).min(len);
        let base = unsafe { slice.as_mut_ptr().add(chunk_start) };
        let mut offset = 0usize;
        while offset + 8 <= chunk_end - chunk_start {
            let value = expected(chunk_start + offset);
            unsafe {
                ptr::write_volatile(base.add(offset).cast::<u64>(), value);
            }
            offset += 8;
        }
        chunk_start = chunk_end;
    }
    true
}

fn verify_pass<F>(
    slice: &[u8],
    context: &Context<'_>,
    test: &'static str,
    pattern: Option<u64>,
    expected: F,
) -> bool
where
    F: Fn(usize) -> u64,
{
    let len = slice.len();
    let mut chunk_start = 0usize;
    while chunk_start < len {
        if context.should_stop() {
            return false;
        }
        let chunk_end = (chunk_start + CHUNK_BYTES).min(len);
        let base = unsafe { slice.as_ptr().add(chunk_start) };
        let mut offset = 0usize;
        while offset + 8 <= chunk_end - chunk_start {
            let expected_value = expected(chunk_start + offset);
            let actual = unsafe { ptr::read_volatile(base.add(offset).cast::<u64>()) };
            if actual != expected_value {
                let difference = actual ^ expected_value;
                let byte_in_word = (difference.trailing_zeros() / 8) as usize;
                let local_offset = chunk_start + offset + byte_in_word;
                context.record_error(
                    test,
                    context.global_offset + local_offset as u64,
                    expected_value,
                    actual,
                    pattern,
                );
                return false;
            }
            offset += 8;
        }
        context.add_work((chunk_end - chunk_start) as u64);
        chunk_start = chunk_end;
    }
    true
}

fn test_address(slice: &mut [u8], context: &Context<'_>) -> bool {
    let virtual_base = context.va_base;
    if !write_pass(slice, context, |offset| {
        address_pattern(virtual_base + offset as u64, 0)
    }) {
        return false;
    }
    verify_pass(slice, context, "address", None, |offset| {
        address_pattern(virtual_base + offset as u64, 0)
    })
}

fn test_solid(slice: &mut [u8], context: &Context<'_>, test: &'static str, pattern: u64) -> bool {
    if !write_pass(slice, context, |_| pattern) {
        return false;
    }
    verify_pass(slice, context, test, Some(pattern), |_| pattern)
}

fn test_walking(slice: &mut [u8], context: &Context<'_>, round: u64) -> bool {
    let pattern = 1u64 << (round % 64);
    if !write_pass(slice, context, |_| pattern) {
        return false;
    }
    verify_pass(slice, context, "walking bit", Some(pattern), |_| pattern)
}

fn test_random(slice: &mut [u8], context: &Context<'_>, round: u64) -> bool {
    let seed = mix64(round ^ 0xD1B5_4A32_D192_ED03);
    let virtual_base = context.va_base;
    if !write_pass(slice, context, |offset| {
        address_pattern(virtual_base + offset as u64, seed)
    }) {
        return false;
    }
    verify_pass(slice, context, "random pattern", None, |offset| {
        address_pattern(virtual_base + offset as u64, seed)
    })
}

fn test_moving_inversion(slice: &mut [u8], context: &Context<'_>, round: u64) -> bool {
    let seed = mix64(round ^ 0x94D0_49BB_1331_11EB);
    let virtual_base = context.va_base;
    if !write_pass(slice, context, |offset| {
        address_pattern(virtual_base + offset as u64, seed)
    }) {
        return false;
    }
    if !verify_pass(slice, context, "moving inversion", None, |offset| {
        address_pattern(virtual_base + offset as u64, seed)
    }) {
        return false;
    }
    if !write_pass(slice, context, |offset| {
        !address_pattern(virtual_base + offset as u64, seed)
    }) {
        return false;
    }
    verify_pass(slice, context, "moving inversion", None, |offset| {
        !address_pattern(virtual_base + offset as u64, seed)
    })
}

fn test_copy(slice: &mut [u8], context: &Context<'_>) -> bool {
    let len = slice.len();
    let middle = (len / 2) & !7;
    if middle < 8 || middle * 2 > len {
        return true;
    }
    let virtual_base = context.va_base;
    let (source, destination) = slice.split_at_mut(middle);
    if !write_pass(source, context, |offset| {
        address_pattern(virtual_base + offset as u64, 0)
    }) {
        return false;
    }
    if !write_pass(destination, context, |offset| {
        !address_pattern(virtual_base + middle as u64 + offset as u64, 0)
    }) {
        return false;
    }
    if context.should_stop() {
        return false;
    }
    unsafe {
        ptr::copy_nonoverlapping(source.as_ptr(), destination.as_mut_ptr(), middle);
    }
    if !verify_pass(source, context, "block copy", None, |offset| {
        address_pattern(virtual_base + offset as u64, 0)
    }) {
        return false;
    }
    verify_pass(destination, context, "block copy", None, |offset| {
        address_pattern(virtual_base + offset as u64, 0)
    })
}

fn test_decay(slice: &mut [u8], context: &Context<'_>, round: u64) -> bool {
    let seed = mix64(round ^ 0xA5A5_5A5A_1234_5678);
    let virtual_base = context.va_base;
    if !write_pass(slice, context, |offset| {
        address_pattern(virtual_base + offset as u64, seed)
    }) {
        return false;
    }
    if context.should_stop() {
        return false;
    }
    std::thread::sleep(Duration::from_millis(120));
    if context.should_stop() {
        return false;
    }
    verify_pass(slice, context, "decay/retention", None, |offset| {
        address_pattern(virtual_base + offset as u64, seed)
    })
}

/// Allocate a small buffer, run every pattern test once, inject a fault, and
/// verify that the detector reports the exact failing byte.
pub fn self_test() -> Result<String, String> {
    let target = 8 * MIB;
    let (ptr, allocated, code) = allocate_largest_fit(target);
    if ptr.is_null() || allocated < target as usize {
        return Err(format!("selftest allocation failed (Windows error {code})"));
    }
    let mut allocation = Allocation {
        ptr,
        len: allocated,
    };
    let shared = RunShared::new();
    shared.pass_bytes.store(
        (allocated as u64).saturating_mul(TESTS_PER_ROUND),
        Ordering::Relaxed,
    );
    let context = Context {
        shared: &shared,
        thread: 0,
        global_offset: 0,
        va_base: ptr as u64,
        deadline: None,
    };
    let slice = allocation.as_mut_slice();
    if !run_round(slice, &context, 0) {
        return Err("selftest pattern round reported a false failure".into());
    }
    if let Some(error) = shared.error_snapshot() {
        return Err(format!(
            "selftest false positive: {} at offset 0x{:x}",
            error.test, error.offset
        ));
    }

    const PROBE: u64 = 0xA5A5_5A5A_C33C_6996;
    if !write_pass(slice, &context, |_| PROBE) {
        return Err("selftest probe write was interrupted".into());
    }
    if !verify_pass(slice, &context, "selftest", Some(PROBE), |_| PROBE) {
        return Err("selftest reported a failure in clean memory".into());
    }
    let fault_offset = 12345usize;
    shared.stop.store(false, Ordering::Release);
    unsafe {
        let byte = slice.as_mut_ptr().add(fault_offset);
        *byte ^= 0x80;
    }
    let detected = !verify_pass(slice, &context, "selftest", Some(PROBE), |_| PROBE);
    let error = shared.error_snapshot();
    match (detected, error) {
        (true, Some(error))
            if error.test == "selftest"
                && error.offset == fault_offset as u64
                && error.expected == PROBE =>
        {
            Ok(format!(
                "detector self-test passed: {} MB, fault found at offset 0x{:x}, read 0x{:016x}",
                allocated / (MIB as usize),
                fault_offset,
                error.actual
            ))
        }
        (true, Some(error)) => Err(format!(
            "selftest error mismatch: test={}, offset=0x{:x}, read=0x{:016x}",
            error.test, error.offset, error.actual
        )),
        _ => Err("selftest failed to detect an injected single-bit fault".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_test_detects_injected_fault() {
        let message = self_test().expect("detector self-test");
        assert!(message.contains("passed"));
    }

    #[test]
    fn auto_target_leaves_reserve() {
        let info = memory_info();
        if info.total_phys == 0 {
            return;
        }
        let target = compute_target(&RunOptions {
            mode: RunMode::Auto,
            reserve_mb: 512,
            threads: 0,
            duration: None,
        });
        assert!(target <= info.avail_phys.saturating_sub(512 * MIB));
        assert!(target <= info.avail_commit.saturating_sub(COMMIT_HEADROOM));
        assert_eq!(target & 7, 0);
    }

    #[test]
    fn fixed_target_is_honored() {
        let target = compute_target(&RunOptions {
            mode: RunMode::FixedMb(64),
            reserve_mb: 0,
            threads: 0,
            duration: None,
        });
        assert_eq!(target, 64 * MIB);
    }

    #[test]
    fn pattern_functions_are_stable() {
        assert_eq!(mix64(0), mix64(0));
        assert_ne!(address_pattern(0x1000, 0), address_pattern(0x1008, 0));
    }
}
