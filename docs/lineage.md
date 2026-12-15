# Lineage and the 32-bit wall

Rusty Memtest is the direct descendant of the classic 32-bit Windows memory tester. Before writing the replacement, the original executable was examined to understand exactly what limited it. No original code or branding is used in this project, and the original executable is not included or redistributed.

## The old executable

| Property | Value |
|---|---|
| File size | 40,960 bytes |
| SHA-256 | `5e2d1b0e56095d4d219f3a606e46ce5de3220fdf3cf55a6e405d3946f25792a6` |
| Machine | x86 (32-bit) |
| Subsystem | Windows GUI |
| Linker timestamp | 2019-12-07 01:49:09 UTC |
| Large-address-aware | Yes |
| Framework | MFC42 |

Large-address-aware means the process can use up to 4 GB of user address space on 64-bit Windows instead of the default 2 GB. It does not remove the 32-bit ceiling.

## Where the limit lives

All addresses below are virtual addresses in the 0x400000 image.

### 1. The test-size getter — 0x401610

The function pushes three values (1, 0, 1000) and calls MFC42 ordinal 3095. That call matches `CWnd::GetDlgItemInt(1000, NULL, TRUE)`; 1000 is the dialog control ID, not a default size. The result is handled as follows:

- `0` selects the all-RAM path: `GlobalMemoryStatus` is called at 0x401715 and the available-physical field (`MEMORYSTATUS.dwAvailPhys`) is used directly.
- A non-zero value is converted from MB to bytes after the check at 0x40163C.
- Values above `0x0FA0` (4000) are clamped to 4000 at 0x401647.
- The byte count is then shifted into place at 0x40164C and passed to the allocation object at 0x402060.

So even the manual path deliberately stops at 4000 MB. The all-RAM path has a different problem: it can exceed what a 32-bit process can hold.

### 2. The allocation is split in half — 0x402060

The routine that receives the requested byte count does this:

```text
requested = argument
half = requested >> 1
elements = requested >> 3
call virtual allocator twice, once for each half
store the two pointers in the tester object
```

The two calls are visible at 0x40207C and 0x402086. If the first returns a null pointer, the function returns 1. If the second fails, it frees the first and returns 2.

The tester is not simply asking Windows for one block of RAM. It needs **two equal contiguous blocks**. That makes the 32-bit problem worse: the process has to fit both halves into the same small user address space.

### 3. The raw allocator — 0x402C80

The small function at 0x402C80 is the virtual method called above. It stores a timestamp and then calls `VirtualAlloc` through the import at 0x40401C with:

```text
lpAddress       = NULL
flAllocationType = 0x101000   ; MEM_COMMIT | MEM_RESERVE
flProtect        = 4          ; PAGE_READWRITE
```

That is a normal private, contiguous commit. On 32-bit Windows, a request for a large contiguous range can fail well before all free physical RAM is used. The classic limit message at 0x406528 says as much: Windows limits contiguous allocations to roughly 2–3.5 GB.

### 4. The failure message — 0x4016B7

The error dialog is built from the format string at 0x4066BC:

```text
Could not allocate %i MB
```

The branch at 0x4016E7 chooses between a rare-allocation-failure explanation and the "Windows limits contiguous RAM" explanation, then adds advice to run more copies with smaller sizes. That advice is the reason the old tool needs multiple manual instances on machines with lots of RAM.

## Why patching one constant is not enough

Raising the 4000 MB clamp does not create address space. Even with large-address awareness:

- A 32-bit process has at most 4 GB of user address space.
- The test needs two equal contiguous halves.
- The all-RAM path already passes all available physical memory into that same 32-bit allocator.
- On a 48 GB machine, no 32-bit process can hold all free RAM in private memory at once, regardless of the clamp.

A real fix needs a 64-bit address space, one allocation rather than two contiguous halves, and workers that can cover all logical CPUs without launching extra copies.

## What Rusty Memtest changes

- **64-bit process.** `x86_64`, so the user address space is no longer the limit.
- **One allocation.** A single `VirtualAlloc(NULL, target, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE)` asks for all free RAM less a Windows reserve.
- **Auto target.** The target is `min(available physical - reserve, available commit - 256 MB)`, rounded down to 8 bytes. The default reserve is 512 MB.
- **All cores.** The allocation is split into disjoint slices, one per logical CPU (up to 64).
- **Same test-first workflow.** Address, checkerboard, walking-bit, random, moving-inversion, block-copy, and decay tests run in rounds until stopped or a mismatch is found.
- **Guided error handling.** The first mismatch stops all workers, records the expected and read values, writes a report, and tells the user what to do next.

The 32-bit binary's constraint is not a licensing check and not a hidden setting. It is an architectural limit, which is why the descendant is a rewrite rather than a patched copy.
