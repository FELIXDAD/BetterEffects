//! Generic credentials private to this user on this computer.
use super::{Error, Keys, SystemKeys};
use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};

fn target(id: &str) -> Vec<u16> {
    format!("BetterEffects/teams/{id}")
        .encode_utf16()
        .chain([0])
        .collect()
}

impl Keys for SystemKeys {
    fn insert(&self, id: &str, secret: &[u8]) -> Result<(), Error> {
        let mut name = target(id);
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            CredentialBlobSize: secret.len().try_into().map_err(|_| Error::Keychain)?,
            CredentialBlob: secret.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: CredWriteW copies the input blob, both buffers outlive
        // the call, and the target name is NUL terminated.
        if unsafe { CredWriteW(&credential, 0) } == 0 {
            Err(Error::Keychain)
        } else {
            Ok(())
        }
    }

    fn read(&self, id: &str) -> Result<Vec<u8>, Error> {
        let mut result = std::ptr::null_mut();
        // SAFETY: the target is NUL terminated. On success Windows owns
        // the structure and blob until the matching CredFree.
        unsafe {
            if CredReadW(target(id).as_ptr(), CRED_TYPE_GENERIC, 0, &mut result) == 0 {
                return Err(if GetLastError() == ERROR_NOT_FOUND {
                    Error::Missing
                } else {
                    Error::Keychain
                });
            }
            let c = &*result;
            let data = if c.CredentialBlob.is_null() || c.CredentialBlobSize == 0 {
                Err(Error::Keychain)
            } else {
                Ok(
                    std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize)
                        .to_vec(),
                )
            };
            CredFree(result.cast());
            data
        }
    }

    fn delete(&self, id: &str) -> Result<(), Error> {
        // SAFETY: a live, NUL-terminated name in BAE's own namespace.
        unsafe {
            if CredDeleteW(target(id).as_ptr(), CRED_TYPE_GENERIC, 0) != 0
                || GetLastError() == ERROR_NOT_FOUND
            {
                Ok(())
            } else {
                Err(Error::Keychain)
            }
        }
    }
}
