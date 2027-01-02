//! Win32 sends multi-column popups through its classic (always light) painter.
//! Keep the real menu, strings, command IDs, submenus and keyboard navigation.
use super::*;
use std::cell::RefCell;
use windows::Win32::Foundation::SIZE;
use windows::Win32::UI::Accessibility::{MSAA_MENU_SIG, MSAAMENUINFO};
use windows::Win32::UI::Controls::{MEASUREITEMSTRUCT, ODS_CHECKED, ODT_MENU};
use windows::Win32::UI::HiDpi::SystemParametersInfoForDpi;

thread_local! {
    static OPEN: RefCell<Vec<Popup>> = const { RefCell::new(Vec::new()) };
}

struct Popup {
    owner: HWND,
    menu: HMENU,
    previous: MENUINFO,
    brush: HBRUSH,
    font: HFONT,
    text_height: i32,
    rows: Vec<Row>,
    height: i32,
    light: bool,
    details: RefCell<Vec<Detail>>,
    label: RefCell<Vec<u16>>,
}

enum Detail {
    Arrow(RECT, COLORREF, COLORREF),
    Divider(i32),
}

// dwItemData points to the MSAA prefix. Neither allocation moves while published.
#[repr(C)]
struct Row {
    access: MSAAMENUINFO,
    text: Vec<u16>,
    kind: MENU_ITEM_TYPE,
    width: i32,
    height: i32,
    key: Option<u16>,
    submenu: bool,
    plain: bool,
    has_divider: bool,
    starts_column: bool,
}

impl Row {
    fn data(&self) -> usize {
        std::ptr::addr_of!(self.access) as usize
    }
}

fn letter(label: &[u16]) -> Option<u16> {
    let mut chars = label.iter().copied();
    while let Some(c) = chars.next() {
        if c == 38
            && let Some(next) = chars.next()
            && next != 38
        {
            return Some(next);
        }
    }
    label.first().copied()
}

fn info() -> MENUITEMINFOW {
    MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_FTYPE | MIIM_DATA,
        ..Default::default()
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: the popup no longer uses either object.
        unsafe {
            let _ = DeleteObject(self.font.into());
            let _ = DeleteObject(self.brush.into());
        }
    }
}

pub(super) fn open(
    hwnd: HWND,
    menu: HMENU,
    items: &[(MENU_ITEM_TYPE, u32, bool)],
    starts: &[usize],
    width: i32,
    height: i32,
) {
    // SAFETY: synchronous on the owning UI thread. The DC is released before
    // publishing the first item. No Rust borrow is held across message dispatch.
    unsafe {
        let mut metrics = NONCLIENTMETRICSW {
            cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        let mut previous = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_BACKGROUND,
            ..Default::default()
        };
        if GetMenuInfo(menu, &mut previous).is_err()
            || SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS.0,
                metrics.cbSize,
                Some(std::ptr::from_mut(&mut metrics).cast()),
                0,
                GetDpiForWindow(hwnd),
            )
            .is_err()
        {
            return;
        }
        let light = theme::is_light();
        let mut popup = Popup {
            owner: hwnd,
            details: RefCell::default(),
            label: RefCell::default(),
            menu,
            previous,
            light,
            height,
            font: CreateFontIndirectW(&metrics.lfMenuFont),
            text_height: 0,
            brush: CreateSolidBrush(gray(if light { 0xf9 } else { 0x2b })),
            rows: Vec::with_capacity(items.len()),
        };
        if popup.font.is_invalid() || popup.brush.is_invalid() {
            return;
        }
        // Measuring text needs the display font, not a DC from the GPU window.
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return;
        }
        let old = SelectObject(dc, popup.font.into());
        let mut font = TEXTMETRICW::default();
        if GetTextMetricsW(dc, &mut font).as_bool() {
            popup.text_height = font.tmHeight;
        }
        let mut left = width;
        let mut from = 0;
        for end in starts.iter().copied().chain([items.len()]) {
            let mut widest = 0;
            for (i, &(kind, n, submenu)) in items.iter().enumerate().take(end).skip(from) {
                let mut text = vec![0; n as usize + 1];
                let len = GetMenuStringW(menu, i as u32, Some(&mut text), MF_BYPOSITION) as usize;
                // Measuring a missing CJK glyph makes GDI build its entire
                // font fallback chain on first open. Full-width glyphs take
                // one em, so ask GDI only for the intervening Latin runs.
                let em = metrics.lfMenuFont.lfHeight.abs();
                let mut w = 2 * height + height / 3;
                let mut start = 0;
                for stop in 0..=len {
                    if stop < len
                        && text[stop] != 9
                        && !matches!(text[stop],0x3000..=0x9fff|0xac00..=0xd7af|0xff01..=0xff60)
                    {
                        continue;
                    }
                    if start < stop {
                        let mut size = SIZE::default();
                        let _ = GetTextExtentPoint32W(dc, &text[start..stop], &mut size);
                        w += size.cx;
                    }
                    if stop < len {
                        w += if text[stop] == 9 { height } else { em };
                    }
                    start = stop + 1;
                }
                widest = widest.max(w);
                let key = letter(&text[..len]);
                popup.rows.push(Row {
                    access: MSAAMENUINFO {
                        dwMSAASignature: MSAA_MENU_SIG as u32,
                        cchWText: len as u32,
                        pszWText: windows::core::PWSTR(text.as_mut_ptr()),
                    },
                    plain: len != 0
                        && text[..len]
                            .iter()
                            .all(|&c| (32..=126).contains(&c) && c != 38),
                    text,
                    has_divider: from != 0,
                    starts_column: from != 0 && from == i,
                    submenu,
                    kind,
                    width: w,
                    height: if kind.contains(MFT_SEPARATOR) {
                        height / 3
                    } else {
                        height
                    },
                    key,
                });
            }
            left -= widest + height;
            from = end;
        }
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        if left < 0 {
            return;
        } // Windows scrolls the original single column.
        let background = MENUINFO {
            hbrBack: popup.brush,
            ..previous
        };
        if SetMenuInfo(menu, &background).is_err() {
            return;
        }
        for (i, row) in popup.rows.iter().enumerate() {
            let mut item = info();
            item.fType = row.kind | MFT_OWNERDRAW;
            if row.starts_column {
                item.fType |= MFT_MENUBREAK;
            }
            item.dwItemData = row.data();
            if SetMenuItemInfoW(menu, i as u32, true, &item).is_err() {
                break;
            }
        }
        OPEN.with(|all| all.borrow_mut().push(popup));
    }
}

pub(super) fn close(hwnd: HWND, menu: Option<HMENU>) {
    OPEN.with(|all| {
        let mut all = all.borrow_mut();
        all.retain(|p| {
            if p.owner != hwnd || menu.is_some_and(|m| p.menu != m) {
                return true;
            }
            // SAFETY: only restore data belonging to this popup. Another
            // handler may have removed or reordered entries in the meantime.
            unsafe {
                let mut pending = false;
                for i in 0..GetMenuItemCount(Some(p.menu)) {
                    let mut item = info();
                    if GetMenuItemInfoW(p.menu, i as u32, true, &mut item).is_err() {
                        pending = true;
                        continue;
                    }
                    if let Some(row) = p.row(item.dwItemData) {
                        item.fType = row.kind;
                        item.dwItemData = 0;
                        pending |= SetMenuItemInfoW(p.menu, i as u32, true, &item).is_err();
                    }
                }
                pending |= SetMenuInfo(p.menu, &p.previous).is_err();
                pending && IsMenu(p.menu).as_bool()
            }
        });
    });
}

impl Popup {
    fn separator(&self) -> COLORREF {
        gray(if self.light { 0xda } else { 0x40 })
    }

    // Never dereference itemData from another menu or control.
    fn row(&self, data: usize) -> Option<&Row> {
        let index = data.checked_sub(self.rows.as_ptr() as usize)? / size_of::<Row>();
        self.rows.get(index).filter(|r| r.data() == data)
    }
}

fn gray(c: u32) -> COLORREF {
    COLORREF(c * 0x010101)
}

pub(super) fn measure(item: &mut MEASUREITEMSTRUCT) -> bool {
    item.CtlType == ODT_MENU
        && OPEN.with(|all| {
            let all = all.borrow();
            let Some(row) = all.iter().find_map(|p| p.row(item.itemData)) else {
                return false;
            };
            item.itemWidth = row.width as u32;
            item.itemHeight = row.height as u32;
            true
        })
}

pub(super) fn key(menu: HMENU, key: u16) -> Option<LRESULT> {
    OPEN.with(|all| {
        let all = all.borrow();
        let p = all.iter().find(|p| p.menu == menu)?;
        let lower = |c: u16| char::from_u32(u32::from(c)).map(|c| c.to_ascii_lowercase());
        let mut selected = None;
        let mut first = None;
        let mut next = None;
        let mut multiple = false;
        for (i, row) in p.rows.iter().enumerate() {
            // SAFETY: WM_MENUCHAR refers to the current popup.
            let state = unsafe { GetMenuState(menu, i as u32, MF_BYPOSITION) };
            if state & MF_HILITE.0 != 0 {
                selected = Some(i);
            }
            if row.key.is_some_and(|k| lower(k) == lower(key))
                && state & (MF_GRAYED.0 | MF_DISABLED.0) == 0
            {
                multiple |= first.is_some();
                first.get_or_insert(i);
                if selected.is_some_and(|s| i > s) {
                    next.get_or_insert(i);
                }
            }
        }
        let i = next.or(first)?;
        let action = if multiple { MNC_SELECT } else { MNC_EXECUTE };
        Some(LRESULT(((action << 16) | i as u32) as isize))
    })
}

pub(super) fn draw(item: &DRAWITEMSTRUCT) -> bool {
    item.CtlType == ODT_MENU
        && OPEN.with(|all| {
            let all = all.borrow();
            let Some((p, row)) = all.iter().find_map(|p| Some((p, p.row(item.itemData)?))) else {
                return false;
            };
            let dc = item.hDC;
            let mut r = item.rcItem;
            let h = p.height;
            let state = item.itemState;
            let disabled = state.0 & (ODS_DISABLED.0 | ODS_GRAYED.0) != 0;
            let hot = state.0 & ODS_SELECTED.0 != 0 && !disabled;
            let tone = |dark, light| gray(if p.light { light } else { dark });
            // SAFETY: WM_DRAWITEM lends this DC and rectangle only for this paint.
            unsafe {
                let bg = if hot {
                    tone(0x41, 0xe6)
                } else {
                    tone(0x2b, 0xf9)
                };
                let fg = if disabled {
                    tone(0x70, 0xa0)
                } else {
                    tone(0xff, 0x10)
                };
                // Leave the divider untouched when moving the selection.
                if row.has_divider {
                    r.left += 1;
                }
                if row.submenu || row.starts_column {
                    let mut pending = p.details.borrow_mut();
                    if pending.is_empty() {
                        let _ = PostMessageW(
                            Some(p.owner),
                            DETAILS,
                            WPARAM(p.menu.0 as usize),
                            LPARAM(0),
                        );
                    }
                    if row.starts_column {
                        pending.push(Detail::Divider(item.rcItem.left));
                    }
                    if row.submenu {
                        pending.push(Detail::Arrow(r, bg, fg));
                    }
                }
                // Most plug-in names need neither mnemonic processing nor a shortcut
                // column. Paint the text and the full background in one GDI operation.
                let checked = state.0 & ODS_CHECKED.0 != 0;
                if row.plain && !checked && p.text_height > 0 {
                    let old_font = SelectObject(dc, p.font.into());
                    let old_bg = SetBkColor(dc, bg);
                    let old_fg = SetTextColor(dc, fg);
                    let drawn = ExtTextOutW(
                        dc,
                        r.left + h + h / 3,
                        (r.top + r.bottom - p.text_height) / 2,
                        ETO_OPAQUE | ETO_CLIPPED,
                        Some(&r),
                        windows::core::PCWSTR(row.text.as_ptr()),
                        row.access.cchWText,
                        None,
                    );
                    SetTextColor(dc, old_fg);
                    SetBkColor(dc, old_bg);
                    SelectObject(dc, old_font);
                    if drawn.as_bool() {
                        return true;
                    }
                }
                let saved = SaveDC(dc);
                if saved == 0 {
                    return false;
                }
                let stock = HBRUSH(GetStockObject(DC_BRUSH).0);
                SetDCBrushColor(dc, bg);
                FillRect(dc, &r, stock);
                if row.kind.contains(MFT_SEPARATOR) {
                    r.top = (r.top + r.bottom) / 2;
                    r.bottom = r.top + 1;
                    r.left += h / 3;
                    r.right -= h / 3;
                    SetDCBrushColor(dc, p.separator());
                    FillRect(dc, &r, stock);
                } else {
                    SelectObject(dc, p.font.into());
                    SetBkMode(dc, TRANSPARENT);
                    SetTextColor(dc, fg);
                    let flags = DT_SINGLELINE | DT_VCENTER;
                    if checked {
                        // The menu font may lack U+2713. Avoid a font fallback search
                        // on the first checked row, usually Effect Controls.
                        SelectObject(dc, GetStockObject(DC_PEN));
                        SetDCPenColor(dc, fg);
                        let x = r.left + h / 2;
                        let y = (r.top + r.bottom) / 2;
                        let d = h / 5;
                        let _ = MoveToEx(dc, x - d, y, None);
                        let _ = LineTo(dc, x - d / 4, y + d * 3 / 4);
                        let _ = LineTo(dc, x + d + 1, y - d - 1);
                    }
                    r.left += h + h / 3;
                    r.right -= h / 2;
                    // DrawTextW takes a mutable buffer. Keep the published MSAA text
                    // untouched and reuse a single scratch allocation for the popup.
                    let mut text = p.label.borrow_mut();
                    text.clear();
                    text.extend_from_slice(&row.text[..row.access.cchWText as usize]);
                    let mut parts = text.split_mut(|c| *c == 9);
                    if let Some(title) = parts.next() {
                        let prefix = if state.0 & ODS_NOACCEL.0 != 0 {
                            DT_HIDEPREFIX
                        } else {
                            DT_LEFT
                        };
                        DrawTextW(dc, title, &mut r, flags | prefix);
                    }
                    if let Some(accel) = parts.next() {
                        DrawTextW(dc, accel, &mut r, flags | DT_NOPREFIX | DT_RIGHT);
                    }
                }
                let _ = RestoreDC(dc, saved);
            }
            true
        })
}

// USER32 stamps a black triangle *after* WM_DRAWITEM even for dark menus.
// Paint the visible rows together once it has finished. No timer or hook.
pub(super) const DETAILS: u32 = WM_APP + 0x3c5;
pub(super) fn details(owner: HWND, menu: HMENU) {
    OPEN.with(|all| {
        let all = all.borrow();
        let Some(p) = all.iter().find(|p| p.owner == owner && p.menu == menu) else {
            return;
        };
        let pending = p.details.take();
        // SAFETY: resolve the currently open popup again. Never draw on a
        // different window, including a submenu that now overlaps this one.
        unsafe {
            let mut r = RECT::default();
            if GetMenuItemRect(None, menu, 0, &mut r).is_err() {
                return;
            }
            let win = WindowFromPoint(POINT {
                x: r.left + 1,
                y: r.top + 1,
            });
            if win.is_invalid()
                || GetWindowThreadProcessId(win, None) != GetWindowThreadProcessId(owner, None)
            {
                return;
            }
            let mut bar = MENUBARINFO {
                cbSize: size_of::<MENUBARINFO>() as u32,
                ..Default::default()
            };
            if GetMenuBarInfo(win, OBJID_CLIENT, 0, &mut bar).is_err() || bar.hMenu != menu {
                return;
            }
            let dc = GetDC(Some(win));
            if dc.is_invalid() {
                return;
            }
            let saved = SaveDC(dc);
            if saved != 0 {
                SelectObject(dc, GetStockObject(DC_PEN));
                let stock = HBRUSH(GetStockObject(DC_BRUSH).0);
                for detail in pending {
                    let (mut r, bg, fg) = match detail {
                        Detail::Arrow(r, bg, fg) => (r, bg, fg),
                        Detail::Divider(x) => {
                            // Include the blank area below a shorter column.
                            let mut line = RECT::default();
                            if GetClientRect(win, &mut line).is_ok() {
                                line.left = x;
                                line.right = x + 1;
                                SetDCBrushColor(dc, p.separator());
                                FillRect(dc, &line, stock);
                            }
                            continue;
                        }
                    };
                    let h = p.height;
                    r.left = r.right - h * 3 / 4;
                    SetDCBrushColor(dc, bg);
                    FillRect(dc, &r, stock);
                    SetDCPenColor(dc, fg);
                    let x = (r.left + r.right) / 2;
                    let y = (r.top + r.bottom) / 2;
                    let d = h / 7;
                    let _ = MoveToEx(dc, x - d / 2, y - d, None);
                    let _ = LineTo(dc, x - d / 2 + d, y);
                    let _ = LineTo(dc, x - d / 2 - 1, y + d + 1);
                }
                let _ = RestoreDC(dc, saved);
            }
            ReleaseDC(Some(win), dc);
        }
    })
}

#[test]
fn menu_key_skips_escaped_ampersands_and_finds_localized_mnemonics() {
    let pick = |s: &str| letter(&s.encode_utf16().collect::<Vec<_>>());
    assert_eq!(pick("Blur && &Sharpen"), Some(b'S' as u16));
    assert_eq!(pick("效果(&T)"), Some(b'T' as u16));
    assert_eq!(pick("Example 003"), Some(b'E' as u16));
    assert_eq!(pick(""), None);
}
