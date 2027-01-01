//! Synchronous reads from the supervisor's own child only. Never cache a PID or
//! retain a sample across actions, exits or registration changes.
#![allow(unsafe_code)]

use serde_json::{Value, json};
use tokio::process::Child;

pub(super) fn snapshot(child: &mut Child) -> Value {
    // The supervisor exclusively owns and reaps this child. On Unix its PID
    // cannot be recycled between these checks, even if it exits during the read.
    let running = |child: &mut Child| match child.try_wait() {
        Ok(None) => Ok(()),
        Ok(Some(_)) => Err("NotRunning"),
        Err(_) => Err("Unavailable"),
    };
    let result = running(child).and_then(|()| {
        let sample = read(child);
        running(child)?;
        sample
    });
    match result {
        Ok((cpu, resident)) => json!({"status":"Ready", "cpuTimeUs":cpu, "residentBytes":resident}),
        Err(status) => json!({"status":status}),
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn read(child: &Child) -> Result<(u64, u64), &'static str> {
    counters(child).ok_or("Unavailable")
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn read(_: &Child) -> Result<(u64, u64), &'static str> {
    Err("Unsupported")
}

#[cfg(target_os = "macos")]
fn counters(child: &Child) -> Option<(u64, u64)> {
    mac_counters(libc::pid_t::try_from(child.id()?).ok()?)
}

/// CPU time, resident memory and optional cumulative disk I/O for one owned child.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug)]
pub struct ChildUsage {
    /// Cumulative CPU time of the process in microseconds.
    pub cpu_us: u64,
    /// Resident bytes at the instant of sampling.
    pub resident_bytes: u64,
    /// Cumulative disk bytes read and written, if supported by the kernel.
    pub disk_io: Option<(u64, u64)>,
}

/// Sample only the supplied native child. Its supervisor must own all waits.
/// The kernel cannot recycle the PID between the two liveness checks.
#[cfg(target_os = "macos")]
pub fn child_usage(child: &mut std::process::Child) -> Option<ChildUsage> {
    if child.try_wait().ok()?.is_some() {
        return None;
    }
    let pid = libc::pid_t::try_from(child.id()).ok()?;
    let (cpu_us, resident_bytes) = mac_counters(pid)?;
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::uninit();
    // SAFETY: RUSAGE_INFO_V2 selects exactly the supplied output struct. The
    // kernel never retains the pointer. Only read it after a successful call.
    let disk_io = unsafe {
        if libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, info.as_mut_ptr().cast()) == 0 {
            let data = info.assume_init();
            Some((data.ri_diskio_bytesread, data.ri_diskio_byteswritten))
        } else {
            None
        }
    };
    child.try_wait().ok()?.is_none().then_some(ChildUsage {
        cpu_us,
        resident_bytes,
        disk_io,
    })
}

#[cfg(target_os = "macos")]
#[allow(deprecated)] // libc still exports the Darwin timebase ABI.
fn mac_counters(pid: libc::pid_t) -> Option<(u64, u64)> {
    use std::mem::MaybeUninit;
    let mut task = MaybeUninit::<libc::proc_taskinfo>::uninit();
    let size = libc::c_int::try_from(size_of::<libc::proc_taskinfo>()).ok()?;
    let mut timebase = libc::mach_timebase_info { numer: 0, denom: 0 };
    // SAFETY: PROC_PIDTASKINFO fills precisely proc_taskinfo. Only read a
    // complete result. The kernel borrows both output buffers synchronously.
    let task = unsafe {
        if libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTASKINFO,
            0,
            task.as_mut_ptr().cast(),
            size,
        ) != size
            || libc::mach_timebase_info(&raw mut timebase) != 0
            || timebase.numer == 0
        {
            return None;
        }
        task.assume_init()
    };
    // Darwin reports Mach ticks. The timebase converts them to nanoseconds.
    let ticks = u128::from(task.pti_total_user) + u128::from(task.pti_total_system);
    let nanos = (ticks * u128::from(timebase.numer)).checked_div(u128::from(timebase.denom))?;
    Some((u64::try_from(nanos / 1_000).ok()?, task.pti_resident_size))
}

#[cfg(target_os = "linux")]
fn counters(child: &Child) -> Option<(u64, u64)> {
    use std::io::Read;
    // proc_pid_stat(5) fits in a single page on the smallest supported system.
    const STAT_LIMIT: u64 = 4096;
    let pid = child.id()?;
    let mut stat = Vec::new();
    std::fs::File::open(format!("/proc/{pid}/stat"))
        .ok()?
        .take(STAT_LIMIT)
        .read_to_end(&mut stat)
        .ok()?;
    // SAFETY: these POSIX sysconf selectors take no additional arguments.
    let (hz, page) = unsafe {
        (
            libc::sysconf(libc::_SC_CLK_TCK),
            libc::sysconf(libc::_SC_PAGESIZE),
        )
    };
    linux_stat(&stat, u64::try_from(hz).ok()?, u64::try_from(page).ok()?)
}

#[cfg(any(target_os = "linux", test))]
fn linux_stat(stat: &[u8], hz: u64, page: u64) -> Option<(u64, u64)> {
    if page == 0 || !stat.ends_with(b"\n") {
        return None;
    }
    // Field 2 (comm) can contain spaces, ')' and non-UTF8 bytes. After its
    // final ')' count from state (3) to utime (14), stime (15) and RSS (24).
    let suffix = &stat[stat.iter().rposition(|byte| *byte == b')')? + 1..];
    let mut fields = std::str::from_utf8(suffix).ok()?.split_ascii_whitespace();
    let user = fields.nth(11)?.parse::<u64>().ok()?;
    let system = fields.next()?.parse::<u64>().ok()?;
    let pages = fields.nth(8)?.parse::<u64>().ok()?;
    let micros = (u128::from(user.checked_add(system)?) * 1_000_000).checked_div(u128::from(hz))?;
    Some((u64::try_from(micros).ok()?, pages.checked_mul(page)?))
}

#[cfg(windows)]
fn counters(child: &Child) -> Option<(u64, u64)> {
    use windows_sys::Win32::{
        Foundation::{FILETIME, HANDLE},
        System::Threading::GetProcessTimes,
    };
    // psapi.h PROCESS_MEMORY_COUNTERS. The optional ProcessStatus bindings
    // aren't enabled. Keep this kernel32 declaration private to the sampler.
    #[repr(C)]
    #[derive(Default)]
    struct MemoryCounters {
        size: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        quotas_and_pagefile: [usize; 6],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn K32GetProcessMemoryInfo(
            process: HANDLE,
            counters: *mut MemoryCounters,
            size: u32,
        ) -> i32;
    }
    let handle = child.raw_handle()?;
    let size = u32::try_from(size_of::<MemoryCounters>()).ok()?;
    let mut memory = MemoryCounters {
        size,
        ..MemoryCounters::default()
    };
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: the borrowed child keeps its process handle open. Both calls write
    // only to the supplied fixed-size output structs and retain no pointers.
    unsafe {
        if GetProcessTimes(
            handle,
            &raw mut created,
            &raw mut exited,
            &raw mut kernel,
            &raw mut user,
        ) == 0
            || K32GetProcessMemoryInfo(handle, &raw mut memory, size) == 0
        {
            return None;
        }
    }
    // FILETIME counts 100 ns intervals.
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Some((
        ticks(kernel).checked_add(ticks(user))? / 10,
        u64::try_from(memory.working_set).ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_stat_uses_the_final_parenthesis_and_checked_units() {
        let stat =
            b"12 (a )\xff b) S 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25\n";
        assert_eq!(linux_stat(stat, 100, 4096), Some((290_000, 98_304)));
        assert_eq!(linux_stat(stat, 0, 4096), None);
        assert_eq!(linux_stat(stat, 100, 0), None);
        assert_eq!(linux_stat(stat, 100, u64::MAX), None);
        assert_eq!(linux_stat(b"12 (truncated) S 4\n", 100, 4096), None);
        assert_eq!(linux_stat(b"12 invalid\n", 100, 4096), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn sample_owned_service_and_stop_at_exit() {
        let mut child = std::process::Command::new("/bin/cat")
            .env_clear()
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let sample = child_usage(&mut child);
        drop(child.stdin.take());
        child.wait().unwrap();
        let stats = sample.unwrap();
        assert!(stats.resident_bytes > 0 && stats.cpu_us > 0);
        assert!(stats.disk_io.is_some());
        assert!(child_usage(&mut child).is_none());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn reaped_child_does_not_return_counters() {
        let mut child = tokio::process::Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(std::process::Stdio::null())
            .env_clear()
            .spawn()
            .unwrap();
        child.wait().await.unwrap();
        assert_eq!(snapshot(&mut child), json!({"status":"NotRunning"}));
    }
}
