//! Window menu commands. Mutation is allowed only after the project and comp gates.
use super::*;

static IDS: [AtomicI32; 32] = [const { AtomicI32::new(0) }; 32];
static PENDING: AtomicU32 = AtomicU32::new(0);
const STATIC: usize = 0;
const UPDATES: usize = 1;
const PANEL: usize = 2;
const LABELS: &[&CStr] = &[
    c"BAE Static",
    c"BAE Updates",
    c"BAE Test Panel",
    c"BAE Save Test",
    c"BAE Camera Film",
    c"BAE Floaters 0",
    c"BAE Floaters 1",
    c"BAE Focus Enter",
    c"BAE Focus Leave",
    c"BAE Playback",
    c"BAE Idle Generic",
    c"BAE Idle Audio",
    c"BAE Mask Add",
    c"BAE Mask Replace",
    c"BAE Mask Modes",
    c"BAE Mask Inspect",
    c"BAE Null On",
    c"BAE Null Off",
    c"BAE Characters On",
    c"BAE Characters Off",
    c"BAE Layer Inspect",
    c"BAE Panel State",
];

unsafe fn playback() -> Option<()> {
    // SAFETY: the most recently used view can be absent, even on a live item.
    unsafe {
        let items =
            get::<ae::AEGP_ItemSuite9>(ae::kAEGPItemSuite, ae::kAEGPItemSuiteVersion9 as _)?;
        let views = get::<ae::AEGP_ItemViewSuite1>(
            ae::kAEGPItemViewSuite,
            ae::kAEGPItemViewSuiteVersion1 as _,
        )?;
        for n in ["BAE Play", "BAE Peer"] {
            let Some(i) = find(n) else { continue };
            let mut view = null_mut();
            let e = items.AEGP_GetItemMRUView?(i, &mut view);
            record("view", e, &format!("{n} present={}", !view.is_null()));
            if e == 0 && !view.is_null() {
                let mut time = ae::A_Time { value: 0, scale: 0 };
                let mut playing = 0;
                let e = views.AEGP_GetItemViewPlaybackTime?(view, &mut playing, &mut time);
                record(
                    "playback",
                    e,
                    &format!("{n} preview={playing} t={}/{}", time.value, time.scale),
                );
            }
        }
        Some(())
    }
}

static SAVED: AtomicU32 = AtomicU32::new(0);
unsafe fn focus(enter: bool) -> Option<()> {
    // SAFETY: one restore per accepted save. Leave can be invoked from the
    // pending idle hook after the tester changes the foreground application.
    unsafe {
        let a = get::<ae::PF_AdvAppSuite2>(ae::kPFAdvAppSuite, ae::kPFAdvAppSuiteVersion2 as _)?;
        if enter && SAVED.load(Ordering::Acquire) == 0 {
            for _ in 0..2 {
                let e = a.PF_SaveBackgroundState?();
                record("save background", e, "");
                if e != 0 {
                    break;
                }
                SAVED.fetch_add(1, Ordering::AcqRel);
                record("foreground", a.PF_ForceForeground?(), "");
            }
        } else if !enter {
            for _ in 0..SAVED.swap(0, Ordering::AcqRel) {
                record("restore background", a.PF_RestoreBackgroundState?(), "");
            }
        }
        Some(())
    }
}

unsafe fn run(index: usize) -> Option<()> {
    // SAFETY: suite calls are confined to the command hook.
    unsafe {
        if index <= UPDATES {
            return Some(());
        }
        if index == PANEL || index == 21 {
            return panel::toggle(index == PANEL);
        }
        if index == 8 {
            UNTIL.with_borrow_mut(|at| {
                *at = Some(std::time::Instant::now() + std::time::Duration::from_secs(3))
            });
            PENDING.store(8, Ordering::Release);
            return Some(());
        }
        let (n, i) = active()?;
        match index {
            3 if n == "BAE Save" => {
                let a = get::<ae::PF_AdvAppSuite2>(
                    ae::kPFAdvAppSuite,
                    ae::kPFAdvAppSuiteVersion2 as _,
                )?;
                record("save disposable project", a.PF_SaveProject?(), "");
            }
            4 if n == "BAE Film" => film(comp(i)?, true)?,
            5 | 6 => {
                let u = get::<ae::AEGP_UtilitySuite6>(
                    ae::kAEGPUtilitySuite,
                    ae::kAEGPUtilitySuiteVersion6 as _,
                )?;
                record(
                    "floaters",
                    u.AEGP_ShowHideAllFloaters?((index == 6).into()),
                    if index == 6 { "1" } else { "0" },
                );
            }
            7 => focus(true)?,
            9 => playback()?,
            10 | 11 => PENDING.store(index as _, Ordering::Release),
            12..=15 if n == "BAE Masks" => edits::masks(comp(i)?, index)?,
            16..=20 if n == "BAE Flags" => edits::flags(comp(i)?, index)?,
            _ => return None,
        }
        Some(())
    }
}
thread_local! {static UNTIL:std::cell::RefCell<Option<std::time::Instant>>=const{std::cell::RefCell::new(None)};}
unsafe extern "C" fn idle(
    _: ae::AEGP_GlobalRefcon,
    _: ae::AEGP_IdleRefcon,
    _: *mut ae::A_long,
) -> E {
    if log::first("idle entered") {
        record("idle", 0, "first")
    }
    let action = PENDING.load(Ordering::Acquire);
    if action == 0
        || action == 8 && UNTIL.with_borrow(|at| at.is_some_and(|t| t > std::time::Instant::now()))
    {
        return 0;
    }
    PENDING.store(0, Ordering::Release);
    // SAFETY: reacquire handles now. No handles survive the earlier command.
    let result = unsafe {
        match action {
            8 => focus(false),
            10 => find("BAE Generic")
                .and_then(|i| comp(i))
                .and_then(|c| generic(c, 1)),
            11 => audio("idle"),
            _ => None,
        }
    };
    record(
        "idle done",
        0,
        &format!("action={action} answered={}", result.is_some()),
    );
    0
}

unsafe extern "C" fn command(
    _: ae::AEGP_GlobalRefcon,
    _: ae::AEGP_CommandRefcon,
    cmd: ae::AEGP_Command,
    _: ae::AEGP_HookPriority,
    _: ae::A_Boolean,
    handled: *mut ae::A_Boolean,
) -> E {
    let Some(index) = IDS
        .iter()
        .position(|v| cmd != 0 && v.load(Ordering::Acquire) == cmd)
    else {
        return 0;
    };
    // SAFETY: a matching command and an optional result slot.
    unsafe {
        if let Some(h) = handled.as_mut() {
            *h = 1
        }
        record("command", 0, &LABELS[index].to_string_lossy());
        if run(index).is_none() {
            record("skipped", 0, "check fixture, selection or suite")
        }
    }
    0
}
unsafe extern "C" fn update(
    _: ae::AEGP_GlobalRefcon,
    _: ae::AEGP_UpdateMenuRefcon,
    window: ae::AEGP_WindowType,
) -> E {
    // SAFETY: only commands inserted by this bundle are enabled.
    unsafe {
        if let Some(c) =
            get::<ae::AEGP_CommandSuite1>(ae::kAEGPCommandSuite, ae::kAEGPCommandSuiteVersion1 as _)
        {
            for (index, id) in IDS.iter().enumerate() {
                let key = id.load(Ordering::Acquire);
                if key == 0 || index == STATIC {
                    continue;
                }
                if let Some(enable) = c.AEGP_EnableCommand {
                    let err = enable(key);
                    if log::first(&format!("update {key} {err}")) {
                        record(
                            "update",
                            err,
                            &format!("{} window={window}", LABELS[index].to_string_lossy()),
                        );
                    }
                }
            }
        }
    }
    0
}

pub(super) unsafe fn install(first: usize, end: usize) -> Option<()> {
    // SAFETY: the hook functions and all labels have static lifetime.
    unsafe {
        let c = get::<ae::AEGP_CommandSuite1>(
            ae::kAEGPCommandSuite,
            ae::kAEGPCommandSuiteVersion1 as _,
        )?;
        let h = get::<ae::AEGP_RegisterSuite5>(
            ae::kAEGPRegisterSuite,
            ae::kAEGPRegisterSuiteVersion5 as _,
        )?;
        for index in (first..end).chain((first == PANEL).then_some(21)) {
            let mut key = 0;
            let name = LABELS[index];
            if c.AEGP_GetUniqueCommand?(&mut key) != 0 {
                return None;
            }
            let e = c.AEGP_InsertMenuCommand?(
                key,
                name.as_ptr(),
                ae::AEGP_Menu_WINDOW as _,
                ae::AEGP_MENU_INSERT_SORTED as _,
            );
            record("insert command", e, &name.to_string_lossy());
            if e != 0 {
                continue;
            }
            IDS[index].store(key, Ordering::Release);
            if index != UPDATES {
                record(
                    "command hook",
                    h.AEGP_RegisterCommandHook?(
                        owner(),
                        ae::AEGP_HP_BeforeAE as _,
                        key,
                        Some(command),
                        null_mut(),
                    ),
                    &name.to_string_lossy(),
                );
            }
        }
        if first != STATIC {
            record(
                "update hook",
                h.AEGP_RegisterUpdateMenuHook?(owner(), Some(update), null_mut()),
                &LABELS[first].to_string_lossy(),
            );
        }
        if first >= PANEL {
            record(
                "idle hook",
                h.AEGP_RegisterIdleHook?(owner(), Some(idle), null_mut()),
                &LABELS[first].to_string_lossy(),
            );
        }
        if first == PANEL {
            panel::register()?
        }
        Some(())
    }
}
macro_rules! general {
    ($sym:ident,$from:expr,$to:expr) => {
        /// # Safety
        /// The host passes the process suite broker and this bundle's ID.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $sym(
            basic: *mut ae::SPBasicSuite,
            _: ae::A_long,
            _: ae::A_long,
            id: ae::AEGP_PluginID,
            _: *mut ae::AEGP_GlobalRefcon,
        ) -> E {
            BASIC.store(basic, Ordering::Release);
            OWNER.store(id, Ordering::Release);
            // SAFETY: host entry, valid until the plug-in unloads.
            unsafe { if install($from, $to).is_some() { 0 } else { 1 } }
        }
    };
}
general!(StaticMain, 0, 1);
general!(UpdatesMain, 1, 2);
general!(GeneralMain, 3, 21);

pub(super) unsafe fn audio(when: &str) -> Option<()> {
    // SAFETY: unlock before disposing, and read only verified stereo f32 data.
    unsafe {
        let r =
            get::<ae::AEGP_RenderSuite5>(ae::kAEGPRenderSuite, ae::kAEGPRenderSuiteVersion5 as _)?;
        let s = get::<ae::AEGP_SoundDataSuite1>(
            ae::kAEGPSoundDataSuite,
            ae::kAEGPSoundDataVersion1 as _,
        )?;
        for n in ["BAE Peer", "BAE Mono.wav"] {
            let Some(i) = find(n) else {
                record("missing audio fixture", 1, n);
                continue;
            };
            let start = ae::A_Time { value: 0, scale: 1 };
            let duration = ae::A_Time {
                value: 1,
                scale: 100,
            };
            let mut fmt = ae::AEGP_SoundDataFormat {
                sample_rateF: 48000.,
                encoding: ae::AEGP_SoundEncoding_FLOAT as _,
                bytes_per_sampleL: 4,
                num_channelsL: 2,
            };
            let mut h = null_mut();
            let e = r.AEGP_RenderNewItemSoundData?(
                i,
                &start,
                &duration,
                &fmt,
                None,
                null_mut(),
                &mut h,
            );
            record("audio", e, &format!("{when} {n} present={}", !h.is_null()));
            if e != 0 || h.is_null() {
                continue;
            }
            let mut count = 0;
            let mut p = null_mut();
            if s.AEGP_GetSoundDataFormat?(h, &mut fmt) == 0
                && s.AEGP_GetNumSamples?(h, &mut count) == 0
            {
                record(
                    "audio format",
                    0,
                    &format!(
                        "{n} count={count} channels={} rate={} bytes={} enc={}",
                        fmt.num_channelsL, fmt.sample_rateF, fmt.bytes_per_sampleL, fmt.encoding
                    ),
                );
                if (1..=48000).contains(&count)
                    && fmt.num_channelsL == 2
                    && fmt.bytes_per_sampleL == 4
                    && fmt.encoding == ae::AEGP_SoundEncoding_FLOAT as i32
                    && s.AEGP_LockSoundDataSamples?(h, &mut p) == 0
                {
                    if !p.is_null() {
                        let data = std::slice::from_raw_parts(p.cast::<f32>(), count as usize * 2);
                        let mut peak = [0f32; 2];
                        for pair in data.as_chunks::<2>().0 {
                            for j in 0..2 {
                                peak[j] = peak[j].max(pair[j].abs())
                            }
                        }
                        record(
                            "audio samples",
                            0,
                            &format!(
                                "{when} {n} first={:?} last={:?} peak={peak:?}",
                                &data[..2],
                                &data[data.len() - 2..]
                            ),
                        );
                    }
                    s.AEGP_UnlockSoundDataSamples?(h);
                }
            }
            s.AEGP_DisposeSoundData?(h);
        }
        Some(())
    }
}
