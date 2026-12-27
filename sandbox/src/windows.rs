//! Start in einem AppContainer ohne jede Berechtigung.

use super::Confined;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{Error, Result};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    CloseHandle, LocalFree, SetHandleInformation, GENERIC_EXECUTE, GENERIC_READ, HANDLE,
    HANDLE_FLAG_INHERIT, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    GetNamedSecurityInfoW, SetEntriesInAclW, SetNamedSecurityInfoW, EXPLICIT_ACCESS_W,
    GRANT_ACCESS, SE_FILE_OBJECT, TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows_sys::Win32::Security::{
    FreeSid, ACL, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
    SECURITY_CAPABILITIES,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject, DETACHED_PROCESS, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, INFINITE, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

const NAME: &str = "Soryn.Skripte";
/// `PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY` und „keine Kindprozesse“.
const CHILD_POLICY: usize = 0x0002_000E;
static NO_CHILDREN: u32 = 1;

pub struct Process(HANDLE);

// Ein Prozess-Handle darf von jedem Faden benutzt werden.
unsafe impl Send for Process {}

impl Process {
    pub fn stop(&mut self) {
        unsafe {
            TerminateProcess(self.0, 1);
            WaitForSingleObject(self.0, 5000);
        }
    }

    /// Wartet auf das Ende; `true` bei Erfolg.
    pub fn wait(&mut self) -> bool {
        let mut code = 1;
        unsafe {
            WaitForSingleObject(self.0, INFINITE) == WAIT_OBJECT_0
                && GetExitCodeProcess(self.0, &mut code) != 0
                && code == 0
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

fn check(ok: i32) -> Result<()> {
    if ok == 0 {
        Err(Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Die Kennung des Behälters; beim ersten Mal wird er angelegt.
struct Sid(PSID);

impl Sid {
    fn container() -> Result<Sid> {
        let name = wide(NAME);
        let mut sid: PSID = null_mut();
        let created = unsafe {
            CreateAppContainerProfile(
                name.as_ptr(),
                name.as_ptr(),
                name.as_ptr(),
                null(),
                0,
                &mut sid,
            )
        };
        // Schlägt fehl, wenn es ihn schon gibt: dann nur die Kennung holen.
        if created < 0 {
            let found =
                unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid) };
            if found < 0 {
                return Err(Error::from_raw_os_error(found));
            }
        }
        Ok(Sid(sid))
    }
}

impl Drop for Sid {
    fn drop(&mut self) {
        unsafe { FreeSid(self.0) };
    }
}

/// Der Behälter darf die Programmdatei lesen und ausführen. Unter „Programme“
/// darf er das schon; dort scheitert das Ändern ohne Schaden.
fn allow_program(program: &Path, sid: PSID) {
    let path = wide(program);
    unsafe {
        let mut old: *mut ACL = null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
        let read = GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut old,
            null_mut(),
            &mut descriptor,
        );
        if read != 0 {
            return;
        }
        let access = EXPLICIT_ACCESS_W {
            grfAccessPermissions: GENERIC_READ | GENERIC_EXECUTE,
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: 0,
            Trustee: TRUSTEE_W {
                pMultipleTrustee: null_mut(),
                MultipleTrusteeOperation: 0,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                ptstrName: sid.cast(),
            },
        };
        let mut new: *mut ACL = null_mut();
        if SetEntriesInAclW(1, &access, old, &mut new) == 0 {
            SetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                new,
                null(),
            );
            LocalFree(new.cast());
        }
        LocalFree(descriptor);
    }
}

/// Eine Leitung; `ours` wird nicht vererbt. Liefert (unser Ende, das andere).
fn pipe(we_write: bool) -> Result<(File, File)> {
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let (mut read, mut write): (HANDLE, HANDLE) = (null_mut(), null_mut());
    unsafe {
        check(CreatePipe(&mut read, &mut write, &attributes, 0))?;
        let (read, write) = (File::from_raw_handle(read), File::from_raw_handle(write));
        let (ours, theirs) = if we_write {
            (write, read)
        } else {
            (read, write)
        };
        let handle = std::os::windows::io::AsRawHandle::as_raw_handle(&ours);
        check(SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0))?;
        Ok((ours, theirs))
    }
}

/// Startet `program` abgeschottet. `args` dürfen keine Leerzeichen enthalten.
pub fn spawn(program: &Path, args: &[&str]) -> Result<Confined> {
    use std::os::windows::io::AsRawHandle;
    let sid = Sid::container()?;
    allow_program(program, sid.0);
    let (input, child_input) = pipe(true)?;
    let (output, child_output) = pipe(false)?;
    let handles: [HANDLE; 2] = [child_input.as_raw_handle(), child_output.as_raw_handle()];
    let capabilities = SECURITY_CAPABILITIES {
        AppContainerSid: sid.0,
        Capabilities: null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };

    let mut command = format!("\"{}\"", program.display());
    for arg in args {
        command.push(' ');
        command.push_str(arg);
    }
    let mut command = wide(command);
    // Windows benötigt diese Einträge beim Start eines AppContainers und
    // leitet die Profil- und Temp-Pfade auf den Container um.
    let mut environment = Vec::new();
    for name in [
        "APPDATA",
        "LOCALAPPDATA",
        "SystemDrive",
        "SystemRoot",
        "TEMP",
        "TMP",
        "USERPROFILE",
    ] {
        if let Some(value) = std::env::var_os(name) {
            let mut entry = std::ffi::OsString::from(name);
            entry.push("=");
            entry.push(value);
            environment.extend(wide(entry));
        }
    }
    environment.push(0);

    let mut size = 0;
    unsafe { InitializeProcThreadAttributeList(null_mut(), 3, 0, &mut size) };
    // In `u64`, damit die Liste richtig ausgerichtet ist.
    let mut buffer = vec![0u64; size.div_ceil(8)];
    let list = buffer.as_mut_ptr().cast();
    unsafe { check(InitializeProcThreadAttributeList(list, 3, 0, &mut size))? };

    let set = |attribute: usize, value: *const core::ffi::c_void, size: usize| unsafe {
        check(UpdateProcThreadAttribute(
            list,
            0,
            attribute,
            value,
            size,
            null_mut(),
            null(),
        ))
    };
    let started = set(
        PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
        (&raw const capabilities).cast(),
        size_of::<SECURITY_CAPABILITIES>(),
    )
    .and_then(|()| {
        set(
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            handles.as_ptr().cast(),
            size_of_val(&handles),
        )
    })
    .and_then(|()| {
        set(
            CHILD_POLICY,
            (&raw const NO_CHILDREN).cast(),
            size_of::<u32>(),
        )
    })
    .and_then(|()| unsafe {
        let mut startup: STARTUPINFOEXW = std::mem::zeroed();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = handles[0];
        startup.StartupInfo.hStdOutput = handles[1];
        startup.lpAttributeList = list;
        let mut process: PROCESS_INFORMATION = std::mem::zeroed();
        // Die Pipes bleiben verbunden, der AppContainer braucht keine Konsole.
        check(CreateProcessW(
            wide(program).as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT | DETACHED_PROCESS | CREATE_UNICODE_ENVIRONMENT,
            environment.as_ptr().cast(),
            null(),
            &startup.StartupInfo,
            &mut process,
        ))?;
        CloseHandle(process.hThread);
        Ok(process.hProcess)
    });
    unsafe { DeleteProcThreadAttributeList(list) };

    Ok(Confined {
        input: Box::new(input),
        output: Box::new(output),
        process: Process(started?),
    })
}
