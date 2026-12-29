//! The software graphics card of Windows (`d3d10warp.dll`, WARP), which draws where there is no
//! real one, on the processor.
//!
//! The one that came with Windows 10 and 11 is wrong in places. It translates the large program for
//! layer styles on one thread, for a minute or two on a fast processor, while nothing else is
//! drawn, and then draws 37 of 197 scenes with layer styles wrong, 27 of them empty (Windows
//! Server 2025, 10.0.26100, BAE 0.2.9). What it draws right, and at once, is drawn; the rest is
//! left out, and said (`bae_model::layer_styles::without_a_card`). On Windows Server 2022, whose
//! one is as old as Windows 10's, the device is lost at 78 of 195 scenes and at every fourth
//! effect (0.2.7).
//!
//! Microsoft gives out its current one by itself. With 1.0.23, the first that programs may give
//! on, all of those 195 scenes were drawn. BAE offers to fetch it (`software_card` in
//! `apps/bae`), keeps it in a folder of its own, and loads it here before the first device is
//! made: Windows then uses that one.
//!
//! Where there is a graphics card nothing of this happens.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// The file's name: Windows looks for a loaded library of this name.
pub const FILE: &str = "d3d10warp.dll";

static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Where the software card is, once it was fetched. Windows takes none from the program's own
/// folder.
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

/// Whether the current one should be offered: Windows' own old one draws, this processor can
/// take the other, and it was not fetched yet.
pub fn is_wanted() -> bool {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        is_old()
            && folder().is_some_and(|f| !f.join(FILE).is_file())
            && platform::is_this_processor_right()
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        false
    }
}

/// `old` or `new`: tests draw as with that software card, whatever draws.
const PRETEND: &str = "BAE_SOFTWARE_CARD";

/// Only the program asks ([`watch`]): tests draw all there is, on whatever they have.
static WATCHED: AtomicBool = AtomicBool::new(false);
static OLD: AtomicBool = AtomicBool::new(false);

/// From now on [`is_old`] says what draws.
pub(crate) fn watch() {
    WATCHED.store(true, Ordering::Relaxed);
}

/// A device is made; `software`: the processor draws.
pub(crate) fn begin(software: bool) {
    if !WATCHED.load(Ordering::Relaxed) {
        return;
    }
    let old = match std::env::var(PRETEND).as_deref() {
        Ok("old") => true,
        Ok("new") => false,
        _ => software && !fetched_one_draws() && windows_has_an_old_one(),
    };
    if old && !OLD.swap(old, Ordering::Relaxed) {
        tracing::warn!("no graphics card, and an old software one: most layer styles are left out");
    }
    OLD.store(old, Ordering::Relaxed);
}

/// Windows may take its own all the same (it wants a newer version than that): then that is loaded
/// as well.
fn fetched_one_draws() -> bool {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        is_used() && !platform::is_loaded(&windows_own())
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        is_used()
    }
}

/// Whether the old software card draws: layer styles it draws wrong are left out.
pub fn is_old() -> bool {
    OLD.load(Ordering::Relaxed)
}

/// Everything in this process is drawn as with the old software card from now on, whatever draws.
/// (A test program of its own.)
pub fn pretend_old() {
    OLD.store(true, Ordering::Relaxed);
}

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
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use windows::Win32::System::SystemInformation::IMAGE_FILE_MACHINE_ARM64;
    use windows::Win32::System::Threading::{GetCurrentProcess, IsWow64Process2};
    use windows::core::{GUID, HRESULT, Interface as _, PCWSTR, s, w};

    use super::{FILE, USED, folder};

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

    /// Whether this process has the library `file`.
    pub fn is_loaded(file: &Path) -> bool {
        let name = wide(file);
        // SAFETY: a path, ended by a zero.
        unsafe { GetModuleHandleW(PCWSTR(name.as_ptr())) }.is_ok()
    }

    /// Windows on ARM does not load the fetched one into a program for x64.
    pub fn is_this_processor_right() -> bool {
        let (mut process, mut native) = Default::default();
        // SAFETY: asks about this process.
        let asked =
            unsafe { IsWow64Process2(GetCurrentProcess(), &mut process, Some(&mut native)) };
        !(asked.is_ok() && native == IMAGE_FILE_MACHINE_ARM64)
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) use platform::load;

#[cfg(not(windows))]
fn windows_has_an_old_one() -> bool {
    false
}

/// Whether Windows' own is one of those known to be wrong.
#[cfg(windows)]
fn windows_has_an_old_one() -> bool {
    /// The build of the last one that was looked at. (Of later ones nobody knows; 1.0.23, which
    /// Microsoft gives out by itself, is newer.)
    const OLD_UNTIL: u32 = 26_299;
    build(&windows_own()).is_some_and(|build| build <= OLD_UNTIL)
}

#[cfg(windows)]
fn windows_own() -> PathBuf {
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::path::Path::new(&system).join("System32").join(FILE)
}

/// The build in a file's version: the third number of 10.0.26100.1.
#[cfg(windows)]
fn build(file: &std::path::Path) -> Option<u32> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    use windows::core::{PCWSTR, w};
    let name: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let name = PCWSTR(name.as_ptr());
    // SAFETY: the name ends with a zero; the block is as large as Windows asked for, and lives as
    // long as what is read from it.
    unsafe {
        let size = GetFileVersionInfoSizeW(name, None);
        let mut block = vec![0_u8; size as usize];
        GetFileVersionInfoW(name, None, size, block.as_mut_ptr().cast()).ok()?;
        let (mut at, mut length) = (std::ptr::null_mut(), 0);
        let there = VerQueryValueW(block.as_ptr().cast(), w!("\\"), &mut at, &mut length);
        if !there.as_bool() || (length as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let info = at.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        Some(info.dwFileVersionLS >> 16)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn the_build_of_windows_own_is_read() {
        assert!(build(&windows_own()).unwrap() > 10_000);
        assert_eq!(build(std::path::Path::new("no such file")), None);
    }
}
