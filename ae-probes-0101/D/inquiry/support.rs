//! Suite ownership and access to the named disposable test project.
use super::*;
pub(super) struct Table<T> {
    name: &'static [u8],
    version: i32,
    table: *const T,
}

impl<T> std::ops::Deref for Table<T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: acquired with the matching table type, released on drop.
        unsafe { &*self.table }
    }
}

impl<T> Drop for Table<T> {
    fn drop(&mut self) {
        // SAFETY: this is the pair used for the successful acquisition.
        unsafe {
            let b = &*BASIC.load(Ordering::Acquire);
            if let Some(release) = b.ReleaseSuite {
                release(self.name.as_ptr().cast(), self.version);
            }
        }
    }
}

/// # Safety
/// The name and version identify the table T. The host still owns its basic suite.
pub(super) unsafe fn get<T>(name: &'static [u8], version: i32) -> Option<Table<T>> {
    let mut at = null();
    // SAFETY: as above. Write the address into a local.
    unsafe {
        let b = BASIC.load(Ordering::Acquire).as_ref()?;
        let e = b.AcquireSuite?(name.as_ptr().cast(), version, &mut at);
        if e != 0 || at.is_null() {
            record("acquire", e, &String::from_utf8_lossy(name));
            return None;
        }
    }
    Some(Table {
        name,
        version,
        table: at.cast(),
    })
}

pub(super) type Item = ae::AEGP_ItemH;
pub(super) type Layer = ae::AEGP_LayerH;
pub(super) type Comp = ae::AEGP_CompH;
pub(super) fn owner() -> i32 {
    OWNER.load(Ordering::Acquire)
}
pub(super) unsafe fn text(h: ae::AEGP_MemHandle) -> Option<String> {
    if h.is_null() {
        return None;
    }
    // SAFETY: a newly returned UTF-16 handle belongs to this caller.
    unsafe {
        let m =
            get::<ae::AEGP_MemorySuite1>(ae::kAEGPMemorySuite, ae::kAEGPMemorySuiteVersion1 as _)?;
        let mut size = 0;
        let mut p = null_mut();
        let mut value = None;
        if m.AEGP_GetMemHandleSize?(h, &mut size) == 0
            && (2..=131072).contains(&size)
            && m.AEGP_LockMemHandle?(h, &mut p) == 0
        {
            if !p.is_null() {
                let data = std::slice::from_raw_parts(p.cast::<u16>(), size as usize / 2);
                if let Some(end) = data.iter().position(|v| *v == 0) {
                    value = String::from_utf16(&data[..end]).ok();
                }
            }
            m.AEGP_UnlockMemHandle?(h);
        }
        m.AEGP_FreeMemHandle?(h);
        value
    }
}
pub(super) unsafe fn project() -> Option<ae::AEGP_ProjectH> {
    // SAFETY: examine the current project only. Never log the full path.
    unsafe {
        let p = get::<ae::AEGP_ProjSuite6>(ae::kAEGPProjSuite, ae::kAEGPProjSuiteVersion6 as _)?;
        let (mut h, mut path) = (null_mut(), null_mut());
        if p.AEGP_GetProjectByIndex?(0, &mut h) != 0
            || h.is_null()
            || p.AEGP_GetProjectPath?(h, &mut path) != 0
        {
            return None;
        }
        let name = text(path)?;
        if name.rsplit(['/', ':', '\\']).next() != Some("BAE-D-0101.aep") {
            return None;
        }
        Some(h)
    }
}
pub(super) unsafe fn name(item: Item) -> Option<String> {
    // SAFETY: item is live for this selector.
    unsafe {
        let mut h = null_mut();
        let items =
            get::<ae::AEGP_ItemSuite9>(ae::kAEGPItemSuite, ae::kAEGPItemSuiteVersion9 as _)?;
        if item.is_null() || items.AEGP_GetItemName?(owner(), item, &mut h) != 0 {
            return None;
        }
        text(h)
    }
}
pub(super) unsafe fn find(wanted: &str) -> Option<Item> {
    // SAFETY: use the current project and its own item enumeration.
    unsafe {
        let p = project()?;
        let i = get::<ae::AEGP_ItemSuite9>(ae::kAEGPItemSuite, ae::kAEGPItemSuiteVersion9 as _)?;
        let mut at = null_mut();
        if i.AEGP_GetFirstProjItem?(p, &mut at) != 0 {
            return None;
        }
        for _ in 0..256 {
            if at.is_null() {
                break;
            }
            if name(at).as_deref() == Some(wanted) {
                return Some(at);
            }
            if i.AEGP_GetNextProjItem?(p, at, &mut at) != 0 {
                break;
            }
        }
        None
    }
}
pub(super) unsafe fn comp(item: Item) -> Option<Comp> {
    // SAFETY: only return a successfully converted composition.
    unsafe {
        let mut h = null_mut();
        let c = get::<ae::AEGP_CompSuite12>(ae::kAEGPCompSuite, ae::kAEGPCompSuiteVersion12 as _)?;
        (c.AEGP_GetCompFromItem?(item, &mut h) == 0 && !h.is_null()).then_some(h)
    }
}
pub(super) unsafe fn layer(c: Comp, index: i32) -> Option<Layer> {
    // SAFETY: the suite checks the zero-based index.
    unsafe {
        let mut h = null_mut();
        let l = get::<ae::AEGP_LayerSuite9>(ae::kAEGPLayerSuite, ae::kAEGPLayerSuiteVersion9 as _)?;
        (l.AEGP_GetCompLayerByIndex?(c, index, &mut h) == 0 && !h.is_null()).then_some(h)
    }
}
pub(super) unsafe fn active() -> Option<(String, Item)> {
    // SAFETY: all handles are read within this call.
    unsafe {
        project()?;
        let i = get::<ae::AEGP_ItemSuite9>(ae::kAEGPItemSuite, ae::kAEGPItemSuiteVersion9 as _)?;
        let mut h = null_mut();
        if i.AEGP_GetActiveItem?(&mut h) != 0 {
            return None;
        }
        let n = name(h)?;
        n.starts_with("BAE ").then_some((n, h))
    }
}
pub(super) unsafe fn current(input: &ae::PF_InData) -> Option<(String, Item, Layer)> {
    // SAFETY: the effect, its layer and its parent comp all belong to this call.
    unsafe {
        let own = get::<ae::AEGP_PFInterfaceSuite1>(
            ae::kAEGPPFInterfaceSuite,
            ae::kAEGPPFInterfaceSuiteVersion1 as _,
        )?;
        let layers =
            get::<ae::AEGP_LayerSuite9>(ae::kAEGPLayerSuite, ae::kAEGPLayerSuiteVersion9 as _)?;
        let comps =
            get::<ae::AEGP_CompSuite12>(ae::kAEGPCompSuite, ae::kAEGPCompSuiteVersion12 as _)?;
        let (mut l, mut c, mut i) = (null_mut(), null_mut(), null_mut());
        if own.AEGP_GetEffectLayer?(input.effect_ref, &mut l) != 0
            || l.is_null()
            || layers.AEGP_GetLayerParentComp?(l, &mut c) != 0
            || c.is_null()
            || comps.AEGP_GetItemFromComp?(c, &mut i) != 0
        {
            return None;
        }
        let n = name(i)?;
        n.starts_with("BAE ").then_some((n, i, l))
    }
}
pub(super) unsafe fn first_effect(l: Layer) -> Option<ae::AEGP_EffectRefH> {
    // SAFETY: only a layer in a fixture that names this test is passed.
    unsafe {
        let effects =
            get::<ae::AEGP_EffectSuite5>(ae::kAEGPEffectSuite, ae::kAEGPEffectSuiteVersion5 as _)?;
        let mut h = null_mut();
        (effects.AEGP_GetLayerEffectByIndex?(owner(), l, 0, &mut h) == 0 && !h.is_null())
            .then_some(h)
    }
}
pub(super) unsafe fn generic(c: Comp, from: i32) -> Option<()> {
    // SAFETY: the exact test match name is mandatory. The private payload is
    // synchronous, and the receiving probe does not dereference it.
    unsafe {
        let effects =
            get::<ae::AEGP_EffectSuite5>(ae::kAEGPEffectSuite, ae::kAEGPEffectSuiteVersion5 as _)?;
        let h = first_effect(layer(c, 1)?)?;
        let mut key = 0;
        let mut buf = [0i8; 512];
        if effects.AEGP_GetInstalledKeyFromLayerEffect?(h, &mut key) == 0
            && effects.AEGP_GetEffectMatchName?(key, buf.as_mut_ptr()) == 0
        {
            let yes = buf
                .iter()
                .take_while(|v| **v != 0)
                .map(|v| *v as u8)
                .eq(b"BAE Session Answers".iter().copied());
            if yes {
                let mut payload = from;
                let t = ae::A_Time { value: 3, scale: 2 };
                let e = effects.AEGP_EffectCallGeneric?(
                    owner(),
                    h,
                    &t,
                    ae::PF_Cmd_COMPLETELY_GENERAL as _,
                    (&raw mut payload).cast(),
                );
                record("EffectCallGeneric", e, &format!("caller={from} t=3/2"));
            } else {
                record("Generic skipped", 0, "wrong target")
            }
        }
        effects.AEGP_DisposeEffect?(h);
        Some(())
    }
}
pub(super) unsafe fn film(c: Comp, change: bool) -> Option<()> {
    // SAFETY: BAE Film has a camera on the first layer.
    unsafe {
        let l = layer(c, 0)?;
        let camera =
            get::<ae::AEGP_CameraSuite2>(ae::kAEGPCameraSuite, ae::kAEGPCameraSuiteVersion2 as _)?;
        let read = |step: &str| {
            let (mut units, mut value) = (0, 0.);
            let e = camera.AEGP_GetCameraFilmSize.unwrap()(l, &mut units, &mut value);
            record(step, e, &format!("units={units} size={value}"));
            (e, units, value)
        };
        let (e, _, _) = read(if change { "film before" } else { "film render" });
        if change && e == 0 {
            for axis in [
                ae::AEGP_FilmSizeUnits_HORIZONTAL,
                ae::AEGP_FilmSizeUnits_VERTICAL,
                ae::AEGP_FilmSizeUnits_DIAGONAL,
            ] {
                let mut mm = 36.;
                let e = camera.AEGP_SetCameraFilmSize?(l, axis as _, &mut mm);
                record("set film", e, &format!("axis={axis} in=36 out={mm}"));
                read("film after");
            }
        }
        Some(())
    }
}
