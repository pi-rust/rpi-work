//! Applied only inside the private worker, before the first input byte is parsed.
#![allow(unsafe_code)]

#[cfg(target_os = "macos")]
pub fn enter() -> bool {
    use std::{
        ffi::{c_char, c_int},
        ptr,
    };
    #[link(name = "sandbox")]
    unsafe extern "C" {
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
        fn sandbox_free_error(error: *mut c_char);
    }
    // dyld and the platform libraries have already initialized. The worker uses
    // inherited pipes for JSON, with no filesystem, network or child access.
    let policy=c"(version 1)(deny default)(allow sysctl-read)(allow file-read* (literal \"/dev/urandom\") (literal \"/dev/random\"))";
    let mut error = ptr::null_mut();
    // SAFETY: the profile is a static C string. Any diagnostic belongs to libsandbox.
    unsafe {
        let result = sandbox_init(policy.as_ptr(), 0, &raw mut error);
        if !error.is_null() {
            sandbox_free_error(error);
        }
        result == 0
    }
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub fn enter() -> bool {
    use libc::{sock_filter, sock_fprog};
    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xc000_003e;
    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xc000_00b7;
    const LOAD_WORD: u16 = 0x20;
    const EQUAL: u16 = 0x15;
    const RETURN: u16 = 0x06;
    let rule = |code, k, jt, jf| sock_filter { code, k, jt, jf };
    // struct seccomp_data begins with the syscall number and audit architecture.
    let mut program = vec![
        rule(LOAD_WORD, 4, 0, 0),
        rule(EQUAL, ARCH, 1, 0),
        rule(RETURN, libc::SECCOMP_RET_KILL_PROCESS, 0, 0),
        rule(LOAD_WORD, 0, 0, 0),
    ];
    for call in [
        libc::SYS_read,
        libc::SYS_write,
        libc::SYS_readv,
        libc::SYS_writev,
        libc::SYS_close,
        libc::SYS_futex,
        libc::SYS_clock_gettime,
        libc::SYS_gettimeofday,
        libc::SYS_getrandom,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_sched_yield,
        libc::SYS_exit,
        libc::SYS_exit_group,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_brk,
        libc::SYS_mmap,
        libc::SYS_mremap,
        libc::SYS_mprotect,
        libc::SYS_munmap,
        libc::SYS_madvise,
    ] {
        program.push(rule(
            EQUAL,
            u32::try_from(call).expect("syscall number"),
            0,
            1,
        ));
        program.push(rule(RETURN, libc::SECCOMP_RET_ALLOW, 0, 0));
    }
    program.push(rule(RETURN, libc::SECCOMP_RET_ERRNO | 1, 0, 0));
    let filters = sock_fprog {
        len: u16::try_from(program.len()).expect("short filter"),
        filter: program.as_mut_ptr(),
    };
    // SAFETY: the kernel copies this program synchronously while its vector is live.
    unsafe {
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
            && libc::syscall(
                libc::SYS_seccomp,
                libc::SECCOMP_SET_MODE_FILTER,
                libc::SECCOMP_FILTER_FLAG_TSYNC,
                &raw const filters,
            ) == 0
    }
}

#[cfg(windows)]
pub fn enter() -> bool {
    use windows_sys::Win32::System::{JobObjects::*, Threading::GetCurrentProcess};
    // SAFETY: this process owns the handle until termination. The kernel copies
    // the fixed-size limits before either stack object goes out of scope.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return false;
        }
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        limits.BasicLimitInformation.ActiveProcessLimit = 1;
        limits.ProcessMemoryLimit = 256 * 1024 * 1024;
        let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                | JOB_OBJECT_UILIMIT_EXITWINDOWS
                | JOB_OBJECT_UILIMIT_GLOBALATOMS
                | JOB_OBJECT_UILIMIT_HANDLES
                | JOB_OBJECT_UILIMIT_READCLIPBOARD
                | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
        };
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            u32::try_from(std::mem::size_of_val(&limits)).expect("job limit size"),
        ) != 0
            && SetInformationJobObject(
                job,
                JobObjectBasicUIRestrictions,
                std::ptr::from_ref(&ui).cast(),
                u32::try_from(std::mem::size_of_val(&ui)).expect("job UI limit size"),
            ) != 0
            && AssignProcessToJobObject(job, GetCurrentProcess()) != 0
    }
}

#[cfg(not(any(
    target_os = "macos",
    windows,
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
)))]
pub fn enter() -> bool {
    false
}
