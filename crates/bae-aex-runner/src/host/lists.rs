//! The lists of comp layers that BAE sent: kept as long as BAE counts on them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use bae_aex_host::history::{Windows, weight};
use bae_aex_host::ipc::CompLayer;
use bae_aex_host::layers::{ListTold, ListsHeld};

use super::{keys, tree};

struct Window {
    when: super::When,
    samples: Vec<(Arc<bae_aex_host::ipc::Moment>, Arc<super::Moment>)>,
}

/// Keep the converted layer slots of the last window as well as the raw IPC
/// data. Only the fields of When inherited by comp_slot_at affect these slots.
pub(super) fn history(
    instance: u64,
    when: &super::When,
    context: &bae_aex_host::ipc::FrameContext,
) -> Vec<Arc<super::Moment>> {
    thread_local! {
        static LAST: std::cell::RefCell<Windows<u64, Window>> = std::cell::RefCell::default();
    }
    LAST.with_borrow_mut(|last| {
        last.open(context.animation.document);
        if context.moments.is_empty() {
            return Vec::new();
        }
        let previous = last.get(&instance).filter(|w| {
            let old = &w.when;
            old.at.step == when.at.step
                && old.at.scale == when.at.scale
                && old.layer.comp_background == when.layer.comp_background
                && old.scale == when.scale
                && old.linear == when.linear
                && old.asked == when.asked
        });
        let mut samples = Vec::with_capacity(context.moments.len());
        let mut slots = Vec::with_capacity(context.moments.len());
        for m in &context.moments {
            let known = previous.and_then(|w| {
                let i = w.samples.partition_point(|(old, _)| old.time < m.time);
                let (old, value) = w.samples.get(i)?;
                Arc::ptr_eq(old, m).then(|| value.clone())
            });
            let slot = known.unwrap_or_else(|| {
                Arc::new(super::Moment {
                    time: m.time,
                    of: None,
                    comp: m
                        .layers
                        .iter()
                        .map(|l| super::comp_slot_at(when, m.time, l))
                        .collect(),
                    masks: m.masks.clone(),
                })
            });
            samples.push((m.clone(), slot.clone()));
            slots.push(slot);
        }
        let bytes = weight(&context.moments)
            + slots
                .iter()
                .map(|s| std::mem::size_of_val(&s.comp[..]) + std::mem::size_of_val(&s.masks[..]))
                .sum::<usize>();
        last.put(
            instance,
            Window {
                when: *when,
                samples,
            },
            bytes,
        );
        slots
    })
}

#[derive(Default)]
struct Store {
    held: ListsHeld,
    lists: HashMap<u64, Arc<[CompLayer]>>,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

/// The layers a message tells of. `None`: BAE counts on a list that is not here (it cannot be,
/// if both went through the same messages). All others are forgotten then, too, and BAE sends
/// everything again.
pub fn receive_list(told: &mut ListTold) -> Option<Arc<[CompLayer]>> {
    let mut store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    let store = store.get_or_insert_default();
    let ListTold { id, layers } = std::mem::take(told);
    if id == 0 {
        tree::receive_effects(&mut []);
        return Some(Arc::default());
    }
    let list = match layers {
        Some(mut layers) => {
            keys::receive_keys(&mut layers);
            tree::receive_effects(&mut layers);
            let list: Arc<[_]> = layers.into();
            store.lists.insert(id, list.clone());
            list
        }
        None => {
            let Some(list) = store.lists.get(&id).cloned() else {
                *store = Store::default();
                keys::forget_all();
                return None;
            };
            keys::name(&list);
            tree::now(&list);
            list
        }
    };
    if let Some(gone) = store.held.name(id) {
        store.lists.remove(&gone);
    }
    Some(list)
}
