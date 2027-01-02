//! An unnamed CNG key never creates a named key on disk. CryptoAPI builds
//! and signs the certificate, then both handles are released.
use std::ptr::{null, null_mut};
use windows_sys::Win32::Security::Cryptography::*;

#[derive(Default)]
struct Handle(NCRYPT_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: this guard uniquely owns a successful CNG handle.
            unsafe { NCryptFreeObject(self.0) };
        }
    }
}

pub(super) fn generate() -> Option<(Vec<u8>, Vec<u8>)> {
    let mut provider = Handle::default();
    let mut key = Handle::default();
    // SAFETY: provider and key are distinct live outputs. A null name
    // creates an ephemeral key. No operation accepts untrusted parameters.
    unsafe {
        if NCryptOpenStorageProvider(&mut provider.0, MS_KEY_STORAGE_PROVIDER, 0) != 0
            || NCryptCreatePersistedKey(provider.0, &mut key.0, NCRYPT_RSA_ALGORITHM, null(), 0, 0)
                != 0
        {
            return None;
        }
        let policy = NCRYPT_ALLOW_EXPORT_FLAG | NCRYPT_ALLOW_PLAINTEXT_EXPORT_FLAG;
        for (property, value) in [
            (NCRYPT_LENGTH_PROPERTY, 2048u32),
            (NCRYPT_EXPORT_POLICY_PROPERTY, policy),
        ] {
            if NCryptSetProperty(key.0, property, value.to_le_bytes().as_ptr(), 4, 0) != 0 {
                return None;
            }
        }
        if NCryptFinalizeKey(key.0, 0) != 0 {
            return None;
        }
        // PKCS#8 exists only in memory and the OS credential manager.
        let mut len = 0;
        if NCryptExportKey(
            key.0,
            0,
            NCRYPT_PKCS8_PRIVATE_KEY_BLOB,
            null(),
            null_mut(),
            0,
            &mut len,
            0,
        ) != 0
            || !(1..=2048).contains(&len)
        {
            return None;
        }
        let mut private = vec![0; len as usize];
        if NCryptExportKey(
            key.0,
            0,
            NCRYPT_PKCS8_PRIVATE_KEY_BLOB,
            null(),
            private.as_mut_ptr(),
            len,
            &mut len,
            0,
        ) != 0
        {
            return None;
        }
        private.truncate(len as usize);
        let subject = CRYPT_INTEGER_BLOB {
            cbData: super::NAME.len() as u32,
            pbData: super::NAME.as_ptr().cast_mut(),
        };
        let algorithm = CRYPT_ALGORITHM_IDENTIFIER {
            pszObjId: szOID_RSA_SHA256RSA.cast_mut(),
            ..Default::default()
        };
        let context = CertCreateSelfSignCertificate(
            key.0,
            &subject,
            CERT_CREATE_SELFSIGN_NO_KEY_INFO,
            null(),
            &algorithm,
            null(),
            null(),
            null(),
        );
        let cert = context.as_ref()?;
        // Copy the DER before releasing the owning certificate context.
        let certificate =
            std::slice::from_raw_parts(cert.pbCertEncoded, cert.cbCertEncoded as usize).to_vec();
        CertFreeCertificateContext(context);
        Some((certificate, private))
    }
}
