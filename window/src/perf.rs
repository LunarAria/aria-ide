//! Reads this process's own start time and memory, for the speed targets.

use std::ffi::c_void;

#[repr(C)]
#[derive(Default)]
struct MemoryCounters {
    size: u32,
    page_faults: u32,
    peak_working_set: usize,
    working_set: usize,
    quotas: [usize; 4],
    pagefile: usize,
    peak_pagefile: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn GetProcessTimes(
        process: *mut c_void,
        created: *mut u64,
        exited: *mut u64,
        kernel: *mut u64,
        user: *mut u64,
    ) -> i32;
    fn GetSystemTimePreciseAsFileTime(now: *mut u64);
    fn K32GetProcessMemoryInfo(
        process: *mut c_void,
        counters: *mut MemoryCounters,
        size: u32,
    ) -> i32;
}

/// Milliseconds since Windows created this process.
pub fn since_launch_ms() -> Option<u64> {
    let (mut created, mut exited, mut kernel, mut user, mut now) = (0, 0, 0, 0, 0);
    // SAFETY: every pointer is to a live, 8-byte FILETIME-sized local.
    let ok = unsafe {
        GetSystemTimePreciseAsFileTime(&mut now);
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    // FILETIME counts 100-nanosecond steps.
    (ok != 0).then(|| now.saturating_sub(created) / 10_000)
}

/// Memory in use now, in whole megabytes (Task Manager's working set).
pub fn memory_mb() -> Option<usize> {
    let size = size_of::<MemoryCounters>() as u32;
    let mut counters = MemoryCounters {
        size,
        ..Default::default()
    };
    // SAFETY: the struct matches PROCESS_MEMORY_COUNTERS and carries its size.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (ok != 0).then_some(counters.working_set / (1024 * 1024))
}
