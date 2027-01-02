//! One byte of arbitrary data. Print a fixed-width, editable field and
//! record each host request, including the byte count passed back on paste.
use after_effects_sys as ae;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

const BAD: ae::PF_Err = ae::PF_Err_BAD_CALLBACK_PARAM as _;
const OOM: ae::PF_Err = ae::PF_Err_OUT_OF_MEMORY as _;
type Status<T> = Result<T, ae::PF_Err>;

fn scan(bytes: &[u8]) -> Status<u8> {
    let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
    let Some([a, b, c]) = bytes.strip_prefix(b"#") else {
        return Err(BAD);
    };
    if ![a, b, c].iter().all(|n| n.is_ascii_digit()) {
        return Err(BAD);
    }
    u8::try_from(u16::from(a - b'0') * 100 + u16::from(b - b'0') * 10 + u16::from(c - b'0'))
        .map_err(|_| BAD)
}

#[test]
fn clipboard_field_is_bounded_by_the_supplied_length() {
    assert_eq!(scan(b"#007"), Ok(7));
    assert_eq!(scan(b"#255\0"), Ok(255));
    for malformed in [b"" as &[u8], b"#256", b"#001\0\0", b"#00\n", b"1234"] {
        assert_eq!(scan(malformed), Err(BAD));
    }
}

unsafe fn create(
    u: &ae::PF_UtilCallbacks,
    destination: *mut ae::PF_ArbitraryH,
    value: u8,
) -> Status<()> {
    let (Some(new), Some(lock), Some(unlock), Some(dispose)) = (
        u.host_new_handle,
        u.host_lock_handle,
        u.host_unlock_handle,
        u.host_dispose_handle,
    ) else {
        return Err(BAD);
    };
    // SAFETY: the host provides an output slot for a new one-byte handle.
    unsafe {
        let slot = destination.as_mut().ok_or(BAD)?;
        let h = new(1);
        if h.is_null() {
            return Err(OOM);
        }
        let data = lock(h).cast::<u8>();
        if data.is_null() {
            dispose(h);
            return Err(OOM);
        }
        data.write(value);
        unlock(h);
        *slot = h;
    }
    Ok(())
}

unsafe fn read(u: &ae::PF_UtilCallbacks, h: ae::PF_ArbitraryH) -> Status<u8> {
    if h.is_null() {
        return Err(BAD);
    }
    let (Some(lock), Some(unlock)) = (u.host_lock_handle, u.host_unlock_handle) else {
        return Err(BAD);
    };
    // SAFETY: this parameter owns a single byte in each locked handle.
    unsafe {
        let v = *lock(h).cast::<u8>().as_ref().ok_or(BAD)?;
        unlock(h);
        Ok(v)
    }
}

unsafe fn call(
    u: &ae::PF_UtilCallbacks,
    e: &ae::PF_ArbParamsExtra,
    details: &mut String,
) -> Status<()> {
    if e.id != 81 {
        return Err(BAD);
    }
    // SAFETY: each tag selects exactly one argument block. All memory access
    // stays within the host's buffers, even for an invalid clipboard field.
    unsafe {
        match e.which_function as i64 {
            f if f == ae::PF_Arbitrary_NEW_FUNC as i64 => create(u, e.u.new_func_params.arbPH, 7)?,
            f if f == ae::PF_Arbitrary_DISPOSE_FUNC as i64 => {
                let h = e.u.dispose_func_params.arbH;
                if !h.is_null() {
                    u.host_dispose_handle.ok_or(BAD)?(h);
                }
            }
            f if f == ae::PF_Arbitrary_COPY_FUNC as i64 => {
                let p = e.u.copy_func_params;
                create(u, p.dst_arbPH, read(u, p.src_arbH)?)?;
            }
            f if f == ae::PF_Arbitrary_FLAT_SIZE_FUNC as i64 => {
                *e.u.flat_size_func_params
                    .flat_data_sizePLu
                    .as_mut()
                    .ok_or(BAD)? = 1;
            }
            f if f == ae::PF_Arbitrary_FLATTEN_FUNC as i64 => {
                let p = e.u.flatten_func_params;
                if p.buf_sizeLu < 1 {
                    return Err(BAD);
                }
                *p.flat_dataPV.cast::<u8>().as_mut().ok_or(BAD)? = read(u, p.arbH)?;
            }
            f if f == ae::PF_Arbitrary_UNFLATTEN_FUNC as i64 => {
                let p = e.u.unflatten_func_params;
                if p.buf_sizeLu != 1 {
                    return Err(BAD);
                }
                create(u, p.arbPH, *p.flat_dataPV.cast::<u8>().as_ref().ok_or(BAD)?)?;
            }
            f if f == ae::PF_Arbitrary_INTERP_FUNC as i64 => {
                let p = e.u.interp_func_params;
                let a = f64::from(read(u, p.left_arbH)?);
                let b = f64::from(read(u, p.right_arbH)?);
                create(u, p.interpPH, (a + (b - a) * p.tF).round() as u8)?;
            }
            f if f == ae::PF_Arbitrary_COMPARE_FUNC as i64 => {
                let p = e.u.compare_func_params;
                *p.compareP.as_mut().ok_or(BAD)? = if read(u, p.a_arbH)? == read(u, p.b_arbH)? {
                    ae::PF_ArbCompare_EQUAL as _
                } else {
                    ae::PF_ArbCompare_NOT_EQUAL as _
                };
            }
            f if f == ae::PF_Arbitrary_PRINT_SIZE_FUNC as i64 => {
                *e.u.print_size_func_params
                    .print_sizePLu
                    .as_mut()
                    .ok_or(BAD)? = 5;
                *details = "size=5".into();
            }
            f if f == ae::PF_Arbitrary_PRINT_FUNC as i64 => {
                let p = e.u.print_func_params;
                let text = format!("#{:03}\0", read(u, p.arbH)?);
                *details = format!(
                    "size={} flags={} bytes={:?}",
                    p.print_sizeLu,
                    p.print_flags,
                    text.as_bytes()
                );
                if p.print_bufferPC.is_null() || (p.print_sizeLu as usize) < text.len() {
                    return Err(BAD);
                }
                p.print_bufferPC
                    .cast::<u8>()
                    .copy_from_nonoverlapping(text.as_ptr(), text.len());
            }
            f if f == ae::PF_Arbitrary_SCAN_FUNC as i64 => {
                let p = e.u.scan_func_params;
                let n = p.bytes_to_scanLu as usize;
                if p.bufPC.is_null() || n > 64 {
                    *details = format!("size={n}");
                    return Err(BAD);
                }
                let bytes = std::slice::from_raw_parts(p.bufPC.cast::<u8>(), n);
                *details = format!("size={n} bytes={bytes:?}");
                create(u, p.arbPH, scan(bytes)?)?;
            }
            _ => return Err(BAD),
        }
    }
    Ok(())
}

/// # Safety
/// Standard effect arguments from the host, valid through this command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    params: ae::PF_ParamList,
    output: *mut ae::PF_LayerDef,
    extra: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: command-specific inputs and output slots belong to the caller.
    unsafe {
        if cmd as i64 == ae::PF_Cmd_GLOBAL_SETUP as i64 {
            (*out).my_version = 1 << 19;
        } else if cmd as i64 == ae::PF_Cmd_PARAMS_SETUP as i64 {
            let i = &*input;
            let mut def: ae::PF_ParamDef = std::mem::zeroed();
            def.uu.id = 81;
            def.param_type = ae::PF_Param_ARBITRARY_DATA;
            def.name_do_not_use_directly[0] = b'A' as _;
            def.u.arb_d.id = 81;
            let Some(u) = i.utils.as_ref() else {
                return BAD;
            };
            let Some(add) = i.inter.add_param else {
                return BAD;
            };
            let marker = |name: &str| {
                log::folder()
                    .as_ref()
                    .is_some_and(|d| d.join(name).is_file())
            };
            let empty = marker("empty-default");
            if marker("supervise") {
                def.flags = ae::PF_ParamFlag_SUPERVISE as _;
            }
            if !empty && let Err(e) = create(u, &raw mut def.u.arb_d.dephault, 7) {
                return e;
            }
            (*out).num_params = 2;
            let err = add(i.effect_ref, -1, &mut def);
            log::note(
                "add_param",
                if empty { "empty" } else { "provided" },
                "setup",
                err,
                "",
            );
            if err != 0
                && !empty
                && let Some(drop_handle) = u.host_dispose_handle
            {
                drop_handle(def.u.arb_d.dephault);
            }
            return err;
        } else if cmd as i64 == ae::PF_Cmd_USER_CHANGED_PARAM as i64 {
            // Report the same byte as an edit. The host can suppress the
            // redundant key only after asking the effect to compare it.
            let def = &mut **params.add(1);
            if read(&*(*input).utils, def.u.arb_d.value) != Ok(7) {
                return BAD;
            }
            def.uu.change_flags = ae::PF_ChangeFlag_CHANGED_VALUE as _;
        } else if cmd as i64 == ae::PF_Cmd_ARBITRARY_CALLBACK as i64 {
            static SERIAL: AtomicU32 = AtomicU32::new(0);
            let Some(e) = extra.cast::<ae::PF_ArbParamsExtra>().as_ref() else {
                return BAD;
            };
            let Some(u) = (*input).utils.as_ref() else {
                return BAD;
            };
            let order = SERIAL.fetch_add(1, Ordering::Relaxed);
            let mut details = String::new();
            let err = call(u, e, &mut details).err().unwrap_or(0);
            log::note(
                "PF_Arbitrary",
                "81",
                &e.which_function.to_string(),
                err,
                &format!("index={order} {details}"),
            );
            return err;
        } else if cmd as i64 == ae::PF_Cmd_RENDER as i64 {
            let i = &*input;
            let Some(copy) = i.utils.as_ref().and_then(|u| u.copy) else {
                return BAD;
            };
            return copy(
                i.effect_ref,
                &mut (**params).u.ld,
                output,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
        }
    }
    0
}
