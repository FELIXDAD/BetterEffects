use std::mem::size_of;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, SelectObject,
    },
    Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    UI::{
        Shell::{
            SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES,
            SHGetFileInfoW,
        },
        WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON},
    },
};

pub(super) fn icon(ext: &str, side: usize) -> Option<Vec<u8>> {
    // SAFETY: this worker owns the apartment and balances every successful initialization.
    let result = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
    if result < 0 {
        return None;
    }
    let pixels = |ext: &str| {
        let name: Vec<u16> = format!("item.{ext}").encode_utf16().chain([0]).collect();
        let mut info = SHFILEINFOW::default();
        let size = if side == 16 {
            SHGFI_SMALLICON
        } else {
            SHGFI_LARGEICON
        };
        // SAFETY: name is NUL terminated. USEFILEATTRIBUTES avoids looking up a real file.
        let ok = unsafe {
            SHGetFileInfoW(
                name.as_ptr(),
                FILE_ATTRIBUTE_NORMAL,
                &mut info,
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_USEFILEATTRIBUTES | size,
            )
        };
        let icon = info.hIcon;
        if ok == 0 || icon.is_null() {
            return None;
        }
        let rgba = draw(icon, side);
        // SAFETY: SHGFI_ICON transfers ownership to this caller.
        unsafe { DestroyIcon(icon) };
        rgba
    };
    let found = pixels(ext).filter(|rgba| pixels("baeunassigned").as_ref() != Some(rgba));
    // SAFETY: only reached with a successful CoInitializeEx on this thread.
    unsafe { CoUninitialize() };
    found
}

fn draw(icon: HICON, side: usize) -> Option<Vec<u8>> {
    let n = side as i32;
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: n,
        biHeight: -n,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..Default::default()
    };
    let spec = BITMAPINFO {
        bmiHeader: header,
        ..Default::default()
    };
    let mut bits = null_mut();
    // SAFETY: all handles are private to this function. A top-down 32-bit DIB has
    // side * 4 bytes per scanline; GDI is flushed before CPU reads or writes.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let bitmap = CreateDIBSection(dc, &spec, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bitmap);
        let output = if bits.is_null() || old.is_null() {
            None
        } else {
            // Recover alpha from two backgrounds. Older shell icon handlers use
            // an AND mask, not a meaningful alpha channel.
            let paint = |bg: u8| {
                let ptr = bits.cast::<u8>();
                let len = side * side * 4;
                ptr.write_bytes(bg, len);
                let ok = DrawIconEx(dc, 0, 0, icon, n, n, 0, null_mut(), DI_NORMAL);
                GdiFlush();
                (ok != 0).then(|| std::slice::from_raw_parts(ptr, len).to_vec())
            };
            paint(0).zip(paint(255)).map(|(mut black, white)| {
                for (b, w) in black.chunks_exact_mut(4).zip(white.chunks_exact(4)) {
                    b[3] = 255 - w[1].saturating_sub(b[1]);
                    b.swap(0, 2);
                }
                black
            })
        };
        if !old.is_null() {
            SelectObject(dc, old);
        }
        DeleteObject(bitmap);
        DeleteDC(dc);
        output
    }
}
