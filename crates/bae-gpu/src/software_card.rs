//! Microsoft's newest software graphics card, for computers without a real one (Windows).
//!
//! Without a graphics card Windows draws with WARP (`d3d10warp.dll`). The one that comes with
//! it is as old as that Windows, and wrong in places: on Windows Server 2022 it gave up at 78
//! of 195 scenes and at every fourth effect, on Server 2025 pictures with some layer styles
//! were empty. With Microsoft's current one, which may be passed on since 1.0.23, all are
//! right. BAE offers to fetch it (`software_card` in `apps/bae`), keeps it in a folder of its
//! own, and loads it here before the first device is made: Windows then uses that one.
//!
//! Where there is a graphics card nothing of this happens.

use std::path::PathBuf;
use std::sync::OnceLock;

/// The file's name: Windows looks for a loaded library of this name.
pub const FILE: &str = "d3d10warp.dll";

static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Where the software card is, once it was fetched. Microsoft asks for a folder that is not
/// the program's.
pub fn keep_in(folder: PathBuf) {
    let _ = FOLDER.set(folder);
}

/// Its folder ([`keep_in`]).
pub fn folder() -> Option<&'static PathBuf> {
    FOLDER.get()
}

/// Whether this process draws with it.
pub fn is_used() -> bool {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        USED.get() == Some(&true)
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        false
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
static USED: OnceLock<bool> = OnceLock::new();

#[cfg(all(windows, target_arch = "x86_64"))]
mod platform {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;

    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Direct3D12::ID3D12Device;
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
    };
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::SystemInformation::IMAGE_FILE_MACHINE_ARM64;
    use windows::Win32::System::Threading::{GetCurrentProcess, IsWow64Process2};
    use windows::core::{GUID, HRESULT, Interface as _, PCWSTR, s, w};

    use super::{FILE, USED, folder};

    /// Windows' own up to this build is known to be wrong in places, or as old as one that is.
    /// (Later ones: nobody has looked; Windows takes no fetched one that is older.)
    const OLD_UNTIL: u32 = 26_299;

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain([0]).collect()
    }

    /// Loads the fetched one, if it is there and there is no graphics card. Before the first
    /// device: Windows takes what is loaded by then.
    pub fn load() {
        USED.get_or_init(|| {
            let Some(file) = folder().map(|f| f.join(FILE)).filter(|f| f.is_file()) else {
                return false;
            };
            if has_card() {
                return false;
            }
            let name = wide(&file);
            // SAFETY: a full path, ended by a zero; Microsoft's file, as it was fetched.
            match unsafe { LoadLibraryW(PCWSTR(name.as_ptr())) } {
                Ok(HMODULE(_)) => {
                    tracing::info!(
                        "no graphics card: Microsoft's software card {}",
                        file.display()
                    );
                    true
                }
                Err(error) => {
                    // (Windows has a newer one by now, or does not allow it.)
                    tracing::warn!("the fetched software card is not used: {error}");
                    false
                }
            }
        });
    }

    type CreateDevice =
        unsafe extern "system" fn(*mut c_void, i32, *const GUID, *mut *mut c_void) -> HRESULT;

    /// Whether there is a graphics card BAE can draw with. (`d3d12.dll` as wgpu loads it: no
    /// program needs it only to start.)
    fn has_card() -> bool {
        // SAFETY: plain COM calls; everything they give is released when dropped. The function
        // of this name has that type.
        unsafe {
            let create = LoadLibraryW(w!("d3d12.dll"))
                .ok()
                .and_then(|lib| GetProcAddress(lib, s!("D3D12CreateDevice")))
                .map(|f| std::mem::transmute::<_, CreateDevice>(f));
            let factory = CreateDXGIFactory1::<IDXGIFactory1>();
            let (Some(create), Ok(factory)) = (create, factory) else {
                return false;
            };
            (0..)
                .map_while(|i| factory.EnumAdapters1(i).ok())
                .filter(|a| {
                    let software = DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32;
                    a.GetDesc1().is_ok_and(|d| d.Flags & software == 0)
                })
                // (Only asks: no device is made.)
                .any(|a| {
                    let (level, none) = (D3D_FEATURE_LEVEL_11_0.0, std::ptr::null_mut());
                    create(a.as_raw(), level, &ID3D12Device::IID, none).is_ok()
                })
        }
    }

    /// Whether Windows' own is one of the old ones, and this processor can take the fetched one
    /// (Windows on ARM does not load it into a program for x64).
    pub fn windows_has_an_old_one() -> bool {
        let (mut process, mut native) = Default::default();
        // SAFETY: asks about this process.
        let asked =
            unsafe { IsWow64Process2(GetCurrentProcess(), &mut process, Some(&mut native)) };
        if asked.is_ok() && native == IMAGE_FILE_MACHINE_ARM64 {
            return false;
        }
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let file = Path::new(&system).join("System32").join(FILE);
        build(&file).is_some_and(|build| build <= OLD_UNTIL)
    }

    /// The build in a file's version: the third number of 10.0.26100.1.
    fn build(file: &Path) -> Option<u32> {
        let name = wide(file);
        // SAFETY: the block is as large as Windows asked for, and lives as long as what is
        // read from it.
        unsafe {
            let size = GetFileVersionInfoSizeW(PCWSTR(name.as_ptr()), None);
            let mut block = vec![0_u8; size as usize];
            GetFileVersionInfoW(PCWSTR(name.as_ptr()), None, size, block.as_mut_ptr().cast())
                .ok()?;
            let (mut at, mut length) = (std::ptr::null_mut::<c_void>(), 0);
            let there = VerQueryValueW(block.as_ptr().cast(), w!("\\"), &mut at, &mut length);
            if !there.as_bool() || (length as usize) < size_of::<VS_FIXEDFILEINFO>() {
                return None;
            }
            let info = at.cast::<VS_FIXEDFILEINFO>().read_unaligned();
            Some(info.dwFileVersionLS >> 16)
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn the_build_of_windows_own_is_read() {
            let system = std::env::var_os("SystemRoot").unwrap();
            let file = std::path::Path::new(&system)
                .join("System32")
                .join(super::FILE);
            assert!(super::build(&file).unwrap() > 10_000);
            assert_eq!(super::build(std::path::Path::new("no such file")), None);
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) use platform::load;

/// Whether the software card should be offered to who works with `gpu`: there is no graphics
/// card, Windows' own software card is old, and the other was not fetched yet.
pub fn is_wanted(gpu: &crate::GpuContext) -> bool {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        gpu.capabilities().software
            && !is_used()
            && folder().is_some_and(|f| !f.join(FILE).is_file())
            && platform::windows_has_an_old_one()
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        let _ = gpu;
        false
    }
}
