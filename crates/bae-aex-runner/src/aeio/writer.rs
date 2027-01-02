//! The RGB movie sequence recorded with B3ow in AE 26.2.1. All callbacks
//! here run on the plug-in thread. A frame crosses the process boundary once.
use bae_aex_host::ipc::{MovieAlpha, MovieSound, MovieSpec};
use std::ptr::{null, null_mut};

use super::{Depth, Formats, Module, WORLD_SLACK, World, ae, file_name};
use crate::aegp::output::{Spec, restore};

/// A private copy of the output settings and the open sequence in one runner.
pub struct Movie {
    module: Module,
    settings: Option<Spec>,
    spec: Spec,
    size: [u32; 2],
    len: usize,
    frame: i32,
    started: bool,
    alpha: MovieAlpha,
    sound: Option<MovieSound>,
    samples: u64,
    clock: bae_model::FrameRate,
}

const DEFAULT: i32 = ae::AEIO_Err_USE_DFLT_CALLBACK as _;

fn checked(name: &str, err: i32) -> Result<(), String> {
    if err == 0 {
        Ok(())
    } else {
        Err(format!("{name} failed ({err})"))
    }
}

// Queries and optional cleanup can defer to the host. StartAdding,
// AddFrame and EndAdding write private data and must succeed themselves.
macro_rules! query {
    ($movie:ident, $name:ident $(, $arg:ident = $value:expr)*) => {{
        if let Some(call) = $movie.module.calls.$name {
            let _doing = crate::crash::doing(stringify!($name));
            $(let $arg = $value;)*
            // SAFETY: this module owns the live spec. The call site supplies
            // the typed local buffer(s), borrowed only during this call.
            let err = unsafe { call(&mut $movie.module.basic(), $movie.spec.handle() $(, $arg)*) };
            if err != DEFAULT {
                checked(stringify!($name), err)?;
            }
        }
    }};
}

unsafe extern "C" fn interrupted(signal: *mut std::ffi::c_void) -> i32 {
    use std::sync::atomic::{AtomicU8, Ordering};
    if signal.is_null() {
        return 0;
    }
    // SAFETY: AddFrame lends the reserved last byte of the mapping. The
    // other process writes it atomically, never as part of the image.
    if unsafe { AtomicU8::from_ptr(signal.cast()) }.load(Ordering::Relaxed) != 0 {
        517 // The Stop button in AE 26.2.1.
    } else {
        0
    }
}

unsafe extern "C" fn progress(signal: *mut std::ffi::c_void, _: i32, _: i32) -> i32 {
    // SAFETY: both callbacks receive the same borrowed flag.
    unsafe { interrupted(signal) }
}

impl Formats {
    fn prepare(&self, setup: &mut MovieSpec) -> Result<Movie, String> {
        let module = self
            .modules
            .get(setup.format.index)
            .filter(|m| m.format == setup.format)
            .ok_or("no such AEIO writer")?;
        let size = setup.size;
        let len = setup
            .format
            .movie
            .and_then(|m| m.argb_bytes(size))
            .filter(|_| setup.fps > 0)
            .ok_or("invalid AEIO movie dimensions or rate")?;
        let path = setup
            .path
            .to_str()
            .filter(|s| !s.contains('\0'))
            .ok_or("invalid file name")?;
        let movie = Movie {
            module: module.clone(),
            settings: None,
            spec: Spec::new(
                path,
                size.map(|v| v as i32),
                setup.fps,
                setup.timing,
                restore(std::mem::take(&mut setup.options)),
            ),
            size,
            len,
            frame: 0,
            started: false,
            samples: 0,
            clock: crate::aegp::output::movie_clock(setup.timing),
            alpha: setup.alpha,
            sound: setup.sound,
        };
        movie.spec.set_picture(setup.picture)?;
        movie
            .spec
            .set_color(setup.cicp, std::mem::take(&mut setup.icc))?;
        movie.spec.set_alpha(movie.alpha);
        if let Some(s) = movie.sound {
            if !module.format.movie.is_some_and(|m| m.audio) || s.len_for(1).is_none() {
                return Err("unsupported AEIO audio".into());
            }
            movie.spec.set_sound(s);
        }
        movie.init()?;
        Ok(movie)
    }

    /// The editor gets a private spec. AE calls it with no sample and reads
    /// flat settings only on acceptance. Never call StartAdding in this mode.
    pub fn movie_options(&self, mut setup: MovieSpec) -> Result<Option<Vec<u8>>, String> {
        let movie = self.prepare(&mut setup)?;
        query!(movie, AEIO_OutputInfoChanged);
        let choose = movie
            .module
            .calls
            .AEIO_UserOptionsDialog
            .ok_or("missing AEIO_UserOptionsDialog")?;
        let mut changed = 0;
        let err = {
            let _doing = crate::crash::doing("AEIO_UserOptionsDialog");
            // SAFETY: the live output is private to this process and changed
            // is borrowed for the synchronous dialog. AE passed no sample.
            unsafe {
                choose(
                    &mut movie.module.basic(),
                    movie.spec.handle(),
                    null(),
                    &mut changed,
                )
            }
        };
        const CANCEL: i32 = ae::AEIO_Err_USER_CANCEL as _;
        if err == CANCEL || err == DEFAULT {
            return Ok(None);
        }
        checked("AEIO_UserOptionsDialog", err)?;
        if changed == 0 {
            return Ok(None);
        }
        let flat = movie
            .flatten()?
            .ok_or("missing AEIO_GetFlatOutputOptions")?;
        crate::aegp::output::take_flat(flat).map(Some)
    }

    /// Initialize an independent render copy from the selected settings.
    pub fn begin_movie(&self, mut setup: MovieSpec) -> Result<Movie, String> {
        let mut movie = self.prepare(&mut setup)?;
        let (_, wide) = file_name(&setup.path)?;
        query!(movie, AEIO_SetOutputFile, path = wide.as_ptr());
        query!(movie, AEIO_OutputInfoChanged);
        movie.negotiate()?;
        if movie.alpha != MovieAlpha::Rgb && !movie.spec.matches_alpha(movie.alpha) {
            return Err("AEIO writer does not support requested 32-bit alpha".into());
        }
        if let Some(flat) = movie.flatten()? {
            let render = movie.spec.render_copy(flat.cast());
            movie.settings = Some(std::mem::replace(&mut movie.spec, render));
            movie.init()?;
            movie.negotiate()?;
        }
        if movie.alpha != MovieAlpha::Rgb {
            movie.check_depth()?;
        }
        movie.spec.start(setup.frames)?;
        let module = &movie.module;
        let start = module
            .calls
            .AEIO_StartAdding
            .ok_or("missing AEIO_StartAdding")?;
        {
            let _doing = crate::crash::doing("AEIO_StartAdding");
            // SAFETY: the output and options stay live through EndAdding.
            let err = unsafe { start(&mut module.basic(), movie.spec.handle(), 0) };
            if let Err(first) = checked("AEIO_StartAdding", err) {
                let _ = movie.flush();
                return Err(first);
            }
        }
        movie.started = true;
        movie.negotiate()?;
        // AE also polls the suffix while displaying the queue. Those
        // variable UI queries are not part of the frame/finish protocol.
        Ok(movie)
    }
}

impl Movie {
    fn init(&self) -> Result<(), String> {
        let mut interacted = 0;
        query!(self, AEIO_InitOutputSpec, flag = &mut interacted);
        Ok(())
    }

    fn flatten(&self) -> Result<Option<ae::AEIO_Handle>, String> {
        let Some(flatten) = self.module.calls.AEIO_GetFlatOutputOptions else {
            return Ok(None);
        };
        let mut flat = null_mut();
        let _doing = crate::crash::doing("AEIO_GetFlatOutputOptions");
        // SAFETY: the module supplies a separate handle. No address is
        // ever serialized and the live options remain owned by the spec.
        let err = unsafe { flatten(&mut self.module.basic(), self.spec.handle(), &mut flat) };
        if err == DEFAULT {
            return Ok(None);
        }
        checked("AEIO_GetFlatOutputOptions", err)?;
        if !flat.is_null() && flat.cast() == self.spec.options() {
            return Err("AEIO_GetFlatOutputOptions reused live options".into());
        }
        Ok(Some(flat))
    }

    fn sizes(&self) -> Result<(), String> {
        let (mut free, mut used) = (0, 0);
        query!(self, AEIO_GetSizes, space = &mut free, length = &mut used);
        Ok(())
    }

    fn info(&self) -> Result<(), String> {
        // SAFETY: the verbiage is a group of plain character arrays.
        let mut info: ae::AEIO_Verbiage = unsafe { std::mem::zeroed() };
        query!(self, AEIO_GetOutputInfo, text = &mut info);
        Ok(())
    }

    fn close(&mut self) -> Result<(), String> {
        // AE 26.2.1 calls Flush directly after EndAdding, including on
        // interruption. A failing Flush suppresses WriteLabels.
        let end = self.end();
        let flush = self.flush();
        end?;
        flush?;
        let mut written = 0;
        query!(self, AEIO_WriteLabels, labels = &mut written);
        Ok(())
    }

    /// The output clock for scheduling the mix, before reducing its fraction.
    pub fn clock(&self) -> bae_model::FrameRate {
        self.clock
    }

    pub fn layout(&self) -> Option<MovieSound> {
        self.sound
    }

    fn negotiate(&mut self) -> Result<(), String> {
        if self.sound.is_some() {
            self.sound = Some(self.spec.layout().ok_or("unsupported AEIO audio layout")?);
        }
        Ok(())
    }

    fn check_sound(&self) -> Result<(), String> {
        if self.sound.is_some_and(|s| !self.spec.accepts(s)) {
            return Err("AEIO writer changed the PCM layout".into());
        }
        Ok(())
    }

    pub fn sound(&mut self, count: u32, map: &[u8]) -> Result<(), String> {
        if self.frame < 0 {
            return Err("AEIO movie already failed".into());
        }
        let frame = std::mem::replace(&mut self.frame, -1);
        let s = self.sound.ok_or("silent AEIO movie")?;
        let n = s.len_for(count).ok_or("invalid AEIO sample count")?;
        if map.len() <= n {
            return Err("short AEIO sound block".into());
        }
        self.info()?;
        self.sizes()?;
        self.check_sound()?;
        let rate = u64::from(s.rate);
        let (value, scale) = if self.samples == 0 {
            // The first block starts at 0/24 or 0/2997 for the measured
            // 24 and 23.976 fps exports. Subsequent whole seconds use n/1.
            let (mut a, mut b) = (self.clock.num, self.clock.den);
            if a == 0 || b == 0 {
                return Err("invalid AEIO movie clock".into());
            }
            while b != 0 {
                (a, b) = (b, a % b);
            }
            (0, self.clock.num / a)
        } else if self.samples.is_multiple_of(rate) {
            (self.samples / rate, 1)
        } else {
            (self.samples, s.rate)
        };
        let time = ae::A_Time {
            value: i32::try_from(value).map_err(|_| "AEIO sound duration overflow")?,
            scale,
        };
        let call = self
            .module
            .calls
            .AEIO_AddSoundChunk
            .ok_or("missing AEIO_AddSoundChunk")?;
        let _doing = crate::crash::doing("AEIO_AddSoundChunk");
        // SAFETY: the live spec describes exactly n bytes starting at the
        // shared base. The sender waits for our reply before reusing them.
        let err = unsafe {
            call(
                &mut self.module.basic(),
                self.spec.handle(),
                &time,
                count,
                map.as_ptr().cast(),
            )
        };
        checked("AEIO_AddSoundChunk", err)?;
        self.samples += u64::from(count);
        self.frame = frame;
        Ok(())
    }

    fn check_depth(&self) -> Result<(), String> {
        const RGB: i32 = ae::AEIO_SupportedDepthFlags_DEPTH_24 as _;
        const ARGB: i32 = ae::AEIO_SupportedDepthFlags_DEPTH_32 as _;
        let mut depths = RGB;
        query!(self, AEIO_GetDepths, bits = &mut depths);
        let with_alpha = self.alpha != MovieAlpha::Rgb;
        let requested = if with_alpha { ARGB } else { RGB };
        if depths & requested == 0 || !self.spec.matches_alpha(self.alpha) {
            return Err(if with_alpha {
                "AEIO writer does not support requested 32-bit alpha"
            } else {
                "AEIO writer does not support 24-bit RGB"
            }
            .into());
        }
        Ok(())
    }

    /// Append exactly one frame. A rejected frame poisons this sequence.
    pub fn append(&mut self, mapping: &mut [u8]) -> Result<(), String> {
        if self.frame < 0 {
            return Err("AEIO movie already failed".into());
        }
        let index = std::mem::replace(&mut self.frame, -1);
        if mapping.len() <= self.len + WORLD_SLACK {
            return Err("short AEIO output frame".into());
        }
        if index != 0 {
            self.sizes()?;
        }
        self.sizes()?;
        self.check_depth()?;
        let (signal, mapping) = mapping.split_last_mut().unwrap();
        let world = World {
            width: self.size[0],
            height: self.size[1],
            depth: Depth::Eight,
            origin: [0; 2],
            pixels: &mut mapping[..self.len],
        }
        .layer();
        let mut interrupt = ae::AEIO_InterruptFuncs {
            refcon: std::ptr::from_mut(signal).cast(),
            abort0: Some(interrupted),
            progress0: Some(progress),
        };
        let add = self
            .module
            .calls
            .AEIO_AddFrame
            .ok_or("missing AEIO_AddFrame")?;
        {
            let _doing = crate::crash::doing("AEIO_AddFrame");
            // SAFETY: one uncompressed full frame in the checked shared
            // mapping. Neither the world nor the interrupt hooks escape.
            let err = unsafe {
                add(
                    &mut self.module.basic(),
                    self.spec.handle(),
                    index,
                    1,
                    &world,
                    null(),
                    0,
                    &mut interrupt,
                )
            };
            checked("AEIO_AddFrame", err)?;
        }
        self.sizes()?;
        self.info()?;
        self.frame = index.checked_add(1).ok_or("too many AEIO frames")?;
        Ok(())
    }

    fn end(&mut self) -> Result<(), String> {
        self.started = false;
        let end = self
            .module
            .calls
            .AEIO_EndAdding
            .ok_or("missing AEIO_EndAdding")?;
        let _doing = crate::crash::doing("AEIO_EndAdding");
        // SAFETY: called once per successful StartAdding on the same spec.
        let err = unsafe { end(&mut self.module.basic(), self.spec.handle(), 0) };
        checked("AEIO_EndAdding", err)
    }

    fn flush(&mut self) -> Result<(), String> {
        // The callback table belongs to this movie. Take the slot before
        // calling, so a failed cleanup is never retried during Drop.
        let Some(flush) = self.module.calls.AEIO_Flush.take() else {
            return Ok(());
        };
        let _doing = crate::crash::doing("AEIO_Flush");
        // SAFETY: the module's output spec is still live after EndAdding.
        let err = unsafe { flush(&mut self.module.basic(), self.spec.handle()) };
        if err == DEFAULT {
            Ok(())
        } else {
            checked("AEIO_Flush", err)
        }
    }

    /// Finish the stream and give the module a chance to clean up its state.
    pub fn finish(mut self) -> Result<(), String> {
        if self.frame <= 0 {
            return Err("no complete AEIO movie".into());
        }
        self.sizes()?;
        self.info()?;
        self.sizes()?;
        self.close()
    }
}

impl Drop for Movie {
    fn drop(&mut self) {
        // Unstarted settings specs only receive DisposeOutputOptions.
        if self.started {
            let _ = self.info();
            let _ = self.sizes();
            if let Err(e) = self.close() {
                crate::eprintln!("bae-aex-runner: {e} during cleanup");
            }
        }
        if let Some(dispose) = self.module.calls.AEIO_DisposeOutputOptions {
            for spec in std::iter::once(&self.spec).chain(self.settings.as_ref()) {
                if let Some(handle) = spec.live_options() {
                    let _doing = crate::crash::doing("AEIO_DisposeOutputOptions");
                    // SAFETY: one final callback per independent option handle.
                    unsafe { dispose(&mut self.module.basic(), handle) };
                }
            }
        }
    }
}
