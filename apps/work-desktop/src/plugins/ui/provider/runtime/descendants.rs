//! Local, point-in-time totals. Only descend from a child whose wait handle
//! we own. Never signal a discovered PID or retain it between samples.
use std::{
    mem::MaybeUninit,
    process::Child,
    time::{Duration, Instant},
};

const MAX_PROCESSES: usize = 64;
const TIME_BUDGET: Duration = Duration::from_millis(5);

#[derive(Default, Debug)]
pub(in super::super) struct Totals {
    pub processes: usize,
    pub rss: u64,
    pub cpu_us: u64,
    pub read: u64,
    pub written: u64,
}

#[derive(PartialEq, Eq)]
struct Identity {
    pid: i32,
    parent: u32,
    uid: u32,
    started: (u64, u64),
}
fn identity(pid: i32) -> Option<Identity> {
    if pid <= 0 {
        return None;
    }
    let mut info = MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = i32::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: the flavor matches the allocated output and only a complete
    // kernel response is read. No command or path data is used.
    let info = unsafe {
        if libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        ) != size
        {
            return None;
        }
        info.assume_init()
    };
    (info.pbi_pid == pid as u32).then_some(Identity {
        pid,
        parent: info.pbi_ppid,
        uid: info.pbi_uid,
        started: (info.pbi_start_tvsec, info.pbi_start_tvusec),
    })
}
#[allow(deprecated)] // Darwin timebase ABI, as in work-host child_usage.
fn read_counters(pid: i32, totals: &mut Totals) -> Option<()> {
    let mut info = MaybeUninit::<libc::rusage_info_v2>::uninit();
    // SAFETY: Darwin fills one rusage_info_v2 on success, retaining no pointer.
    let info = unsafe {
        if libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, info.as_mut_ptr().cast()) != 0 {
            return None;
        }
        info.assume_init()
    };
    let ticks = u128::from(info.ri_user_time) + u128::from(info.ri_system_time);
    let mut timebase = libc::mach_timebase_info { numer: 0, denom: 0 };
    // SAFETY: Darwin borrows a pointer to a writable timebase record only during this call.
    if unsafe { libc::mach_timebase_info(&raw mut timebase) } != 0 || timebase.numer == 0 {
        return None;
    }
    let micros =
        (ticks * u128::from(timebase.numer)).checked_div(u128::from(timebase.denom))? / 1000;
    totals.cpu_us = totals.cpu_us.checked_add(u64::try_from(micros).ok()?)?;
    totals.rss = totals.rss.checked_add(info.ri_resident_size)?;
    totals.read = totals.read.checked_add(info.ri_diskio_bytesread)?;
    totals.written = totals.written.checked_add(info.ri_diskio_byteswritten)?;
    totals.processes += 1;
    Some(())
}

pub(super) fn sample(child: &mut Child) -> Option<Totals> {
    bounded_sample(child, MAX_PROCESSES, TIME_BUDGET)
}
fn bounded_sample(child: &mut Child, limit: usize, budget: Duration) -> Option<Totals> {
    if !(1..=MAX_PROCESSES).contains(&limit) || child.try_wait().ok()?.is_some() {
        return None;
    }
    let started = Instant::now();
    let mut tree = vec![identity(i32::try_from(child.id()).ok()?)?];
    let mut totals = Totals::default();
    // One spare entry makes truncation detectable. libproc returns a PID
    // count, whereas the size argument is measured in bytes.
    let mut buffer = [0_i32; MAX_PROCESSES + 1];
    while totals.processes < tree.len() {
        if started.elapsed() >= budget {
            return None;
        }
        let parent = &tree[totals.processes];
        let pid = parent.pid;
        if identity(pid)?.ne(parent) {
            return None;
        }
        read_counters(pid, &mut totals)?;
        // SAFETY: the array holds exactly the supplied byte count and is
        // borrowed synchronously. Reject negative or truncated results.
        let count = usize::try_from(unsafe {
            libc::proc_listchildpids(pid, buffer.as_mut_ptr().cast(), size_of_val(&buffer) as i32)
        })
        .ok()?;
        if count > limit - tree.len() || identity(pid)?.ne(parent) {
            return None;
        }
        for &id in &buffer[..count] {
            if tree.iter().any(|entry| entry.pid == id) {
                return None;
            }
            let entry = identity(id)?;
            if entry.parent != pid as u32 || entry.uid != tree[0].uid {
                return None;
            }
            tree.push(entry);
        }
    }
    // Revalidate leaves first. A disappearing ancestor, changed owner or PID
    // reuse invalidates the whole sample instead of reporting a partial total.
    for entry in tree.iter().rev() {
        if started.elapsed() >= budget || identity(entry.pid)?.ne(entry) {
            return None;
        }
    }
    child.try_wait().ok()?.is_none().then_some(totals)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        process::{Command, Stdio},
    };
    #[test]
    fn only_the_owned_tree_is_sampled_and_exit_invalidates_it() {
        let mut child = Command::new("/bin/sh")
            .args(["-c", "/bin/sh -c '/bin/cat; :'; :"])
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(b"ok").unwrap();
        let mut line = [0; 2];
        child
            .stdout
            .as_mut()
            .unwrap()
            .read_exact(&mut line)
            .unwrap();
        assert_eq!(&line, b"ok");
        assert!(bounded_sample(&mut child, 1, TIME_BUDGET).is_none());
        assert!(bounded_sample(&mut child, MAX_PROCESSES, Duration::ZERO).is_none());
        let direct = work_host::plugins::background::child_usage(&mut child).unwrap();
        let totals = (0..5)
            .find_map(|_| sample(&mut child))
            .expect("live child and grandchild");
        drop(input);
        assert!(child.wait().unwrap().success());
        assert_eq!(totals.processes, 3);
        assert!(totals.rss >= direct.resident_bytes);
        assert!(totals.cpu_us >= direct.cpu_us && totals.cpu_us > 0);
        assert!(sample(&mut child).is_none());
    }
}
