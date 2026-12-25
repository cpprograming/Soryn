//! Startet den Skript-Prozess und nimmt ihm den Zugriff auf das System.
//!
//! - **Linux:** der Prozess sperrt sich selbst (`lock_down`, seccomp): nur noch
//!   Rechnen, Speicher, Uhr und die schon offenen Leitungen.
//! - **Windows:** er wird von außen in einem AppContainer ohne Rechte
//!   gestartet: keine eigenen Dateien, kein Netz, keine weiteren Programme.
//! - **macOS:** bisher nur die Trennung in zwei Prozesse.

use std::io::{Read, Write};
#[cfg(not(windows))]
use std::path::Path;

#[cfg(windows)]
mod windows;

/// Ein gestarteter Prozess mit den Leitungen zu ihm.
pub struct Confined {
    pub input: Box<dyn Write + Send>,
    pub output: Box<dyn Read + Send>,
    pub process: Process,
}

#[cfg(windows)]
pub use windows::{spawn, Process};

#[cfg(not(windows))]
pub struct Process(std::process::Child);

#[cfg(not(windows))]
impl Process {
    pub fn stop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }

    /// Wartet auf das Ende; `true` bei Erfolg.
    pub fn wait(&mut self) -> bool {
        self.0.wait().is_ok_and(|s| s.success())
    }
}

/// Startet `program` mit fast leerer Umgebung.
#[cfg(not(windows))]
pub fn spawn(program: &Path, args: &[&str]) -> std::io::Result<Confined> {
    use std::process::{Command, Stdio};
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // Die Zeitzone behalten.
    if let Some(zone) = std::env::var_os("TZ") {
        command.env("TZ", zone);
    }
    let mut child = command.spawn()?;
    let pipes = child.stdin.take().zip(child.stdout.take());
    let (input, output) = pipes.ok_or(std::io::ErrorKind::BrokenPipe)?;
    Ok(Confined {
        input: Box::new(input),
        output: Box::new(output),
        process: Process(child),
    })
}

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
