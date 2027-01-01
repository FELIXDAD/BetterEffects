//! The other effects in the comp that a plug-in calls (AEGP_EffectCallGeneric).
//!
//! In AE all plug-ins are in one process, so one hands another a pointer and the other fills
//! in what it is set to: Stardust's effect asks each of its nodes that way, which are effects
//! of their own beside it. BAE has a process for each effect. So the plug-in that is called is
//! loaded in the caller's too, with what BAE sent of that effect
//! ([`bae_aex_host::ipc::FrameContext::beside`]): the same values, and the same data of its
//! own.

use std::cell::RefCell;
use std::path::PathBuf;

use after_effects_sys as ae;
use bae_aex_host::ipc::{Animation, BesideEffect, FrameContext, LayerDetail, LayerStack};

use super::{Around, Call, FrameCall, Instance, Module, World};

/// A plug-in the one of this process called, and its uses, which stay from frame to frame.
struct Called {
    plugin: (PathBuf, u32),
    /// `None`: it does not start here.
    module: Option<&'static Module>,
    instances: Vec<Instance>,
}

thread_local! {
    /// (Commands run on one thread.)
    static CALLED: RefCell<Vec<Called>> = const { RefCell::new(Vec::new()) };
}

/// The plug-in of `plugin`, started when it is called for the first time.
fn module(all: &mut Vec<Called>, plugin: &(PathBuf, u32)) -> usize {
    if let Some(i) = all.iter().position(|c| c.plugin == *plugin) {
        return i;
    }
    let (path, effect) = plugin;
    let module = match Module::load(path, *effect as usize) {
        Ok(module) => Some(&*Box::leak(Box::new(module))),
        Err(e) => {
            eprintln!(
                "bae-aex-runner: {} does not start here: {e}",
                path.display()
            );
            None
        }
    };
    all.push(Called {
        plugin: plugin.clone(),
        module,
        instances: Vec::new(),
    });
    all.len() - 1
}

/// Rebase the stack for nested calls, including a call back to the original layer.
fn told(caller: &FrameCall, layer: u32, place: u32) -> Option<(&BesideEffect, FrameContext)> {
    let here = caller.when.layer.id;
    let mut other_stacks = caller.other_stacks.clone();
    let stack = if layer == here {
        &caller.beside
    } else {
        let stacks = caller.other_stacks.as_deref()?;
        let i = stacks.iter().position(|s| s.layer == layer)?;
        other_stacks.as_mut()?[i] = LayerStack {
            layer: here,
            effects: caller.beside.clone(),
        };
        &stacks[i].effects
    };
    let effect = stack.get(place as usize)?;
    let context = FrameContext {
        animation: Animation {
            document: caller.animation.document,
            params: effect.params.clone(),
        },
        comp: caller.comp_info.clone(),
        kept: effect.kept.clone(),
        place: Some(place),
        beside: stack.clone(),
        other_stacks,
        ..FrameContext::default()
    };
    Some((effect, context))
}

/// An idle hook has no effect frame of its own. Use a temporary frame of
/// the requested composition, keeping the evaluated layer list alive.
///
/// # Safety
/// The caller supplied extra for the destination's generic command.
pub(crate) unsafe fn from_idle(
    scene: bae_aex_host::ipc::Scene,
    stacks: Vec<LayerStack>,
    layer: u32,
    place: u32,
    time: Option<ae::A_Time>,
    extra: *mut std::ffi::c_void,
) -> ae::A_Err {
    let (mut frame, layers) = FrameCall::with_layers(scene);
    frame.layers = layers.as_slice();
    frame.other_stacks = Some(stacks.into_boxed_slice());
    let mut caller = Call {
        frame: Some(frame),
        ..Default::default()
    };
    // SAFETY: the snapshot and extra remain valid for the duration of the call.
    unsafe {
        call(
            &raw mut caller,
            layer,
            place,
            time,
            ae::PF_Cmd_COMPLETELY_GENERAL as _,
            extra,
        )
    }
}

/// An explicit time is in the destination's layer clock. A composition
/// slot still carries its caller's scale, which may have different stretch.
fn at_target(when: &mut super::When, rate: Option<[u32; 2]>, seconds: f64) {
    if let Some(rate) = rate {
        let stretch = when.layer.stretch;
        let [scale, step] = bae_aex_host::ipc::stretched(rate, stretch);
        when.at.scale = scale;
        when.at.step = if stretch < 0.0 {
            -(step as i32)
        } else {
            step as i32
        };
    }
    when.at.time = (seconds * f64::from(when.at.scale)).round() as i32;
}

/// Give a generic call the same definitions as a parameter checkout at
/// this time, even when the caller's own frame is at a different key.
fn at_keys(target: &mut FrameCall, seconds: f64) {
    let eps = 0.5 / f64::from(target.when.at.scale.max(1));
    for key in &target.animation.params {
        let index = key.param as usize + 1;
        if let Some(def) = target.def_at(index, seconds, eps) {
            target.defs[index] = def;
        }
    }
}

/// Runs command `cmd` of effect `place` of the requested layer, at `time` (the frame's when
/// `None`), with `extra`. An error is the plug-in's, or AE's for one that is not there.
///
/// # Safety
/// `caller` is the running call; `extra` is what the effect called expects.
pub(crate) unsafe fn call(
    caller: *mut Call,
    layer: u32,
    place: u32,
    time: Option<ae::A_Time>,
    cmd: ae::PF_Cmd,
    extra: *mut std::ffi::c_void,
) -> ae::A_Err {
    // SAFETY: as the caller accepts; the frame stays where it is while the other runs.
    let Some(frame) = (unsafe { (*caller).frame.as_mut() }) else {
        return crate::aegp::bad();
    };
    let on_other = layer != frame.when.layer.id;
    if on_other && frame.other_stacks.is_none() {
        frame.want_layers(LayerDetail::OtherEffects);
        return crate::gaps::refused(ae::A_Err_GENERIC as ae::A_Err);
    }
    if !on_other && frame.beside.is_empty() {
        frame.want_layers(LayerDetail::Effects);
        return crate::gaps::refused(ae::A_Err_GENERIC as ae::A_Err);
    }
    let Some((effect, context)) = told(frame, layer, place) else {
        return crate::aegp::bad();
    };
    let Some(plugin) = effect.plugin.clone() else {
        // One of BAE's own.
        return crate::aegp::bad();
    };
    let mut when = frame.when;
    let mut size = [frame.input.width, frame.input.height];
    if on_other {
        let Some(slot) = frame.slot(layer) else {
            return crate::aegp::bad();
        };
        when = slot.when;
        if let Some(source) = slot.facts.as_ref().and_then(|f| f.source.as_ref()) {
            size = source
                .size
                .map(|n| (f64::from(n) * when.scale).round().max(1.) as i32);
        }
    }
    let seconds = time
        .filter(|t| t.scale > 0)
        .map(|t| f64::from(t.value) / f64::from(t.scale));
    if let Some(t) = seconds {
        at_target(&mut when, frame.comp_info.as_ref().map(|c| c.frame_rate), t);
    }
    let depth = frame.depth();
    let (id, values) = (effect.instance, effect.values.clone());
    // SAFETY: BAE's layers of the frame, which outlive it.
    let comp = unsafe { frame.layers.as_ref() }.unwrap_or(&[]);

    let made = CALLED.with_borrow_mut(|all| {
        let i = module(all, &plugin);
        let called = &mut all[i];
        let module = called.module?;
        let known = called.instances.iter().position(|n| n.id == id);
        let at = match known {
            Some(at) if called.instances[at].kept == context.kept.id => at,
            _ => {
                if let Some(old) = known {
                    // An earlier frame's: the plug-in keeps something else of it now.
                    module.forget(called.instances.swap_remove(old));
                }
                let around = Around {
                    values: &values,
                    comp,
                    context: &context,
                    depth,
                };
                match module.render_instance_in(id, &when, size, &context.kept, Some(around)) {
                    Ok(instance) => {
                        called.instances.push(instance);
                        called.instances.len() - 1
                    }
                    Err(e) => {
                        eprintln!("bae-aex-runner: {}: {e}", plugin.0.display());
                        return None;
                    }
                }
            }
        };
        let empty = |pixels| World {
            width: size[0].max(0) as u32,
            height: size[1].max(0) as u32,
            depth,
            origin: [0, 0],
            pixels,
        };
        let (mut a, mut b) = ([], []);
        let call = module.frame_call(
            &called.instances[at],
            when,
            &values,
            &mut empty(&mut a),
            &mut [],
            &mut [],
            comp,
            &context,
            &mut empty(&mut b),
        );
        match call {
            Ok(call) => Some((module, Box::new(call))),
            Err(e) => {
                eprintln!("bae-aex-runner: {}: {e}", plugin.0.display());
                None
            }
        }
    });
    let Some((module, mut call)) = made else {
        return crate::aegp::bad();
    };
    if let Some(other) = call.frame.as_mut() {
        other.rendering = frame.rendering;
        if let Some(t) = seconds {
            at_keys(other, t);
        }
    }
    let mut in_data = module.frame_in_data(&raw mut *call, when);
    let mut defs: Vec<*mut ae::PF_ParamDef> = match call.frame.as_mut() {
        Some(f) => f.defs.iter_mut().map(|d| d as *mut _).collect(),
        None => Vec::new(),
    };
    defs.push(std::ptr::null_mut());
    let none = std::ptr::null_mut();
    let list = defs.as_mut_ptr();
    let ran = module.run(
        cmd as u32,
        "a call of another",
        &mut in_data,
        list,
        none,
        extra,
    );
    // SAFETY: as above.
    let Some(frame) = (unsafe { (*caller).frame.as_mut() }) else {
        return crate::aegp::bad();
    };
    if let Some(other) = &call.frame {
        // What it lacks the frame lacks.
        if let Some(what) = other.layers_wanted {
            frame.want_layers(what);
        }
        frame.told_old |= other.told_old;
    }
    frame.called.push((module, call));
    match ran {
        Ok(_) => crate::aegp::ok(),
        Err(super::Error::Plugin { code, .. }) => code as ae::A_Err,
        Err(_) => crate::aegp::bad(),
    }
}

#[test]
fn cross_layer_calls_rebase_the_stack_for_nested_requests() {
    let mut when = super::tests::still_frame();
    when.layer.id = 1;
    let mut frame = FrameCall::bare(when, Vec::new(), &[]);
    let value = |instance| BesideEffect {
        instance,
        ..Default::default()
    };
    frame.beside = vec![value(17)];
    assert!(told(&frame, 7, 0).is_none());
    frame.other_stacks = Some(
        vec![LayerStack {
            layer: 7,
            effects: vec![value(51), value(52)],
        }]
        .into_boxed_slice(),
    );
    let (target, context) = told(&frame, 7, 1).unwrap();
    assert_eq!(target.instance, 52);
    assert_eq!(context.place, Some(1));
    assert_eq!(context.beside[0].instance, 51);
    assert!(told(&frame, 7, 2).is_none());
    frame.when.layer.id = 7;
    frame.beside = context.beside;
    frame.other_stacks = context.other_stacks;
    let (back, context) = told(&frame, 1, 0).unwrap();
    assert_eq!(back.instance, 17);
    assert_eq!(context.beside.len(), 1);
    assert!(told(&frame, 8, 0).is_none());
}

#[test]
fn explicit_generic_call_uses_the_stretched_target_key_and_clock() {
    use super::ParamValue;
    use bae_aex_host::ipc::{ParamKey, ParamKeys};
    let mut when = super::tests::still_frame();
    when.layer.stretch = 2.;
    at_target(&mut when, Some([25_600, 1024]), 1.5);
    assert_eq!(
        (when.at.time, when.at.scale, when.at.step),
        (76_800, 51_200, 1024)
    );
    let mut frame = FrameCall::bare(when, Vec::new(), &[]);
    // SAFETY: blank input and slider definitions contain no handles.
    let mut slider: ae::PF_ParamDef = unsafe { std::mem::zeroed() };
    slider.param_type = ae::PF_Param_SLIDER;
    super::set_value(&mut slider, &ParamValue::Int(11));
    frame.defs = vec![slider, slider];
    frame.animation.params.push(ParamKeys {
        param: 0,
        keys: [(0., 11), (1.5, 91)]
            .into_iter()
            .map(|(time, n)| ParamKey {
                time,
                value: ParamValue::Int(n),
                hold: true,
            })
            .collect(),
        expression: None,
        samples: Vec::new(),
        curve: None,
    });
    at_keys(&mut frame, 1.5);
    // SAFETY: the definition at index one is the slider above.
    assert_eq!(unsafe { frame.defs[1].u.sd.value }, 91);
}
