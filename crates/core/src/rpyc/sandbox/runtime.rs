//! Grant a fresh capability-free AppContainer read/execute only on a
//! disposable copy. The game's files and restored sources never go here.
use std::{
    env,
    ffi::OsStr,
    fs::{self, File},
    io,
    mem::size_of,
    os::windows::ffi::OsStrExt,
    path::PathBuf,
    ptr::{null, null_mut},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        },
        FreeSid,
        Isolation::{CreateAppContainerProfile, DeleteAppContainerProfile},
        PSID, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::CreateDirectoryW,
};

use super::check;

const FILES: &[&str] = &[
    "python.exe",
    "python313.dll",
    "python313.zip",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "python313._pth",
    "decompiler.zip",
    "worker.py",
];

pub(super) fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

#[cfg(test)]
fn installed() -> io::Result<PathBuf> {
    Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/worker"))
}

#[cfg(not(test))]
fn installed() -> io::Result<PathBuf> {
    let mut root = env::current_exe()?;
    root.pop();
    if root.ends_with("cli") {
        root.pop();
    }
    Ok(root.join("worker"))
}

struct Sid(PSID, Vec<u16>);
impl Drop for Sid {
    fn drop(&mut self) {
        // SAFETY: We own only a newly created profile, never an existing one.
        unsafe {
            FreeSid(self.0);
            DeleteAppContainerProfile(self.1.as_ptr());
        }
    }
}

pub(super) struct Runtime {
    pub(super) dir: PathBuf,
    sid: Sid,
}

impl Runtime {
    pub(super) fn sid(&self) -> PSID {
        self.sid.0
    }

    pub(super) fn prepare() -> io::Result<Self> {
        let source = installed()?;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let name = format!("DropLingo.Worker.{}.{nonce}", std::process::id());
        let dir = env::temp_dir().join(&name);
        let sid = create_directory(&name, &dir)?;
        let runtime = Self { dir, sid };
        for name in FILES {
            let mut reader = File::open(source.join(name))?;
            let mut writer = File::create_new(runtime.dir.join(name))?;
            io::copy(&mut reader, &mut writer)?;
        }
        Ok(runtime)
    }
}

// SAFETY: All strings are NUL-terminated, outputs are used only on success,
// and ACL pointers remain valid until CreateDirectoryW returns.
fn create_directory(name: &str, dir: &std::path::Path) -> io::Result<Sid> {
    unsafe {
        let mut sid = null_mut();
        let name = wide(name);
        let hr = CreateAppContainerProfile(
            name.as_ptr(),
            name.as_ptr(),
            name.as_ptr(),
            null(),
            0,
            &mut sid,
        );
        if hr < 0 {
            return Err(io::Error::from_raw_os_error(hr));
        }
        let sid = Sid(sid, name);
        let mut label = null_mut();
        check(ConvertSidToStringSidW(sid.0, &mut label))?;
        let mut n = 0;
        while *label.add(n) != 0 {
            n += 1;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(label, n));
        LocalFree(label.cast());
        let dacl = wide(format!("D:P(A;OICI;FA;;;OW)(A;OICI;GRGX;;;{text})"));
        let mut descriptor = null_mut();
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            dacl.as_ptr(),
            1,
            &mut descriptor,
            null_mut(),
        ))?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let created = check(CreateDirectoryW(wide(dir).as_ptr(), &attributes));
        LocalFree(descriptor);
        created?;
        Ok(sid)
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        for name in FILES {
            let _ = fs::remove_file(self.dir.join(name));
        }
        let _ = fs::remove_dir(&self.dir);
    }
}
