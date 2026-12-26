use super::{
    check,
    runtime::{wide, Runtime},
};
use std::{
    env,
    fs::File,
    io,
    mem::{size_of, size_of_val},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{from_ref, null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT},
    Security::{SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES},
    System::{JobObjects::*, Pipes::CreatePipe, Threading::*},
};

pub(super) struct Process {
    handle: OwnedHandle,
    _job: OwnedHandle,
}

impl Process {
    pub(super) fn stop(&self) {
        // SAFETY: A live, owned process handle created below, never reused.
        unsafe {
            TerminateProcess(self.handle.as_raw_handle(), 1);
            WaitForSingleObject(self.handle.as_raw_handle(), 2000);
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.stop();
    }
}

fn job() -> io::Result<OwnedHandle> {
    let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
        BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
            LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
                | JOB_OBJECT_LIMIT_PROCESS_MEMORY,
            ActiveProcessLimit: 1,
            ..Default::default()
        },
        ProcessMemoryLimit: 3usize << 30,
        ..Default::default()
    };
    // SAFETY: unnamed job, transferred to a single owner, and limits match
    // the specified information class and remain live for the duration.
    unsafe {
        let raw = CreateJobObjectW(null(), null());
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(raw);
        check(SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            from_ref(&limits).cast(),
            size_of_val(&limits) as u32,
        ))?;
        Ok(job)
    }
}

fn pipe(parent_reads: bool) -> io::Result<(File, File)> {
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        bInheritHandle: 1,
        ..Default::default()
    };
    // SAFETY: both outputs are valid, newly owned pipe handles on success.
    unsafe {
        let (mut r, mut w) = (null_mut(), null_mut());
        check(CreatePipe(&mut r, &mut w, &attributes, 0))?;
        let files = (File::from_raw_handle(r), File::from_raw_handle(w));
        check(SetHandleInformation(
            if parent_reads { r } else { w },
            HANDLE_FLAG_INHERIT,
            0,
        ))?;
        Ok(files)
    }
}

pub(super) fn launch(runtime: &Runtime) -> io::Result<(Process, File, File)> {
    let job = job()?;
    let (input, writer) = pipe(false)?;
    let (reader, output) = pipe(true)?;
    let handles = [input.as_raw_handle(), output.as_raw_handle()];
    let caps = SECURITY_CAPABILITIES {
        AppContainerSid: runtime.sid(),
        ..Default::default()
    };
    // AppContainer initialization redirects the profile and temp paths. Keep
    // only system paths, never the parent's PATH, model or key variables.
    let mut environment = Vec::new();
    for key in [
        "APPDATA",
        "LOCALAPPDATA",
        "SystemDrive",
        "SystemRoot",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "windir",
    ] {
        if let Some(value) = env::var_os(key) {
            let value = if matches!(
                key,
                "USERPROFILE" | "APPDATA" | "LOCALAPPDATA" | "TEMP" | "TMP"
            ) {
                runtime.dir.join("scratch").into_os_string()
            } else {
                value
            };
            let mut pair = std::ffi::OsString::from(format!("{key}="));
            pair.push(value);
            environment.extend(wide(pair));
        }
    }
    environment.push(0);
    let command = &mut wide("probe.exe -I -B -X utf8 launch.py");
    let executable = wide(runtime.dir.join("sdk/lib/py3-windows-x86_64/probe.exe"));
    let directory = wide(&runtime.dir);
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: list storage is pointer-aligned. SID, handles, attributes, and
    // buffers outlive CreateProcessW. Only the two pipe ends are inherited.
    unsafe {
        let mut size = 0;
        InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut size);
        let mut buffer = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = buffer.as_mut_ptr().cast();
        check(InitializeProcThreadAttributeList(list, 2, 0, &mut size))?;
        let mut launch = || -> io::Result<()> {
            check(UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
                from_ref(&caps).cast(),
                size_of_val(&caps),
                null_mut(),
                null(),
            ))?;
            check(UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast(),
                size_of_val(&handles),
                null_mut(),
                null(),
            ))?;
            let startup = STARTUPINFOEXW {
                StartupInfo: STARTUPINFOW {
                    cb: size_of::<STARTUPINFOEXW>() as u32,
                    dwFlags: STARTF_USESTDHANDLES,
                    hStdInput: handles[0],
                    hStdOutput: handles[1],
                    hStdError: handles[1],
                    ..Default::default()
                },
                lpAttributeList: list,
            };
            check(CreateProcessW(
                executable.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                1,
                EXTENDED_STARTUPINFO_PRESENT
                    | CREATE_UNICODE_ENVIRONMENT
                    | CREATE_NO_WINDOW
                    | CREATE_SUSPENDED,
                environment.as_ptr().cast(),
                directory.as_ptr(),
                &startup.StartupInfo,
                &mut info,
            ))
        };
        let result = launch();
        DeleteProcThreadAttributeList(list);
        result?;
        // A dropped Process terminates a suspended child on any setup error.
        let process = Process {
            handle: OwnedHandle::from_raw_handle(info.hProcess),
            _job: job,
        };
        let _thread = OwnedHandle::from_raw_handle(info.hThread);
        check(AssignProcessToJobObject(
            process._job.as_raw_handle(),
            info.hProcess,
        ))?;
        if ResumeThread(info.hThread) == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        Ok((process, writer, reader))
    }
}

impl Process {
    pub(super) fn wait(&self, cancelled: &dyn Fn() -> bool) -> io::Result<bool> {
        use std::time::{Duration, Instant};
        use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
        let deadline = Instant::now() + Duration::from_secs(100);
        while Instant::now() < deadline && !cancelled() {
            // SAFETY: the process handle is valid for the life of self.
            match unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 50) } {
                WAIT_OBJECT_0 => {
                    let mut code = 0;
                    // SAFETY: output buffer is a live u32 until the call returns.
                    check(unsafe { GetExitCodeProcess(self.handle.as_raw_handle(), &mut code) })?;
                    return Ok(code == 0);
                }
                WAIT_TIMEOUT => continue,
                _ => return Err(io::Error::last_os_error()),
            }
        }
        self.stop();
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "回放已取消或超时。",
        ))
    }
}
