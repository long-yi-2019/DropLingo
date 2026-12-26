//! A single generic credential scoped to this application's config directory.
use super::Vault;
use std::{io, os::windows::ffi::OsStrExt, path::Path, ptr, slice};
use windows_sys::Win32::{
    Foundation::ERROR_NOT_FOUND,
    Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_MAX_CREDENTIAL_BLOB_SIZE,
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    },
};

pub(super) struct SystemVault {
    target: Vec<u16>,
}

impl SystemVault {
    pub(super) fn new(dir: &Path) -> Self {
        let target = "DropLingo:API:"
            .encode_utf16()
            .chain(dir.as_os_str().encode_wide())
            .chain([0])
            .collect();
        Self { target }
    }
}

impl Vault for SystemVault {
    fn load(&self) -> Option<Vec<u8>> {
        let mut result = ptr::null_mut();
        // SAFETY: the target is NUL-terminated. Windows initializes result on
        // success and owns the blob until it is released with CredFree.
        unsafe {
            if CredReadW(self.target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut result) == 0 {
                return None;
            }
            let blob = (*result).CredentialBlob;
            let len = (*result).CredentialBlobSize;
            let copy = (!blob.is_null() && len <= CRED_MAX_CREDENTIAL_BLOB_SIZE)
                .then(|| slice::from_raw_parts(blob, len as usize).to_vec());
            CredFree(result.cast());
            copy
        }
    }

    fn set(&self, data: Option<&[u8]>) -> Result<(), String> {
        let Some(data) = data else {
            // SAFETY: the target stays valid until this synchronous call returns.
            if unsafe { CredDeleteW(self.target.as_ptr(), CRED_TYPE_GENERIC, 0) } != 0
                || io::Error::last_os_error().raw_os_error() == Some(ERROR_NOT_FOUND as i32)
            {
                return Ok(());
            }
            return Err("无法移除已保存的 API Key，请检查 Windows 凭据管理器。".into());
        };
        if data.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err(
                "地址和密钥过长，无法保存到 Windows 凭据管理器，请取消勾选记住密钥。".into(),
            );
        }
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: self.target.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            CredentialBlob: data.as_ptr().cast_mut(),
            CredentialBlobSize: data.len() as u32,
            ..CREDENTIALW::default()
        };
        // SAFETY: CredWriteW accepts an input-only structure. Both the target
        // and the exact byte range of the blob live through the call.
        if unsafe { CredWriteW(&credential, 0) } == 0 {
            return Err("无法写入 Windows 凭据管理器，请取消勾选记住密钥或检查系统权限。".into());
        }
        Ok(())
    }
}
