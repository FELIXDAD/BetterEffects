//! Effects in idle time (AEGP_ApplyEffect and what a plug-in does with the effect then): a
//! layer's are found, put on, changed and taken away through BAE's scripting, each a step
//! the user can undo, or one with the others of AEGP_StartUndoGroup.
//!
//! An effect's handle stays the same while others come and go above it. ([`super::idle`] has
//! the comps and layers.)

// SDK constants are u32 on macOS and i32 on Windows: casts are uniform.
#![allow(clippy::unnecessary_cast)]

use std::sync::Mutex;

use after_effects_sys as ae;

use super::idle::{self, TO_JSON, quoted};
use super::{bad, ok};

/// An effect a plug-in has a handle to.
struct Placed {
    /// Its layer's id.
    layer: u32,
    /// Its place among the layer's effects, from 1; 0 once it is gone.
    place: u32,
    match_name: String,
}

/// They go by their number here; a handle is one's address (boxed: it stays where it is).
#[allow(clippy::vec_box)]
static PLACED: Mutex<Vec<Box<Placed>>> = Mutex::new(Vec::new());

#[allow(clippy::vec_box)]
fn all() -> std::sync::MutexGuard<'static, Vec<Box<Placed>>> {
    PLACED.lock().unwrap_or_else(|e| e.into_inner())
}

/// The number of the effect `handle` is, if it is one of idle time.
pub(super) fn number(handle: ae::AEGP_EffectRefH) -> Option<u32> {
    let all = all();
    let at = all
        .iter()
        .position(|e| std::ptr::eq(&raw const **e, handle.cast()));
    at.map(|i| i as u32)
}

fn refused() -> ae::A_Err {
    crate::gaps::refused(ae::A_Err_GENERIC as ae::A_Err)
}

/// The handle of effect `place` of layer `layer`.
fn handle(layer: u32, place: u32, match_name: &str) -> ae::AEGP_EffectRefH {
    let mut all = all();
    let known = |e: &Placed| (e.layer, e.place, &*e.match_name) == (layer, place, match_name);
    let at = all.iter().position(|e| known(e)).unwrap_or_else(|| {
        all.push(Box::new(Placed {
            layer,
            place,
            match_name: match_name.to_owned(),
        }));
        all.len() - 1
    });
    (&raw mut *all[at]).cast()
}

/// The statements that make `e` effect `number` and `l` its layer.
fn of_effect(number: u32) -> Result<String, ae::A_Err> {
    let all = all();
    let e = all.get(number as usize).ok_or_else(bad)?;
    if e.place == 0 {
        return Err(refused());
    }
    let (layer, place, name) = (e.layer, e.place, quoted(&e.match_name));
    Ok(format!(
        "{TO_JSON} var l = app.project.layerByID({layer}); \
         if (!l) throw new Error('the layer is gone'); \
         var g = l.property('ADBE Effect Parade'); \
         var e = g.numProperties >= {place} ? g.property({place}) : null; \
         if (!e || e.matchName !== {name}) throw new Error('the effect is gone');"
    ))
}

/// Runs the ExtendScript `body` (a function body; `e` the effect, `g` the layer's effects,
/// `l` the layer): what it returns.
pub(super) fn on_effect(number: u32, body: &str) -> Result<String, ae::A_Err> {
    let effect = of_effect(number)?;
    idle::run(&format!("(function () {{ {effect} {body} }})()"))
}

/// [`on_effect`] with `p` the effect's parameter `param`.
pub(super) fn on_param(number: u32, param: u32, body: &str) -> Result<String, ae::A_Err> {
    let body = format!(
        "var p = e.property({param}); if (!p) throw new Error('no such parameter'); {body}"
    );
    on_effect(number, &body)
}

/// A number a script gave.
fn count(text: Result<String, ae::A_Err>) -> Result<u32, ae::A_Err> {
    text?.trim().parse().map_err(|_| refused())
}

/// AEGP_ApplyEffect: the effect with match name `name` at the end of the layer's.
pub(super) fn apply(layer: ae::AEGP_LayerH, name: &str) -> Result<ae::AEGP_EffectRefH, ae::A_Err> {
    let l = idle::layer(layer).ok_or_else(bad)?;
    let body = format!(
        "var g = l.property('ADBE Effect Parade'), n = {}; \
         if (!g || !g.canAddProperty(n)) throw new Error('the layer does not take ' + n); \
         g.addProperty(n); return String(g.numProperties);",
        quoted(name)
    );
    let place = count(idle::change_layer(layer, &body))?;
    Ok(handle(l.when.layer.id, place, name))
}

/// AEGP_GetLayerNumEffects.
pub(super) fn number_on(layer: &idle::IdleLayer) -> Result<u32, ae::A_Err> {
    let body = "var g = l.property('ADBE Effect Parade'); return String(g ? g.numProperties : 0);";
    count(idle::ask_layer(layer, body))
}

/// AEGP_GetLayerEffectByIndex: effect `index` from 0.
pub(super) fn by_index(
    layer: &idle::IdleLayer,
    index: ae::AEGP_EffectIndex,
) -> Result<ae::AEGP_EffectRefH, ae::A_Err> {
    let place = u32::try_from(index).map_err(|_| bad())? + 1;
    let body = format!(
        "var g = l.property('ADBE Effect Parade'); \
         return g && g.numProperties >= {place} ? g.property({place}).matchName : '';"
    );
    let name = idle::ask_layer(layer, &body)?;
    match name.is_empty() {
        true => Err(crate::gaps::refused(ae::A_Err_PARAMETER as ae::A_Err)),
        false => Ok(handle(layer.when.layer.id, place, &name)),
    }
}

/// The match name of effect `number`.
pub(super) fn name(number: u32) -> Option<String> {
    let all = all();
    Some(all.get(number as usize)?.match_name.clone())
}

/// Where the effects of a layer with effect `number` are after a change: `to` gives a place's
/// new one, 0 for one that is gone.
fn moved(number: u32, to: impl Fn(u32) -> u32) {
    let mut all = all();
    let Some(layer) = all.get(number as usize).map(|e| e.layer) else {
        return;
    };
    for e in all.iter_mut().filter(|e| e.layer == layer && e.place > 0) {
        e.place = to(e.place);
    }
}

fn place(number: u32) -> Result<u32, ae::A_Err> {
    let place = all().get(number as usize).map(|e| e.place);
    place.filter(|p| *p > 0).ok_or_else(refused)
}

/// AEGP_DeleteLayerEffect.
pub(super) fn delete(number: u32) -> Result<(), ae::A_Err> {
    let gone = place(number)?;
    on_effect(number, "e.remove();")?;
    moved(number, |p| match p.cmp(&gone) {
        std::cmp::Ordering::Less => p,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => p - 1,
    });
    Ok(())
}

/// AEGP_ReorderEffect: to the place `index` from 0.
pub(super) fn reorder(number: u32, index: ae::A_long) -> Result<(), ae::A_Err> {
    let (from, to) = (place(number)?, u32::try_from(index).map_err(|_| bad())? + 1);
    on_effect(number, &format!("e.moveTo({to});"))?;
    moved(number, |p| match p {
        _ if p == from => to,
        _ if from < p && p <= to => p - 1,
        _ if to <= p && p < from => p + 1,
        _ => p,
    });
    Ok(())
}

/// AEGP_DuplicateEffect: the copy is after it.
pub(super) fn duplicate(number: u32) -> Result<ae::AEGP_EffectRefH, ae::A_Err> {
    let copy = count(on_effect(
        number,
        "return String(e.duplicate().propertyIndex);",
    ))?;
    moved(number, |p| if p >= copy { p + 1 } else { p });
    let of = all()
        .get(number as usize)
        .map(|e| (e.layer, e.match_name.clone()));
    let (layer, name) = of.ok_or_else(bad)?;
    Ok(handle(layer, copy, &name))
}

/// Whether effect `number` is on.
pub(super) fn is_on(number: u32) -> Result<bool, ae::A_Err> {
    Ok(on_effect(number, "return String(e.enabled);")?.trim() == "true")
}

pub(super) fn turn(number: u32, on: bool) -> Result<(), ae::A_Err> {
    on_effect(number, &format!("e.enabled = {on};")).map(drop)
}

/// How many parameters it has, the layer it is on among them.
pub(super) fn params(number: u32) -> Result<u32, ae::A_Err> {
    // (AE has the compositing options after them.)
    let body = "var n = e.numProperties; \
                while (n > 0 && e.property(n).matchName === 'ADBE Effect Built In Params') n--; \
                return String(n + 1);";
    count(on_effect(number, body))
}

/// What kind of stream parameter `param` is.
pub(super) fn stream_type(number: u32, param: u32) -> Result<ae::AEGP_StreamType, ae::A_Err> {
    // PropertyValueType's, in AE's order from NO_VALUE on.
    const TYPES: [i64; 13] = [
        ae::AEGP_StreamType_NO_DATA as i64,
        ae::AEGP_StreamType_ThreeD_SPATIAL as i64,
        ae::AEGP_StreamType_ThreeD as i64,
        ae::AEGP_StreamType_TwoD_SPATIAL as i64,
        ae::AEGP_StreamType_TwoD as i64,
        ae::AEGP_StreamType_OneD as i64,
        ae::AEGP_StreamType_COLOR as i64,
        ae::AEGP_StreamType_ARB as i64,
        ae::AEGP_StreamType_MARKER as i64,
        ae::AEGP_StreamType_LAYER_ID as i64,
        ae::AEGP_StreamType_MASK_ID as i64,
        ae::AEGP_StreamType_MASK as i64,
        ae::AEGP_StreamType_TEXT_DOCUMENT as i64,
    ];
    let body = "return String(p.propertyType === PropertyType.PROPERTY ? \
                p.propertyValueType - PropertyValueType.NO_VALUE : 0);";
    let kind = count(on_param(number, param, body))?;
    let kind = TYPES.get(kind as usize).copied();
    Ok(kind.unwrap_or(TYPES[0]) as ae::AEGP_StreamType)
}

/// Its value at the comp time `at` (ExtendScript, in seconds).
pub(super) fn value(
    number: u32,
    param: u32,
    at: &str,
    pre_expression: bool,
) -> Result<ae::AEGP_StreamVal2, ae::A_Err> {
    let ty = stream_type(number, param)? as i64;
    // SAFETY: all-zero is a valid AEGP_StreamVal2 (numbers and null handles).
    let mut out: ae::AEGP_StreamVal2 = unsafe { std::mem::zeroed() };
    let of = |t: i64| t == ty;
    if of(ae::AEGP_StreamType_ARB as i64) {
        // (AE's is empty too.)
        return Ok(out);
    }
    let value = format!("p.valueAtTime({at}, {pre_expression})");
    // (A layer by its number in the comp.)
    let body = match of(ae::AEGP_StreamType_LAYER_ID as i64) {
        true => format!("var n = {value}; return j([n > 0 ? l.containingComp.layer(n).id : 0]);"),
        false => format!("return j([].concat({value}));"),
    };
    let text = on_param(number, param, &body)?;
    let v: Vec<f64> = serde_json::from_str(&text).map_err(|_| refused())?;
    let v = |i: usize| v.get(i).copied().unwrap_or(0.0);
    if of(ae::AEGP_StreamType_ThreeD_SPATIAL as i64) || of(ae::AEGP_StreamType_ThreeD as i64) {
        out.three_d = ae::AEGP_ThreeDVal {
            x: v(0),
            y: v(1),
            z: v(2),
        };
    } else if of(ae::AEGP_StreamType_TwoD_SPATIAL as i64) || of(ae::AEGP_StreamType_TwoD as i64) {
        out.two_d = ae::AEGP_TwoDVal { x: v(0), y: v(1) };
    } else if of(ae::AEGP_StreamType_OneD as i64) {
        out.one_d = v(0);
    } else if of(ae::AEGP_StreamType_COLOR as i64) {
        out.color = ae::AEGP_ColorVal {
            alphaF: v(3),
            redF: v(0),
            greenF: v(1),
            blueF: v(2),
        };
    } else if of(ae::AEGP_StreamType_LAYER_ID as i64) {
        out.layer_id = v(0) as _;
    } else if of(ae::AEGP_StreamType_MASK_ID as i64) {
        out.mask_id = v(0) as _;
    } else {
        return Err(crate::gaps::refused(ae::A_Err_PARAMETER as ae::A_Err));
    }
    Ok(out)
}

/// AEGP_SetStreamValue: what it is where it has no keyframes.
pub(super) fn set(number: u32, param: u32, v: &ae::AEGP_StreamVal2) -> Result<(), ae::A_Err> {
    let ty = stream_type(number, param)? as i64;
    let of = |t: i64| t == ty;
    // SAFETY: the union member of the stream's type.
    let value = unsafe {
        if of(ae::AEGP_StreamType_ThreeD_SPATIAL as i64) || of(ae::AEGP_StreamType_ThreeD as i64) {
            format!("[{}, {}, {}]", v.three_d.x, v.three_d.y, v.three_d.z)
        } else if of(ae::AEGP_StreamType_TwoD_SPATIAL as i64) || of(ae::AEGP_StreamType_TwoD as i64)
        {
            format!("[{}, {}]", v.two_d.x, v.two_d.y)
        } else if of(ae::AEGP_StreamType_OneD as i64) {
            v.one_d.to_string()
        } else if of(ae::AEGP_StreamType_COLOR as i64) {
            let c = v.color;
            format!("[{}, {}, {}, {}]", c.redF, c.greenF, c.blueF, c.alphaF)
        } else if of(ae::AEGP_StreamType_LAYER_ID as i64) {
            let id = v.layer_id;
            format!("({id} ? app.project.layerByID({id}).index : 0)")
        } else if of(ae::AEGP_StreamType_MASK_ID as i64) {
            v.mask_id.to_string()
        } else {
            return Err(crate::gaps::refused(ae::A_Err_PARAMETER as ae::A_Err));
        }
    };
    on_param(number, param, &format!("p.setValue({value});")).map(drop)
}

/// Writes `result` to the plug-in's out value.
///
/// # Safety
/// `out` is null or the plug-in's out value.
pub(super) unsafe fn put<T>(result: Result<T, ae::A_Err>, out: *mut T) -> ae::A_Err {
    // SAFETY: as the caller accepts.
    match (result, unsafe { out.as_mut() }) {
        (Ok(v), Some(out)) => {
            *out = v;
            ok()
        }
        (Ok(_), None) => bad(),
        (Err(e), _) => e,
    }
}

/// Gives what a change gave.
pub(super) fn done(result: Result<(), ae::A_Err>) -> ae::A_Err {
    result.map_or_else(|e| e, |()| ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aegp::function;
    use crate::aegp::layers::tests::{bae, comp};
    use crate::aegp::script::{item_handle, with_idle};

    /// In idle time a plug-in puts an effect on a layer, sets a parameter of it, reads it
    /// back, moves the effect and takes it away: every step a script BAE runs.
    #[test]
    fn effects_are_put_on_and_set_through_bae() {
        let _one = crate::host::ONE_CALL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        crate::aegp::installed_for_tests("BAE Idle Test", "Idle Test");
        let mut sent: Vec<String> = Vec::new();
        let mut script = |source: &str| {
            sent.push(source.to_owned());
            let answers = [
                ("g.addProperty(n)", "2"),
                ("return String(n + 1)", "4"),
                ("p.propertyValueType", "5"),
                ("String(e.enabled)", "true"),
                ("e.duplicate()", "3"),
                ("j([].concat(p.valueAtTime(", "[12.5]"),
            ];
            let known = answers.iter().find(|(part, _)| source.contains(part));
            known.map_or_else(|| bae(source), |(_, answer)| Ok((*answer).to_owned()))
        };
        with_idle(Some(comp()), 1, &mut script, || {
            // SAFETY: each slot holds the function of that name, with the SDK's signature;
            // every pointer is a local.
            unsafe {
                type FirstLayer = unsafe extern "C" fn(
                    ae::AEGP_CompH,
                    ae::A_long,
                    *mut ae::AEGP_LayerH,
                ) -> ae::A_Err;
                let layers = ae::kAEGPLayerSuiteVersion8 as i32;
                let first: FirstLayer = std::mem::transmute(function(
                    ae::kAEGPLayerSuite,
                    layers,
                    "AEGP_GetCompLayerByIndex",
                ));
                let mut layer = std::ptr::null_mut();
                assert_eq!(first(item_handle(9).cast(), 0, &mut layer), ok());

                let effects = |name| {
                    let version = ae::kAEGPEffectSuiteVersion5 as i32;
                    function(ae::kAEGPEffectSuite, version, name)
                };
                type Next = unsafe extern "C" fn(
                    ae::AEGP_InstalledEffectKey,
                    *mut ae::AEGP_InstalledEffectKey,
                ) -> ae::A_Err;
                type Name = unsafe extern "C" fn(
                    ae::AEGP_InstalledEffectKey,
                    *mut std::ffi::c_char,
                ) -> ae::A_Err;
                let next: Next = std::mem::transmute(effects("AEGP_GetNextInstalledEffect"));
                let name: Name = std::mem::transmute(effects("AEGP_GetEffectMatchName"));
                let mut key = 0;
                loop {
                    assert_eq!(next(key, &mut key), ok());
                    assert_ne!(key, 0, "it is installed");
                    let mut text = [0; 64];
                    assert_eq!(name(key, text.as_mut_ptr()), ok());
                    if std::ffi::CStr::from_ptr(text.as_ptr()) == c"BAE Idle Test" {
                        break;
                    }
                }
                type Apply = unsafe extern "C" fn(
                    ae::AEGP_PluginID,
                    ae::AEGP_LayerH,
                    ae::AEGP_InstalledEffectKey,
                    *mut ae::AEGP_EffectRefH,
                ) -> ae::A_Err;
                let apply: Apply = std::mem::transmute(effects("AEGP_ApplyEffect"));
                let mut effect = std::ptr::null_mut();
                assert_eq!(apply(1, layer, key, &mut effect), ok());
                assert_ne!(apply(1, layer, 0, &mut effect), ok());

                let streams = |name| {
                    let version = ae::kAEGPStreamSuiteVersion5 as i32;
                    function(ae::kAEGPStreamSuite, version, name)
                };
                type Stream = unsafe extern "C" fn(
                    ae::AEGP_PluginID,
                    ae::AEGP_EffectRefH,
                    ae::PF_ParamIndex,
                    *mut ae::AEGP_StreamRefH,
                ) -> ae::A_Err;
                let stream: Stream = std::mem::transmute(streams("AEGP_GetNewEffectStreamByIndex"));
                let mut amount = std::ptr::null_mut();
                // (Four parameters, the layer the first; it has no stream.)
                assert_ne!(stream(1, effect, 0, &mut amount), ok());
                assert_ne!(stream(1, effect, 4, &mut amount), ok());
                assert_eq!(stream(1, effect, 2, &mut amount), ok());
                type Value = unsafe extern "C" fn(
                    ae::AEGP_PluginID,
                    ae::AEGP_StreamRefH,
                    ae::AEGP_LTimeMode,
                    *const ae::A_Time,
                    ae::A_Boolean,
                    *mut ae::AEGP_StreamValue2,
                ) -> ae::A_Err;
                type Set = unsafe extern "C" fn(
                    ae::AEGP_PluginID,
                    ae::AEGP_StreamRefH,
                    *mut ae::AEGP_StreamValue2,
                ) -> ae::A_Err;
                let value: Value = std::mem::transmute(streams("AEGP_GetNewStreamValue"));
                let set: Set = std::mem::transmute(streams("AEGP_SetStreamValue"));
                let t = ae::A_Time { value: 2, scale: 1 };
                let comp_time = ae::AEGP_LTimeMode_CompTime as ae::AEGP_LTimeMode;
                let mut v: ae::AEGP_StreamValue2 = std::mem::zeroed();
                assert_eq!(value(1, amount, comp_time, &t, 0, &mut v), ok());
                assert_eq!(v.val.one_d, 12.5);
                v.val.one_d = 7.0;
                assert_eq!(set(1, amount, &mut v), ok());

                type Copied = unsafe extern "C" fn(
                    ae::AEGP_EffectRefH,
                    *mut ae::AEGP_EffectRefH,
                ) -> ae::A_Err;
                type Gone = unsafe extern "C" fn(ae::AEGP_EffectRefH) -> ae::A_Err;
                let copied: Copied = std::mem::transmute(effects("AEGP_DuplicateEffect"));
                let gone: Gone = std::mem::transmute(effects("AEGP_DeleteLayerEffect"));
                let mut copy = std::ptr::null_mut();
                assert_eq!(copied(effect, &mut copy), ok());
                assert_eq!(gone(effect), ok());
                // The copy is where it was; it is gone.
                assert_ne!(set(1, amount, &mut v), ok());
                assert_eq!(number(copy).map(place), Some(Ok(2)));
            }
        });
        let ran = |part: &str| sent.iter().any(|s| s.contains(part));
        assert!(ran(r#"n = "BAE Idle Test";"#), "{sent:#?}");
        assert!(ran("p = e.property(2);"), "{sent:#?}");
        assert!(ran("p.valueAtTime(2, false)"), "{sent:#?}");
        assert!(ran("p.setValue(7);"), "{sent:#?}");
        assert!(ran("e.remove();"), "{sent:#?}");
    }
}
