//! Round-trip-independent tests for the render-time AE stroke bridge.
use bae_model::{Bytes, FrameRate, Value};
use bae_vision::{
    STROKES,
    ae::{IMPORTED, apply},
    segments,
};

fn chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = tag.to_vec();
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(data);
    out.resize(out.len().next_multiple_of(2), 0);
    out
}
fn list(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    chunk(b"LIST", &[kind.as_slice(), data].concat())
}
fn property(mn: &str, v: &[f64]) -> Vec<u8> {
    let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_be_bytes()).collect();
    [
        chunk(b"tdmn", mn.as_bytes()),
        list(b"tdbs", &chunk(b"cdat", &bytes)),
    ]
    .concat()
}
fn dab(kind: u32, time: f64, xy: [f64; 2]) -> Vec<u8> {
    let mut h = [0u8; 24];
    h[3] = 9;
    let mut info = [0u8; 52];
    info[11] = 6;
    info[19] = 8;
    let points = list(
        b"list",
        &[chunk(b"lhd3", &info), chunk(b"ldat", &[0; 48])].concat(),
    );
    let shape = list(b"shap", &[chunk(b"shph", &h), points].concat());
    let atom = [
        chunk(b"tdsb", &1u32.to_be_bytes()),
        property("ADBE Paint Duration", &[time, 1. / 24.]),
        chunk(b"tdmn", b"ADBE Paint Shape\0"),
        list(b"om-s", &list(b"omks", &shape)),
        chunk(b"tdmn", b"ADBE Paint Transform"),
        list(b"tdgp", &property("ADBE Paint Position", &xy)),
        chunk(b"tdmn", b"ADBE Paint Properties"),
        list(b"tdgp", &property("ADBE Paint Diameter", &[12.])),
    ]
    .concat();
    [
        chunk(b"tdmn", b"ADBE Paint Atom\0"),
        chunk(b"pnta", &kind.to_be_bytes()),
        list(b"tdgp", &atom),
    ]
    .concat()
}
#[test]
fn source_time_transform_order_and_radius() {
    let bytes: Bytes = [
        dab(6, 1. / 24., [0.125, 0.25]),
        dab(5, -0.000004, [0.75, 0.5]),
    ]
    .concat()
    .into();
    let mut params = vec![];
    apply(&mut params, &bytes, [400, 240], FrameRate::FPS_24);
    let lines = segments(Some(&params[0].1));
    assert_eq!(params[0].0, STROKES);
    assert_eq!(params[1], (IMPORTED, Value::Bool(true)));
    assert_eq!(lines.first(), Some(&[0., 6., 300., 120., 300., 120.]));
    let stamp = FrameRate::FPS_24.frame_to_time(1).0 as f64;
    assert_eq!(lines.last(), Some(&[stamp, -6., 50., 60., 50., 60.]));
}
#[test]
fn cache_distinguishes_resolution_frame_rate_and_data() {
    let mut bytes: Bytes = dab(5, 0.04, [0.5, 0.5]).into();
    let read = |b: &Bytes, size, rate| {
        let mut params = vec![];
        apply(&mut params, b, size, rate);
        segments(Some(&params[0].1))[0]
    };
    let a = read(&bytes, [200, 100], FrameRate::FPS_24);
    assert_eq!(a, read(&bytes, [200, 100], FrameRate::FPS_24));
    assert_ne!(a[0], read(&bytes, [200, 100], FrameRate::FPS_30)[0]);
    assert_eq!(read(&bytes, [100, 80], FrameRate::FPS_30)[2], 50.);
    bytes = dab(5, 0.04, [0.25, 0.5]).into();
    assert_eq!(read(&bytes, [100, 80], FrameRate::FPS_30)[2], 25.);
}
#[test]
fn empty_broken_and_unknown_groups_do_not_create_a_matte() {
    let whole = dab(5, 0., [0.25, 0.5]);
    for len in [0, 1, 7, 8, whole.len() - 1] {
        let mut params = vec![];
        apply(
            &mut params,
            &whole[..len].to_vec().into(),
            [80, 60],
            FrameRate::FPS_24,
        );
        assert!(params.is_empty());
    }
    for data in [
        dab(1, 0., [0.5, 0.5]),
        dab(5, f64::NAN, [0.5, 0.5]),
        dab(5, 0., [0., f64::INFINITY]),
    ] {
        let mut params = vec![];
        apply(&mut params, &data.into(), [80, 60], FrameRate::FPS_24);
        assert!(params.is_empty());
    }
}
#[test]
fn native_edits_win_over_imported_samples() {
    let mut params = vec![(STROKES, Value::FloatList(vec![0., 5., 1., 2., 1., 2.]))];
    let before = params.clone();
    apply(
        &mut params,
        &dab(5, 0., [0.25, 0.5]).into(),
        [80, 60],
        FrameRate::FPS_24,
    );
    assert_eq!(params, before);
}
