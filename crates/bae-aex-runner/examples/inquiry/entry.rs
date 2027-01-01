//! Manual probes for a disposable project. Each entry is packaged separately.
#![allow(clippy::unnecessary_cast)]
use after_effects_sys as ae;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicI32, AtomicPtr, AtomicU32, Ordering};
#[allow(dead_code)]
#[path = "../examiner/log.rs"]
mod log;
mod support;
use support::*;

type E = ae::A_Err;
static BASIC: AtomicPtr<ae::SPBasicSuite> = AtomicPtr::new(null_mut());
static OWNER: AtomicI32 = AtomicI32::new(0);
static SEQUENCE: AtomicU32 = AtomicU32::new(1);

fn record(step: &str, err: i32, value: &str) {
    let n = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let at = std::thread::current().id();
    log::note("session", step, "0101", err, &format!("{n} {at:?} {value}"));
}
mod edits;
mod events;
mod menus;
mod panel;
mod pictures;
