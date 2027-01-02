//! Ownership and comparison of a plug-in's arbitrary parameters.

use super::*;
use bae_model::Bytes;
use serde_json::Value as Json;
use std::fmt::Write as _;

#[derive(Debug, PartialEq)]
enum ArbitraryKeys {
    Data(Vec<Bytes>),
    Text(Vec<String>),
}

const HEADER: &str = "Adobe After Effects 9.0 Keyframe Data";
const END: &str = "End of Keyframe Data";

/// Conversion is atomic. Internal copies retain the original bytes and easing.
pub(crate) fn key_column(data: Json) -> Option<Json> {
    type Column = (PathBuf, u32, u32, [String; 2], Json);
    let (plugin, effect, disk, labels, values): Column = serde_json::from_value(data).ok()?;
    if labels
        .iter()
        .any(|label| label.contains(['\t', '\n', '\r', '\0']))
    {
        return None;
    }
    let label = format!("Effects\t{}\t{}", labels[0], labels[1]);
    let module = Module::load(&plugin, effect as usize).ok()?;
    let index = module
        .params()
        .iter()
        .find(|p| p.disk_id.0 == disk && matches!(p.kind, ParamKind::ArbitraryData { .. }))?
        .index;
    if let Some(text) = values.as_str() {
        let (seconds, rows) = parse(text, &label)?;
        let ArbitraryKeys::Data(data) = module.arbitrary_keys(index, ArbitraryKeys::Text(rows))?
        else {
            return None;
        };
        return serde_json::to_value(seconds.into_iter().zip(data).collect::<Vec<_>>()).ok();
    }
    type KeyTimes = Vec<(f64, Bytes)>;
    let (fps, width, height, aspect, keys): (f64, u32, u32, f64, KeyTimes) =
        serde_json::from_value(values).ok()?;
    if keys.is_empty() || fps <= 0. || aspect <= 0. {
        return None;
    }
    let (times, data): (Vec<_>, Vec<_>) = keys.into_iter().unzip();
    let ArbitraryKeys::Text(rows) = module.arbitrary_keys(index, ArbitraryKeys::Data(data))? else {
        return None;
    };
    let mut text = format!(
        "{HEADER}\n\n\tUnits Per Second\t{fps}\n\tSource Width\t{width}\n\tSource Height\t{height}\n\tSource Pixel Aspect Ratio\t{aspect}\n\tComp Pixel Aspect Ratio\t{aspect}\n\nLayer\n{label}\n\tFrame\t\t\n"
    );
    for (time, value) in times.into_iter().zip(rows) {
        let value = value.trim_end_matches(['\r', '\n']);
        if value.is_empty() || value.contains(['\r', '\n']) {
            return None;
        }
        writeln!(text, "\t{}\t{value}", time * fps).ok()?;
    }
    writeln!(text, "\n{END}").ok()?;
    Some(Json::String(text.replace('\n', "\r\n")))
}

/// Take one matching text property, keeping tabs inside the plug-in's own
/// representation. Reject mixed columns and incomplete clipboard records.
fn parse(text: &str, label: &str) -> Option<(Vec<f64>, Vec<String>)> {
    let mut lines = text.lines();
    let header = lines.next()?.trim();
    if !header.starts_with("Adobe After Effects ") || !header.ends_with(" Keyframe Data") {
        return None;
    }
    let mut rate = None;
    let mut found = false;
    let mut frames = Vec::new();
    let mut rows = Vec::new();
    for line in lines {
        if line.trim().is_empty() || line.trim() == "Layer" {
            continue;
        }
        if line.trim() == END {
            let first = frames.iter().copied().reduce(f64::min)?;
            let fps = rate?;
            for frame in &mut frames {
                *frame = (*frame - first) / fps;
                if !frame.is_finite()
                    || *frame >= i64::MAX as f64 / bae_model::Time::FLICKS_PER_SECOND as f64
                {
                    return None;
                }
            }
            return Some((frames, rows));
        }
        if line == label && !found {
            found = true;
            continue;
        }
        let (key, value) = line.strip_prefix('\t')?.split_once('\t')?;
        if found {
            if key.trim() == "Frame" {
                continue;
            }
            let frame = key.trim().parse::<f64>().ok()?;
            if !frame.is_finite() || value.is_empty() {
                return None;
            }
            frames.push(frame);
            rows.push(value.to_owned());
        } else if key.trim() == "Units Per Second" {
            let fps = value.trim().parse::<f64>().ok()?;
            if !fps.is_finite() || fps <= 0. {
                return None;
            }
            rate = Some(fps);
        }
    }
    None
}

impl Module {
    /// Convert a column atomically. An unsupported selector must leave the
    /// binary clipboard available, and must not tear down the loaded effect.
    fn arbitrary_keys(&self, index: u32, keys: ArbitraryKeys) -> Option<ArbitraryKeys> {
        let index = index as usize;
        if index == 0 || self.params.get(index)?.param_type != ae::PF_Param_ARBITRARY_DATA {
            return None;
        }
        match keys {
            ArbitraryKeys::Data(values) => values
                .iter()
                .map(|v| self.print_key(index, v))
                .collect::<Option<_>>()
                .map(ArbitraryKeys::Text),
            ArbitraryKeys::Text(rows) => rows
                .iter()
                .map(|s| self.scan_key(index, s))
                .collect::<Option<_>>()
                .map(ArbitraryKeys::Data),
        }
    }

    fn print_key(&self, index: usize, flat: &[u8]) -> Option<String> {
        let h = self.unflatten(index, flat).ok()?;
        if h.is_null() {
            return None;
        }
        let result = (|| {
            let mut size: ae::A_u_long = 0;
            self.arbitrary(
                index,
                ae::PF_Arbitrary_PRINT_SIZE_FUNC as u32,
                |e, refcon| {
                    e.u.print_size_func_params.refconPV = refcon;
                    e.u.print_size_func_params.arbH = h;
                    e.u.print_size_func_params.print_sizePLu = &mut size;
                },
            )
            .ok()?;
            // Bound a bad length from the plug-in before allocating a text cell.
            if size == 0 || size > 16 * 1024 * 1024 {
                return None;
            }
            let mut buf = vec![0u8; size as usize];
            self.arbitrary(index, ae::PF_Arbitrary_PRINT_FUNC as u32, |e, refcon| {
                e.u.print_func_params.refconPV = refcon;
                e.u.print_func_params.arbH = h;
                e.u.print_func_params.print_flags = ae::PF_ArbPrint_NONE as _;
                e.u.print_func_params.print_sizeLu = size;
                e.u.print_func_params.print_bufferPC = buf.as_mut_ptr().cast();
            })
            .ok()?;
            let end = buf.iter().position(|b| *b == 0)?;
            buf.truncate(end);
            String::from_utf8(buf).ok().filter(|s| !s.is_empty())
        })();
        self.release_key(index, h);
        result
    }

    fn scan_key(&self, index: usize, text: &str) -> Option<bae_model::Bytes> {
        let line = std::ffi::CString::new(text).ok()?;
        let size = line.as_bytes().len().try_into().ok()?;
        let mut h = std::ptr::null_mut();
        let scanned = self.arbitrary(index, ae::PF_Arbitrary_SCAN_FUNC as u32, |e, refcon| {
            e.u.scan_func_params.refconPV = refcon;
            e.u.scan_func_params.bufPC = line.as_ptr();
            e.u.scan_func_params.bytes_to_scanLu = size;
            e.u.scan_func_params.arbPH = &mut h;
        });
        if h.is_null() {
            return None;
        }
        let result = scanned.and_then(|()| self.flatten(index, h));
        self.release_key(index, h);
        result.ok().map(Into::into)
    }

    fn release_key(&self, index: usize, h: ae::PF_ArbitraryH) {
        // SAFETY: arbitrary_keys checked the parameter type. Some plug-ins
        // return a borrowed default on failure.
        if h != unsafe { self.params[index].u.arb_d.dephault } {
            self.dispose_arbitrary([(index, h)]);
        }
    }

    /// Ask for a new value only when the plug-in did not provide a default.
    fn new_arbitrary(&self, index: usize) -> Option<ae::PF_ArbitraryH> {
        let mut handle = std::ptr::null_mut();
        self.arbitrary(index, ae::PF_Arbitrary_NEW_FUNC as u32, |e, refcon| {
            e.u.new_func_params.refconPV = refcon;
            e.u.new_func_params.arbPH = &mut handle;
        })
        .ok()?;
        (!handle.is_null()).then_some(handle)
    }

    /// The frame normally owns an unflattened value. The few interactive
    /// calls with no value of their own must not edit the shared default.
    pub(super) fn for_edit(
        &self,
        index: usize,
        def: &mut ae::PF_ParamDef,
    ) -> Option<ae::PF_ArbitraryH> {
        // SAFETY: the caller checked the definition's type.
        let arb = unsafe { &mut def.u.arb_d };
        if !arb.value.is_null() && arb.value != arb.dephault {
            return None;
        }
        let made = if arb.dephault.is_null() {
            self.new_arbitrary(index)?
        } else {
            self.copy(index, arb.dephault)?
        };
        arb.value = made;
        Some(made)
    }

    /// Equal for rendering need not mean identical when the project is
    /// reopened. Only skip an edit if both the plug-in and its bytes agree.
    pub(super) fn unchanged_arbitrary(
        &self,
        frame: &FrameCall,
        index: usize,
        bytes: &[u8],
    ) -> bool {
        let Some(ParamValue::Arbitrary(before)) = frame.values.get(index - 1) else {
            return false;
        };
        if frame
            .animation
            .params
            .iter()
            .any(|k| k.param as usize + 1 == index)
        {
            return false;
        }
        // SAFETY: the caller checked the definition's type.
        let edited = unsafe { frame.defs[index].u.arb_d.value };
        if edited.is_null() {
            return false;
        }
        let Ok(old) = self.unflatten(index, before) else {
            return false;
        };
        // SAFETY: this parameter has arbitrary data. A shared default is borrowed.
        let default = unsafe { frame.defs[index].u.arb_d.dephault };
        if old.is_null() || old == edited || old == default {
            return false;
        }
        // AE compares two private copies, then releases both and the previous
        // value. Never pass the editor's live handle to a comparison callback.
        let Some(a) = self
            .copy(index, old)
            .filter(|&h| h != edited && h != default)
        else {
            self.dispose_arbitrary([(index, old)]);
            return false;
        };
        let Some(b) = self
            .copy(index, edited)
            .filter(|&h| h != a && h != old && h != default)
        else {
            self.dispose_arbitrary([(index, a), (index, old)]);
            return false;
        };
        let mut order = ae::PF_ArbCompare_NOT_EQUAL as ae::PF_ArbCompareResult;
        let result = self.arbitrary(index, ae::PF_Arbitrary_COMPARE_FUNC as u32, |e, refcon| {
            e.u.compare_func_params.refconPV = refcon;
            e.u.compare_func_params.a_arbH = a;
            e.u.compare_func_params.b_arbH = b;
            e.u.compare_func_params.compareP = &mut order;
        });
        self.dispose_arbitrary([(index, a), (index, b), (index, old)]);
        result.is_ok()
            && order == ae::PF_ArbCompare_EQUAL as ae::PF_ArbCompareResult
            && bytes == before.as_slice()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::dialog::Asks;
    use crate::host::dialog::tests::{dialog, set_up};
    use bae_aex_host::ipc::DialogAction;
    use bae_model::Value;
    use std::cell::Cell;

    thread_local! {
        static LIVE: Cell<i32> = const { Cell::new(0) };
        static NEW: Cell<u32> = const { Cell::new(0) };
        static COPIED: Cell<u32> = const { Cell::new(0) };
        static COMPARED: Cell<u32> = const { Cell::new(0) };
        static SHARE: Cell<bool> = const { Cell::new(false) };
        static DECLINE: Cell<bool> = const { Cell::new(false) };
    }

    fn made(value: u8) -> ae::PF_ArbitraryH {
        LIVE.set(LIVE.get() + 1);
        Box::into_raw(Box::new(value)).cast()
    }

    /// The upper bit is scratch storage. Only the plug-in knows that a
    /// value with that bit set still means the same thing.
    unsafe extern "C" fn entry<const DEFAULT: bool>(
        cmd: ae::PF_Cmd,
        input: *mut ae::PF_InData,
        out: *mut ae::PF_OutData,
        params: ae::PF_ParamList,
        _: *mut ae::PF_LayerDef,
        extra: *mut c_void,
    ) -> ae::PF_Err {
        // SAFETY: the command selects the arguments. All non-null handles
        // are one-byte values allocated by this effect.
        unsafe {
            let read = |handle: ae::PF_ArbitraryH| *handle.cast::<u8>();
            match cmd as u32 {
                c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                    let mut def: ae::PF_ParamDef = std::mem::zeroed();
                    def.param_type = ae::PF_Param_ARBITRARY_DATA;
                    def.flags = ae::PF_ParamFlag_SUPERVISE as _;
                    def.u.arb_d.id = 81;
                    if DEFAULT {
                        def.u.arb_d.dephault = made(7);
                    }
                    (*input).inter.add_param.unwrap()((*input).effect_ref, -1, &mut def);
                    (*out).num_params = 2;
                }
                c if c == ae::PF_Cmd_USER_CHANGED_PARAM as u32 => {
                    let def = &mut **params.add(1);
                    let Some(v) = def.u.arb_d.value.cast::<u8>().as_mut() else {
                        return 1;
                    };
                    *v = if *v == 7 { 8 } else { *v | 128 };
                    def.uu.change_flags = ae::PF_ChangeFlag_CHANGED_VALUE as _;
                }
                c if c == ae::PF_Cmd_ARBITRARY_CALLBACK as u32 => {
                    let e = &*extra.cast::<ae::PF_ArbParamsExtra>();
                    if e.id != 81 {
                        return 1;
                    }
                    match e.which_function as u32 {
                        f if f == ae::PF_Arbitrary_NEW_FUNC as u32 => {
                            NEW.set(NEW.get() + 1);
                            *e.u.new_func_params.arbPH = made(7);
                        }
                        f if f == ae::PF_Arbitrary_COPY_FUNC as u32 => {
                            COPIED.set(COPIED.get() + 1);
                            let p = e.u.copy_func_params;
                            *p.dst_arbPH = if SHARE.get() {
                                p.src_arbH
                            } else {
                                made(read(p.src_arbH))
                            };
                        }
                        f if f == ae::PF_Arbitrary_COMPARE_FUNC as u32 => {
                            COMPARED.set(COMPARED.get() + 1);
                            if DECLINE.get() {
                                return 1;
                            }
                            let p = e.u.compare_func_params;
                            *p.compareP = if read(p.a_arbH) & 127 == read(p.b_arbH) & 127 {
                                ae::PF_ArbCompare_EQUAL as _
                            } else {
                                ae::PF_ArbCompare_NOT_EQUAL as _
                            };
                        }
                        f if f == ae::PF_Arbitrary_PRINT_SIZE_FUNC as u32 => {
                            let p = e.u.print_size_func_params;
                            *p.print_sizePLu = if read(p.arbH) == 255 { 0 } else { 5 };
                        }
                        f if f == ae::PF_Arbitrary_PRINT_FUNC as u32 => {
                            let p = e.u.print_func_params;
                            if p.print_flags != ae::PF_ArbPrint_NONE as i32 || p.print_sizeLu != 5 {
                                return 1;
                            }
                            let text = format!("#{:03}\0", read(p.arbH));
                            p.print_bufferPC
                                .cast::<u8>()
                                .copy_from_nonoverlapping(text.as_ptr(), 5);
                        }
                        f if f == ae::PF_Arbitrary_SCAN_FUNC as u32 => {
                            let p = e.u.scan_func_params;
                            *p.arbPH = made(0);
                            let text = std::ffi::CStr::from_ptr(p.bufPC).to_bytes();
                            if text.len() != p.bytes_to_scanLu as usize {
                                return 1;
                            }
                            let Some(value) = std::str::from_utf8(text)
                                .ok()
                                .and_then(|s| s.strip_prefix('#')?.parse::<u8>().ok())
                            else {
                                return 1;
                            };
                            *(*p.arbPH).cast::<u8>() = value;
                        }
                        f if f == ae::PF_Arbitrary_FLAT_SIZE_FUNC as u32 => {
                            if e.u.flat_size_func_params.arbH.is_null() {
                                return 1;
                            }
                            *e.u.flat_size_func_params.flat_data_sizePLu = 1;
                        }
                        f if f == ae::PF_Arbitrary_FLATTEN_FUNC as u32 => {
                            let p = e.u.flatten_func_params;
                            *p.flat_dataPV.cast::<u8>() = read(p.arbH);
                        }
                        f if f == ae::PF_Arbitrary_UNFLATTEN_FUNC as u32 => {
                            let p = e.u.unflatten_func_params;
                            if p.buf_sizeLu != 1 {
                                return 1;
                            }
                            *p.arbPH = made(*p.flat_dataPV.cast::<u8>());
                        }
                        f if f == ae::PF_Arbitrary_DISPOSE_FUNC as u32 => {
                            drop(Box::from_raw(e.u.dispose_func_params.arbH.cast::<u8>()));
                            LIVE.set(LIVE.get() - 1);
                        }
                        _ => return 1,
                    }
                }
                _ => {}
            }
        }
        0
    }

    fn default(module: &Module) {
        let params = module.params();
        let ParamKind::ArbitraryData { default_flat, .. } = &params[0].kind else {
            panic!("expected an arbitrary parameter");
        };
        assert_eq!(default_flat, &[7]);
    }

    fn edit(module: &Module, value: ParamValue) -> Vec<(u32, Value)> {
        let ask = dialog(DialogAction::Changed(1), vec![value]);
        module.answer(ask, Asks::none()).unwrap().values
    }

    #[test]
    fn only_an_edit_can_create_a_missing_arbitrary_value() {
        let module = set_up("New", entry::<false>);
        let before = NEW.get();
        let params = module.params();
        let ParamKind::ArbitraryData { default_flat, .. } = &params[0].kind else {
            panic!("expected an arbitrary parameter");
        };
        assert!(default_flat.is_empty());
        assert_eq!(NEW.get(), before);
        assert_eq!(
            edit(&module, ParamValue::None),
            [(1, Value::Bytes(vec![8].into()))]
        );
        assert_eq!(NEW.get(), before + 1);
        assert_eq!(LIVE.get(), 0);
    }

    #[test]
    fn a_private_copy_protects_the_default_even_if_the_plugin_aliased_it() {
        let module = set_up("Copy", entry::<true>);
        for share in [false, true] {
            SHARE.set(share);
            let before = COPIED.get();
            assert_eq!(
                edit(&module, ParamValue::None),
                [(1, Value::Bytes(vec![8].into()))]
            );
            assert!(COPIED.get() > before);
            default(&module);
            assert_eq!(LIVE.get(), 1);
        }
        SHARE.set(false);
        // SAFETY: the effect owns its default throughout setup and use.
        let handle = unsafe { module.params[1].u.arb_d.dephault };
        module.dispose_arbitrary([(1, handle)]);
        assert_eq!(LIVE.get(), 0);
    }

    #[test]
    fn an_equal_comparison_never_discards_new_serialized_bytes() {
        let module = set_up("Compare", entry::<false>);
        let before = COMPARED.get();
        let change = |b| edit(&module, ParamValue::Arbitrary(vec![b]));
        // Equal to the plug-in, different on disk. Reopening must see 131.
        assert_eq!(change(3), [(1, Value::Bytes(vec![131].into()))]);
        assert!(COMPARED.get() > before);
        assert!(change(131).is_empty());
        assert_eq!(change(7), [(1, Value::Bytes(vec![8].into()))]);
        DECLINE.set(true);
        assert_eq!(change(131), [(1, Value::Bytes(vec![131].into()))]);
        DECLINE.set(false);
        assert_eq!(LIVE.get(), 0);
    }

    #[test]
    fn arbitrary_clipboard_converts_whole_columns_and_releases_partial_scans() {
        let module = set_up("Text", entry::<false>);
        let data = || ArbitraryKeys::Data(vec![vec![31].into(), vec![9].into()]);
        let text = || ArbitraryKeys::Text(vec!["#031".into(), "#009".into()]);
        assert_eq!(module.arbitrary_keys(1, data()), Some(text()));
        assert_eq!(module.arbitrary_keys(1, text()), Some(data()));
        assert_eq!(module.arbitrary_keys(0, data()), None);
        assert_eq!(module.arbitrary_keys(2, text()), None);
        assert_eq!(
            module.arbitrary_keys(1, ArbitraryKeys::Data(vec![vec![255].into()])),
            None
        );
        assert_eq!(
            module.arbitrary_keys(1, ArbitraryKeys::Text(vec!["#001".into(), "x".into()])),
            None
        );
        assert_eq!(LIVE.get(), 0);
    }
}
