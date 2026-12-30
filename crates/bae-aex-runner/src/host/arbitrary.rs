//! Ownership and comparison of a plug-in's arbitrary parameters.

use super::*;

impl Module {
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

    pub(super) fn flat_default(
        &self,
        index: usize,
        default: ae::PF_ArbitraryH,
    ) -> Result<Vec<u8>, Error> {
        if default.is_null()
            && let Some(new) = self.new_arbitrary(index)
        {
            let flat = self.flatten(index, new);
            self.dispose_arbitrary([(index, new)]);
            return flat;
        }
        self.flatten(index, default)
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

    /// Two serialized versions may differ only in an effect's scratch
    /// data. Never suppress a change on the strength of a missing callback.
    pub(super) fn unchanged_arbitrary(&self, frame: &FrameCall, index: usize) -> bool {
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
        if old.is_null() || old == edited {
            return false;
        }
        let mut order = ae::PF_ArbCompare_NOT_EQUAL as ae::PF_ArbCompareResult;
        let result = self.arbitrary(index, ae::PF_Arbitrary_COMPARE_FUNC as u32, |e, refcon| {
            e.u.compare_func_params.refconPV = refcon;
            e.u.compare_func_params.a_arbH = old;
            e.u.compare_func_params.b_arbH = edited;
            e.u.compare_func_params.compareP = &mut order;
        });
        self.dispose_arbitrary([(index, old)]);
        result.is_ok() && order == ae::PF_ArbCompare_EQUAL as ae::PF_ArbCompareResult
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
                            *e.u.new_func_params.arbPH = made(7);
                        }
                        f if f == ae::PF_Arbitrary_COPY_FUNC as u32 => {
                            let p = e.u.copy_func_params;
                            *p.dst_arbPH = made(read(p.src_arbH));
                        }
                        f if f == ae::PF_Arbitrary_COMPARE_FUNC as u32 => {
                            let p = e.u.compare_func_params;
                            *p.compareP = if read(p.a_arbH) & 127 == read(p.b_arbH) & 127 {
                                ae::PF_ArbCompare_EQUAL as _
                            } else {
                                ae::PF_ArbCompare_NOT_EQUAL as _
                            };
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

    #[test]
    fn arbitrary_defaults_are_private_and_equality_is_the_plugins() {
        let default = |module: &Module| {
            let params = module.params();
            let ParamKind::ArbitraryData { default_flat, .. } = &params[0].kind else {
                panic!("expected an arbitrary parameter");
            };
            assert_eq!(default_flat, &[7]);
        };
        let edit = |module: &Module, value| {
            let ask = dialog(DialogAction::Changed(1), vec![value]);
            module.answer(ask, Asks::none()).unwrap().values
        };
        let module = set_up("New", entry::<false>);
        default(&module);
        let changed = vec![(1, Value::Bytes(vec![8].into()))];
        assert_eq!(edit(&module, ParamValue::None), changed);
        assert!(edit(&module, ParamValue::Arbitrary(vec![3])).is_empty());
        assert_eq!(edit(&module, ParamValue::Arbitrary(vec![7])), changed);
        assert_eq!(LIVE.get(), 0);
        let module = set_up("Copy", entry::<true>);
        assert_eq!(edit(&module, ParamValue::None), changed);
        default(&module);
        assert_eq!(LIVE.get(), 1);
        // SAFETY: the effect owns its default throughout setup and use.
        let handle = unsafe { module.params[1].u.arb_d.dephault };
        module.dispose_arbitrary(vec![(1, handle)]);
        assert_eq!(LIVE.get(), 0);
    }
}
