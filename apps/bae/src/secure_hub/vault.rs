//! The OS keychain only. Never fall back to a settings file.
use std::io;

#[cfg(target_os = "macos")]
pub fn read(name: &str) -> io::Result<Option<Vec<u8>>> {
    match security_framework::passwords::get_generic_password("BetterEffects.Hub", name) {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.code() == -25300 => Ok(None), // errSecItemNotFound
        Err(error) => Err(io::Error::other(error)),
    }
}

#[cfg(target_os = "macos")]
pub fn write(name: &str, value: &[u8]) -> io::Result<()> {
    security_framework::passwords::set_generic_password("BetterEffects.Hub", name, value)
        .map_err(io::Error::other)
}

#[cfg(windows)]
use windows_sys::Win32::Security::Credentials::*;

#[cfg(windows)]
fn target(name: &str) -> Vec<u16> {
    format!("BetterEffects.Hub/{name}")
        .encode_utf16()
        .chain([0])
        .collect()
}

#[cfg(windows)]
pub fn read(name: &str) -> io::Result<Option<Vec<u8>>> {
    let mut entry = std::ptr::null_mut();
    // SAFETY: name is terminated. Copy the blob before releasing its owner.
    unsafe {
        if CredReadW(target(name).as_ptr(), CRED_TYPE_GENERIC, 0, &mut entry) == 0 {
            let error = io::Error::last_os_error();
            return if error.raw_os_error()
                == Some(windows_sys::Win32::Foundation::ERROR_NOT_FOUND as i32)
            {
                Ok(None)
            } else {
                Err(error)
            };
        }
        let blob = (*entry).CredentialBlob;
        let size = (*entry).CredentialBlobSize as usize;
        let value = if size == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(blob, size).to_vec()
        };
        CredFree(entry.cast());
        Ok(Some(value))
    }
}

#[cfg(windows)]
pub fn write(name: &str, value: &[u8]) -> io::Result<()> {
    let mut name = target(name);
    let entry = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        CredentialBlob: value.as_ptr().cast_mut(),
        CredentialBlobSize: value.len().try_into().map_err(io::Error::other)?,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: CredWrite copies both the live name and the exact blob length.
    if unsafe { CredWriteW(&entry, 0) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
