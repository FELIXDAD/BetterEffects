//! Fetches Microsoft's current software graphics card (`bae_gpu::software_card`) for a computer
//! without a graphics card, once its user agreed. It comes from Microsoft itself (NuGet), as
//! the terms for it want, and goes into a folder of BAE's own: Windows is not changed.
//! `ui::software_card` asks.

#[cfg(all(windows, target_arch = "x86_64"))]
mod platform {
    use std::io;
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;

    use bae_gpu::software_card::{FILE, folder};
    use bae_media::component::{Package, Progress, fetch_into};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Security::WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
        WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY,
        WTD_UI_NONE, WinVerifyTrust,
    };
    use windows::core::PCWSTR;

    /// The first one that may be passed on, and that was looked at with all of BAE's effects.
    const PACKAGE: Package = Package {
        url: concat!(
            "https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.warp/1.0.23/",
            "microsoft.direct3d.warp.1.0.23.nupkg",
        ),
        length: 15_639_213,
        digest: "700769c2beeea43561f0a0e4337532fbd712be37db8a005ab72f17823f34f3f5",
    };
    const FILES: &[(&str, &str)] = &[
        ("build/native/bin/x64/d3d10warp.dll", FILE),
        ("LICENSE.TXT", "LICENSE.txt"),
    ];

    /// The size of the download.
    pub const DOWNLOAD: u64 = PACKAGE.length;

    pub fn install(progress: &Progress) -> io::Result<()> {
        let folder = folder().ok_or_else(|| io::Error::other("no folder for it"))?;
        let there = || folder.join(FILE).is_file();
        let signed = |at: &Path| verify_signature(&at.join(FILE));
        fetch_into(&PACKAGE, FILES, folder, there, signed, progress)
    }

    /// That the file is as whoever signed it left it, and Windows trusts them. (Who that is
    /// was looked at when the digest above was written down: Microsoft Corporation.)
    fn verify_signature(file: &Path) -> io::Result<()> {
        let name: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
        let mut info = WINTRUST_FILE_INFO {
            cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        let mut data = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            // (Asking whether a certificate was taken back fails without internet.)
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
            dwStateAction: WTD_STATEACTION_VERIFY,
            ..Default::default()
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let pointer = (&raw mut data).cast();
        // SAFETY: the structures and the name outlive both calls; the second gives back what
        // the first keeps.
        let status = unsafe {
            let status = WinVerifyTrust(HWND::default(), &mut action, pointer);
            data.dwStateAction = WTD_STATEACTION_CLOSE;
            WinVerifyTrust(HWND::default(), &mut action, pointer);
            status
        };
        match status {
            0 => Ok(()),
            code => Err(io::Error::other(format!(
                "its signature is not valid (0x{code:08X})"
            ))),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_what_is_signed_is_taken() {
            let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
            // (Windows' own files are signed by a catalogue, not in themselves; this one is.)
            let signed = system.join("System32").join("curl.exe");
            let dir = tempfile::tempdir().unwrap();
            let changed = dir.path().join("changed.exe");
            let mut bytes = std::fs::read(&signed).unwrap();
            let middle = bytes.len() / 2;
            bytes[middle] ^= 0xFF;
            std::fs::write(&changed, bytes).unwrap();
            assert!(verify_signature(&changed).is_err());
            assert!(verify_signature(&dir.path().join("nothing.dll")).is_err());
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub use platform::{DOWNLOAD, install};
