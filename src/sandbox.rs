//! Nimmt dem Skript-Prozess den Zugriff auf das System.
//!
//! Unter Linux erlaubt ein seccomp-Filter nur noch Rechnen, Speicher, Uhr und
//! das Lesen und Schreiben der schon offenen Leitungen; alles andere,
//! besonders Dateien und Netz, wird abgewiesen. Unter Windows und macOS gibt
//! es vorerst nur die Trennung in zwei Prozesse.

/// `Ok(false)`: auf diesem System gibt es noch keine Sperre.
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub fn lock_down() -> Result<bool, String> {
    use seccompiler::{apply_filter, BpfProgram, SeccompAction, SeccompFilter};

    let mut allowed = vec![
        libc::SYS_read,
        libc::SYS_write,
        libc::SYS_readv,
        libc::SYS_writev,
        libc::SYS_close,
        libc::SYS_lseek,
        libc::SYS_fstat,
        libc::SYS_mmap,
        libc::SYS_mprotect,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_madvise,
        libc::SYS_brk,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_futex,
        libc::SYS_sched_yield,
        libc::SYS_clock_gettime,
        libc::SYS_clock_nanosleep,
        libc::SYS_nanosleep,
        libc::SYS_gettimeofday,
        libc::SYS_getrandom,
        libc::SYS_rseq,
        libc::SYS_set_robust_list,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_tgkill,
        libc::SYS_ppoll,
        libc::SYS_exit,
        libc::SYS_exit_group,
    ];
    #[cfg(target_arch = "x86_64")]
    allowed.extend([libc::SYS_poll, libc::SYS_time]);

    let fail = |e: &dyn std::fmt::Display| format!("Abschottung gescheitert: {e}");
    let arch = std::env::consts::ARCH.try_into().map_err(|e| fail(&e))?;
    let filter = SeccompFilter::new(
        allowed.into_iter().map(|call| (call, Vec::new())).collect(),
        SeccompAction::Errno(libc::EPERM as u32),
        SeccompAction::Allow,
        arch,
    )
    .map_err(|e| fail(&e))?;
    let program: BpfProgram = filter.try_into().map_err(|e| fail(&e))?;
    apply_filter(&program).map_err(|e| fail(&e))?;
    Ok(true)
}

#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
pub fn lock_down() -> Result<bool, String> {
    Ok(false)
}

/// Für die Prüfung im Test: was geht nach der Sperre noch?
pub fn probe() -> String {
    let locked = lock_down();
    let file = std::fs::File::open(std::env::current_exe().unwrap_or_default());
    let file = file.is_ok();
    let new_file = std::env::temp_dir().join("soryn-probe");
    let write = std::fs::write(new_file, b"x").is_ok();
    let network = std::net::TcpListener::bind("127.0.0.1:0").is_ok();
    let program = std::process::Command::new("true").status().is_ok();
    format!("gesperrt={locked:?} lesen={file} schreiben={write} netz={network} programm={program}")
}
