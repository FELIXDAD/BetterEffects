//! Case 81: a flat EXR with depth, normals, motion and an integer ID.
use crate::{Ask, call};
use after_effects_sys as ae;
use std::mem::zeroed;

pub(super) unsafe fn ask(a: &Ask) {
    // SAFETY: the host's suite. Inspect the first sample only during a successful checkout.
    unsafe {
        let i = &*a.i;
        let Some(s) = a.suite::<ae::PF_ChannelSuite1>(ae::kPFChannelSuite1, 1) else {
            return;
        };
        let r = i.effect_ref;
        let mut n = 0;
        let e = call!(s, PF_GetLayerChannelCount(r, 0, &mut n));
        let note = |what: &str, err, value: String| {
            crate::log::note("PF AE Channel Suite", what, &a.when, err, &value)
        };
        note("PF_GetLayerChannelCount", e, n.to_string());
        for index in 0..=n.clamp(0, 64) {
            let (mut reference, mut d, mut found) = (zeroed(), zeroed(), 0);
            let e = call!(
                s,
                PF_GetLayerChannelIndexedRefAndDesc(
                    r,
                    0,
                    index,
                    &mut found,
                    &mut reference,
                    &mut d
                )
            );
            let name = d.name.map(|c| c as u8);
            let name = String::from_utf8_lossy(name.split(|c| *c == 0).next().unwrap());
            let kind = d.channel_type.to_be_bytes();
            let ty = d.data_type.to_be_bytes();
            note(
                &format!("index {index}"),
                e,
                format!(
                    "{found} {name} {} {} {}",
                    String::from_utf8_lossy(&kind),
                    String::from_utf8_lossy(&ty),
                    d.dimension
                ),
            );
            if e != 0 || found == 0 {
                continue;
            }
            let mut chunk = zeroed();
            let e = call!(
                s,
                PF_CheckoutLayerChannel(
                    r,
                    &mut reference,
                    i.current_time,
                    i.time_step,
                    i.time_scale,
                    d.data_type,
                    &mut chunk
                )
            );
            let mut sample = Vec::new();
            if e == 0
                && !chunk.dataPV.is_null()
                && (ty == *b"FLT4" || ty == *b"LON4")
                && chunk.heightL > 0
                && chunk.widthL > 0
            {
                for j in 0..chunk.dimensionL.clamp(0, 4).min(chunk.row_bytesL / 4) {
                    sample.push(chunk.dataPV.cast::<u32>().add(j as usize).read_unaligned());
                }
            }
            note(
                &format!("checkout {name}"),
                e,
                format!(
                    "{} {} {} {} {} {sample:?}",
                    chunk.widthL,
                    chunk.heightL,
                    chunk.dimensionL,
                    chunk.row_bytesL,
                    !chunk.dataH.is_null()
                ),
            );
            if e == 0 {
                let e = call!(s, PF_CheckinLayerChannel(r, &mut reference, &mut chunk));
                note(&format!("checkin {name}"), e, String::new());
            }
        }
        for kind in [*b"DPTH", *b"NRML", *b"MTVR", *b"OBID", *b"BAE?"] {
            let (mut reference, mut d, mut found) = (zeroed(), zeroed(), 0);
            let e = call!(
                s,
                PF_GetLayerChannelTypedRefAndDesc(
                    r,
                    0,
                    i32::from_be_bytes(kind),
                    &mut found,
                    &mut reference,
                    &mut d
                )
            );
            note(
                &format!("type {}", String::from_utf8_lossy(&kind)),
                e,
                format!("{found} {}", d.dimension),
            );
        }
    }
}
