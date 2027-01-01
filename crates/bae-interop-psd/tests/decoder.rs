use bae_interop_psd::{
    Samples, bounds, decode, decode_as_saved, decode_shown, format::PsdFile, layer_key, resolve,
};
use bae_model::psd::{LayerImage, LayerKey, PixelMask};

#[test]
fn raster_masks_preserve_soft_edges_and_the_group_origin() {
    let file = PsdFile::from_bytes(include_bytes!("fixtures/art.psd")).unwrap();
    let mut sel = LayerImage {
        key: LayerKey::Id(2),
        canvas: false,
        mask: PixelMask::AsSaved,
    };
    let base = decode(&file, Some(sel)).unwrap();
    let alpha = 230. / 255.;
    assert_eq!(base.rgba[0][3], 0.);
    assert!((base.rgba[1][3] - alpha * 128. / 255.).abs() < 1e-6);
    sel.mask = PixelMask::Disabled;
    assert!((decode(&file, Some(sel)).unwrap().rgba[0][3] - alpha).abs() < 1e-6);
    sel.key = LayerKey::Id(4);
    sel.mask = PixelMask::Group {
        origin: [1, 1],
        size: [3, 2],
        inverted: false,
        density: 65535,
    };
    let group = decode(&file, Some(sel)).unwrap();
    assert_eq!(group.rgba[0], [1.; 4]);
    assert_eq!(group.rgba[4][3], 0.);
    assert!((group.rgba[3][3] - 128. / 255.).abs() < 1e-6);
}

#[test]
fn layer_precision_alpha_and_bounds_survive_both_containers() {
    for (bytes, red) in [
        (include_bytes!("fixtures/ink16.psd").as_slice(), 0.12345),
        (include_bytes!("fixtures/ink32.psb").as_slice(), 1.5),
    ] {
        let file = PsdFile::from_bytes(bytes).unwrap();
        let layer = resolve(&file, LayerKey::Id(37)).unwrap();
        assert_eq!(layer.name(), "Ink");
        assert_eq!(layer.opacity, 192);
        let mut sel = LayerImage {
            key: layer_key(layer, 0),
            canvas: false,
            mask: Default::default(),
        };
        assert_eq!(bounds(&file, Some(sel)).unwrap().left, 1);
        let raw = decode(&file, Some(sel)).unwrap();
        assert_eq!(raw.width, 1);
        assert!((raw.rgba[0][0] - red).abs() < 0.00002);
        assert!((raw.rgba[0][3] - 0.75).abs() < 0.00002);
        sel.canvas = true;
        let placed = decode(&file, Some(sel)).unwrap();
        assert_eq!(placed.rgba, vec![[0.; 4], raw.rgba[0]]);
        // The composite (alpha 0.75) comes un-matted from white at 16 and 32 bit.
        let merged = decode(&file, None).unwrap();
        assert_eq!(merged.width, 2);
        let unmatte = |v: f32| (v - 0.25) / 0.75;
        let expected = [unmatte(red).max(0.), 0., unmatte(0.5), 0.75];
        for (got, want) in merged.rgba[1].iter().zip(expected) {
            assert!((got - want).abs() < 0.0001, "{:?}", merged.rgba[1]);
        }
        assert!(resolve(&file, LayerKey::Id(12)).is_err());
    }
}

/// What is handed on in the samples of the file is what the floats say, and only that which is
/// worked out of several samples comes as floats.
#[test]
fn pictures_come_as_they_were_saved() {
    let files: [(&[u8], &[u32]); 3] = [
        (include_bytes!("fixtures/art.psd"), &[2, 4]),
        (include_bytes!("fixtures/ink16.psd"), &[37]),
        (include_bytes!("fixtures/ink32.psb"), &[37]),
    ];
    let mut kinds = Vec::new();
    for (bytes, layers) in files {
        let file = PsdFile::from_bytes(bytes).unwrap();
        let mut selections = vec![None];
        for id in layers {
            for canvas in [false, true] {
                for mask in [PixelMask::AsSaved, PixelMask::Disabled] {
                    let key = LayerKey::Id(*id);
                    selections.push(Some(LayerImage { key, canvas, mask }));
                }
            }
        }
        for selection in selections {
            let floats = decode(&file, selection).unwrap();
            let saved = decode_as_saved(&file, selection).unwrap();
            assert_eq!([saved.width, saved.height], [floats.width, floats.height]);
            let (kind, same) = match &saved.rgba {
                Samples::Eight(px) => {
                    let as_float = px.iter().map(|p| p.map(|v| f32::from(v) / 255.));
                    (8, as_float.eq(floats.rgba.iter().copied()))
                }
                Samples::Sixteen(px) => {
                    let as_float = |v| f32::from(u16::from_ne_bytes(v)) / 65535.;
                    let as_float = px.iter().map(|p| p.map(as_float));
                    (16, as_float.eq(floats.rgba.iter().copied()))
                }
                Samples::Floats(px) => (32, *px == floats.rgba),
            };
            assert!(same, "{selection:?} in {kind} bits");
            kinds.push(kind);
            // The part where the layer is has all that is on the canvas.
            {
                let (part, [x, y]) = decode_shown(&file, selection).unwrap();
                let bytes = |rgba: &Samples| -> Vec<Vec<u8>> {
                    match rgba {
                        Samples::Eight(px) => px.iter().map(|p| p.to_vec()).collect(),
                        Samples::Sixteen(px) => px.iter().map(|p| p.concat()).collect(),
                        Samples::Floats(px) => {
                            let bytes = |p: &[f32; 4]| p.map(f32::to_ne_bytes).concat();
                            px.iter().map(bytes).collect()
                        }
                    }
                };
                let (all, part_of) = (bytes(&saved.rgba), bytes(&part.rgba));
                for (i, pixel) in all.iter().enumerate() {
                    let at = [i as u32 % saved.width, i as u32 / saved.width];
                    let within = at[0].checked_sub(x).filter(|x| *x < part.width);
                    let below = at[1].checked_sub(y).filter(|y| *y < part.height);
                    match within.zip(below) {
                        Some((x, y)) => assert_eq!(&part_of[(y * part.width + x) as usize], pixel),
                        None => assert!(pixel.iter().all(|b| *b == 0), "left out at {at:?}"),
                    }
                }
            }
        }
    }
    for kind in [8, 16, 32] {
        assert!(kinds.contains(&kind), "none in {kind} bits: {kinds:?}");
    }
}

#[test]
fn aep_adjustments_cover_the_canvas_without_painting_empty_layers() {
    use bae_interop_psd::format::{LayerRecord, PsdBuilder, TaggedBlock};
    let mut file = PsdBuilder::new(4, 3).build().unwrap();
    let sel = LayerImage {
        key: LayerKey::Index(0),
        canvas: false,
        mask: PixelMask::AfterEffects,
    };
    file.layers_mut().push(LayerRecord::default());
    assert_eq!(decode(&file, Some(sel)).unwrap().rgba, [[0.; 4]]);
    for tag in [*b"curv", *b"hue2", *b"levl", *b"grdm"] {
        file.layers_mut()[0].blocks = vec![TaggedBlock::new(tag, vec![])];
        let (shown, origin) = decode_shown(&file, Some(sel)).unwrap();
        assert_eq!((shown.width, shown.height, origin), (4, 3, [0, 0]));
        let pixels = decode(&file, Some(sel)).unwrap();
        assert_eq!(pixels.rgba, [[0., 0., 0., 1.]; 12]);
        let plain = LayerImage {
            mask: PixelMask::AsSaved,
            ..sel
        };
        assert_eq!(decode(&file, Some(plain)).unwrap().rgba, [[0.; 4]]);
    }
    let mut file = PsdFile::from_bytes(include_bytes!("fixtures/art.psd")).unwrap();
    let layer = file
        .layers_mut()
        .iter_mut()
        .find(|l| l.layer_id() == Some(2))
        .unwrap();
    layer.rect = Default::default();
    layer.blocks.push(TaggedBlock::new(*b"curv", vec![]));
    let masked = decode(
        &file,
        Some(LayerImage {
            key: LayerKey::Id(2),
            ..sel
        }),
    )
    .unwrap();
    assert_eq!(masked.rgba[masked.width as usize + 1][3], 0.);
    assert!((masked.rgba[masked.width as usize + 2][3] - 128. / 255.).abs() < 1e-6);
}

#[test]
fn aep_empty_fills_use_descriptors_and_unreadable_gradients_keep_saved_pixels() {
    use bae_interop_psd::format::{
        Descriptor, LayerRecord, PsdBuilder, TaggedBlock, VersionedDescriptor,
        descriptor::{Id, Value as D},
    };
    let mut file = PsdBuilder::new(8, 4).build().unwrap();
    let sel = LayerImage {
        key: LayerKey::Index(0),
        canvas: true,
        mask: PixelMask::AfterEffects,
    };
    let rgb = |r| {
        D::Descriptor(
            Descriptor::new("RGBC")
                .with("Rd  ", D::Double(r))
                .with("Grn ", D::Double(0.))
                .with("Bl  ", D::Double(255.)),
        )
    };
    let fill = |tag, desc| LayerRecord {
        blocks: vec![TaggedBlock::new(
            tag,
            VersionedDescriptor::new(desc).to_bytes(),
        )],
        ..Default::default()
    };
    let solid = Descriptor::new("null").with("Clr ", rgb(255.));
    file.layers_mut().push(fill(*b"SoCo", solid));
    assert_eq!(
        decode(&file, Some(sel)).unwrap().rgba,
        [[1., 0., 1., 1.]; 32]
    );
    let stop = |pos, r| {
        D::Descriptor(
            Descriptor::new("Clrt")
                .with("Clr ", rgb(r))
                .with("Lctn", D::Integer(pos)),
        )
    };
    let gradient = Descriptor::new("Grdn")
        .with("Clrs", D::List(vec![stop(0, 0.), stop(4096, 255.)]))
        .with("Intr", D::Double(4096.));
    let desc = Descriptor::new("null")
        .with("Angl", D::Double(90.))
        .with("Grad", D::Descriptor(gradient));
    file.layers_mut()[0] = fill(*b"GdFl", desc.clone());
    let p = decode(&file, Some(sel)).unwrap();
    assert_eq!(p.rgba[0], [1., 0., 1., 1.]);
    assert_eq!(p.rgba[8], [0.796875, 0., 1., 1.]);
    assert_eq!(p.rgba[16], [0.5, 0., 1., 1.]);
    let mut art = PsdFile::from_bytes(include_bytes!("fixtures/art.psd")).unwrap();
    let sel = LayerImage {
        key: LayerKey::Id(2),
        ..sel
    };
    let before = decode(&art, Some(sel)).unwrap();
    let radial = desc.with(
        "Type",
        D::Enumerated {
            type_id: Id::new("GrdT"),
            value: Id::new("Rdl "),
        },
    );
    let layer = art
        .layers_mut()
        .iter_mut()
        .find(|l| l.layer_id() == Some(2))
        .unwrap();
    layer.blocks.extend(fill(*b"GdFl", radial).blocks);
    assert_eq!(decode(&art, Some(sel)).unwrap().rgba, before.rgba);
    let layer = art
        .layers_mut()
        .iter_mut()
        .find(|l| l.layer_id() == Some(2))
        .unwrap();
    *layer.blocks.last_mut().unwrap() = TaggedBlock::new(*b"GdFl", vec![]);
    assert_eq!(decode(&art, Some(sel)).unwrap().rgba, before.rgba);
}

#[test]
fn aep_solid_fill_covers_the_document_with_or_without_a_vector_mask() {
    use bae_interop_psd::format::{
        Compression, Descriptor, LayerRecord, PsdBuilder, TaggedBlock, VersionedDescriptor,
        descriptor::Value as D,
        layer::{ChannelData, Rect},
    };
    let mut file = PsdBuilder::new(256, 128).build().unwrap();
    let color = Descriptor::new("RGBC")
        .with("Rd  ", D::Double(238.))
        .with("Grn ", D::Double(75.))
        .with("Bl  ", D::Double(127.));
    let fill = Descriptor::new("null").with("Clr ", D::Descriptor(color));
    let saved = LayerRecord {
        rect: Rect::from_xywh(104, 48, 48, 32),
        channels: [(-1, 255), (0, 0), (1, 0), (2, 0)]
            .into_iter()
            .map(|(id, v)| ChannelData {
                id,
                compression: Some(Compression::Raw),
                data: vec![v; 48 * 32],
            })
            .collect(),
        blocks: vec![TaggedBlock::new(
            *b"SoCo",
            VersionedDescriptor::new(fill).to_bytes(),
        )],
        ..Default::default()
    };
    file.layers_mut().push(saved);
    let select = |mask, canvas| {
        Some(LayerImage {
            key: LayerKey::Index(0),
            mask,
            canvas,
        })
    };
    let native = select(PixelMask::AsSaved, false);
    let fallback = decode(&file, native).unwrap();
    assert_eq!((fallback.width, fallback.height), (48, 32));
    assert!(fallback.rgba.iter().all(|p| *p == [0., 0., 0., 1.]));
    for key in [None, Some(*b"vmsk"), Some(*b"vsms")] {
        file.layers_mut()[0].blocks.truncate(1);
        if let Some(key) = key {
            file.layers_mut()[0]
                .blocks
                .push(TaggedBlock::new(key, vec![0, 0, 0, 3, 0, 0, 0, 0]));
        }
        assert_eq!(decode(&file, native).unwrap().rgba, fallback.rgba);
        for canvas in [true, false] {
            let layer = select(PixelMask::AfterEffects, canvas);
            let (shown, offset) = decode_shown(&file, layer).unwrap();
            assert_eq!((shown.width, shown.height, offset), (256, 128, [0, 0]));
            let Samples::Eight(pixels) = shown.rgba else {
                panic!("expected 8-bit fill")
            };
            assert!(pixels.iter().all(|p| *p == [238, 75, 127, 255]));
            let color = [238. / 255., 75. / 255., 127. / 255., 1.];
            let full = decode(&file, layer).unwrap();
            assert_eq!((full.width, full.height), (256, 128));
            assert!(full.rgba.iter().all(|p| *p == color));
        }
    }
    file.layers_mut()[0].blocks[0] = TaggedBlock::new(*b"SoCo", vec![]);
    let raster = select(PixelMask::AfterEffects, false);
    assert_eq!(decode(&file, raster).unwrap().rgba, fallback.rgba);
}

fn gradient_with_preview() -> PsdFile {
    use bae_interop_psd::format::{
        Compression, Descriptor, LayerRecord, PsdBuilder, TaggedBlock, VersionedDescriptor,
        descriptor::Value as D,
        layer::{ChannelData, Rect},
    };
    let stop = |position, red, green| {
        let color = Descriptor::new("RGBC")
            .with("Rd  ", D::Double(red))
            .with("Grn ", D::Double(green))
            .with("Bl  ", D::Double(90.));
        D::Descriptor(
            Descriptor::new("Clrt")
                .with("Clr ", D::Descriptor(color))
                .with("Lctn", D::Integer(position)),
        )
    };
    let gradient = Descriptor::new("Grdn").with(
        "Clrs",
        D::List(vec![stop(0, 10., 20.), stop(4096, 255., 210.)]),
    );
    let fill = Descriptor::new("null")
        .with("Angl", D::Double(90.))
        .with("Grad", D::Descriptor(gradient));
    let mut file = PsdBuilder::new(256, 128).build().unwrap();
    file.layers_mut().push(LayerRecord {
        rect: Rect::from_xywh(104, 48, 48, 32),
        channels: [(-1, 255), (0, 238), (1, 75), (2, 127)]
            .into_iter()
            .map(|(id, v)| ChannelData {
                id,
                compression: Some(Compression::Raw),
                data: vec![v; 48 * 32],
            })
            .collect(),
        blocks: vec![TaggedBlock::new(
            *b"GdFl",
            VersionedDescriptor::new(fill).to_bytes(),
        )],
        ..Default::default()
    });
    file
}

#[test]
fn aep_linear_gradient_ignores_saved_pixels_and_keeps_its_alignment() {
    use bae_interop_psd::format::{
        TaggedBlock,
        path::{PathData, PsdKnot, PsdSubpath, VectorMaskBlock},
    };
    let mut file = gradient_with_preview();
    let rect = PsdSubpath {
        closed: true,
        operation: 1,
        knots: [(104., 48.), (152., 48.), (152., 80.), (104., 80.)]
            .into_iter()
            .map(|(x, y)| {
                let anchor = (x / 256., y / 128.);
                PsdKnot {
                    linked: true,
                    pre: anchor,
                    anchor,
                    post: anchor,
                }
            })
            .collect(),
    };
    let mask = VectorMaskBlock {
        version: 3,
        flags: 0,
        path: PathData::from_subpaths(&[rect], false),
    }
    .to_bytes();
    let select = |mask, canvas| {
        Some(LayerImage {
            key: LayerKey::Index(0),
            mask,
            canvas,
        })
    };
    for tag in [None, Some(*b"vmsk"), Some(*b"vsms")] {
        file.layers_mut()[0].blocks.truncate(1);
        if let Some(key) = tag {
            file.layers_mut()[0]
                .blocks
                .push(TaggedBlock::new(key, mask.clone()));
        }
        let native = decode(&file, select(PixelMask::AsSaved, false)).unwrap();
        assert_eq!((native.width, native.height), (48, 32));
        assert_eq!(native.rgba[0], [238. / 255., 75. / 255., 127. / 255., 1.]);
        for canvas in [false, true] {
            let layer = select(PixelMask::AfterEffects, canvas);
            let (shown, offset) = decode_shown(&file, layer).unwrap();
            assert_eq!((shown.width, shown.height, offset), (256, 128, [0, 0]));
            let Samples::Floats(pixels) = shown.rgba else {
                panic!("expected a generated gradient")
            };
            assert!(pixels == decode(&file, layer).unwrap().rgba);
            let row = |y: usize| pixels[y * 256 + 128].map(|v| (v * 255.).round() as u8);
            assert!(pixels.iter().all(|p| p[3] == 1.));
            assert_eq!(row(0), [255, 210, 90, 255]);
            assert_eq!(row(64), [133, 115, 90, 255]);
            let colors = 1 + (1..128).filter(|&y| row(y) != row(y - 1)).count();
            if tag.is_some() {
                assert_eq!(colors, 33);
                assert_eq!(row(48), row(0));
                assert_eq!(row(80), [10, 20, 90, 255]);
                assert_eq!(row(127), row(80));
            } else {
                assert_eq!(colors, 128);
                assert_eq!(row(127), [11, 21, 90, 255]);
            }
        }
    }
}

#[test]
fn aep_gradient_uses_curve_extrema_including_the_closing_segment() {
    use bae_interop_psd::format::{
        TaggedBlock,
        path::{PathData, PsdKnot, PsdSubpath, VectorMaskBlock},
    };
    let mut file = gradient_with_preview();
    // AE 26.2.1: anchors span rows 40..88, handles 8..104, saved pixels
    // 48..80. Both curve extrema are at t=0.5. Close on the upper arc.
    let point = |x: f64, y: f64| (x / 256., y / 128.);
    let knot = |pre, anchor, post| PsdKnot {
        linked: false,
        pre,
        anchor,
        post,
    };
    let path = PsdSubpath {
        closed: true,
        operation: 1,
        knots: vec![
            knot(point(152., 8.), point(184., 40.), point(184., 40.)),
            knot(point(184., 88.), point(184., 88.), point(152., 104.)),
            knot(point(104., 104.), point(72., 88.), point(72., 88.)),
            knot(point(72., 40.), point(72., 40.), point(104., 8.)),
        ],
    };
    let mask = VectorMaskBlock {
        version: 3,
        flags: 0,
        path: PathData::from_subpaths(&[path], false),
    }
    .to_bytes();
    for tag in [*b"vmsk", *b"vsms"] {
        let blocks = &mut file.layers_mut()[0].blocks;
        blocks.truncate(1);
        blocks.push(TaggedBlock::new(tag, mask.clone()));
        for canvas in [false, true] {
            let layer = LayerImage {
                key: LayerKey::Index(0),
                mask: PixelMask::AfterEffects,
                canvas,
            };
            let pixels = decode(&file, Some(layer)).unwrap();
            assert_eq!((pixels.width, pixels.height), (256, 128));
            let row = |y: usize| pixels.rgba[y * 256 + 128].map(|v| (v * 255.).round() as u8);
            assert_eq!(row(16), [255, 210, 90, 255]);
            assert_eq!(row(17), [253, 209, 90, 255]);
            assert_eq!(row(64), [111, 98, 90, 255]);
            assert_eq!(row(100), [10, 20, 90, 255]);
            let colors = 1 + (1..128).filter(|&y| row(y) != row(y - 1)).count();
            assert_eq!(colors, 85);
        }
    }
}

fn wrapped_solid_preview() -> PsdFile {
    use bae_interop_psd::format::{
        Compression, Descriptor, LayerRecord, PsdBuilder, TaggedBlock, VersionedDescriptor,
        descriptor::Value as D,
        layer::{ChannelData, Rect},
    };

    // The saved preview and the mask in the composition do not intersect.
    let mut file = PsdBuilder::new(960, 540).build().unwrap();
    let white = Descriptor::new("RGBC")
        .with("Rd  ", D::Double(255.))
        .with("Grn ", D::Double(255.))
        .with("Bl  ", D::Double(255.));
    let fill = VersionedDescriptor::new(Descriptor::new("null").with("Clr ", D::Descriptor(white)))
        .to_bytes();
    let wrapped = [b"SoCo".as_slice(), &fill].concat();
    let preview = Rect::from_xywh(4, 6, 48, 32);
    file.layers_mut().push(LayerRecord {
        rect: preview,
        channels: [-1, 0, 1, 2]
            .into_iter()
            .map(|id| ChannelData {
                id,
                compression: Some(Compression::Raw),
                data: vec![255; 48 * 32],
            })
            .collect(),
        blocks: vec![
            TaggedBlock::new(*b"vscg", wrapped),
            TaggedBlock::new(*b"vsms", vec![0, 0, 0, 3, 0, 0, 0, 0]),
        ],
        ..Default::default()
    });
    file
}

#[test]
fn aep_vector_stroke_content_uses_its_solid_descriptor() {
    use bae_interop_psd::format::layer::Rect;
    let file = wrapped_solid_preview();
    let encoded = file.to_bytes().unwrap();
    let mut file = PsdFile::from_bytes(&encoded).unwrap();
    let preview = file.layers()[0].rect;
    let wrapped = file.layers()[0].blocks[0].data.clone();
    let select = |mask, canvas| {
        Some(LayerImage {
            key: LayerKey::Index(0),
            mask,
            canvas,
        })
    };
    let ae = select(PixelMask::AfterEffects, false);
    let doc = Rect::from_xywh(0, 0, 960, 540);
    assert_eq!(
        bounds(&file, ae).unwrap(),
        doc,
        "wrapped solid should cover the document"
    );
    for canvas in [false, true] {
        let sel = select(PixelMask::AfterEffects, canvas);
        let (shown, offset) = decode_shown(&file, sel).unwrap();
        assert_eq!((shown.width, shown.height, offset), (960, 540, [0, 0]));
        let Samples::Eight(pixels) = shown.rgba else {
            panic!("expected 8-bit fill")
        };
        assert!(pixels.iter().all(|p| *p == [255; 4]));
        let full = decode(&file, sel).unwrap();
        assert_eq!((full.width, full.height), (960, 540));
        assert!(full.rgba.iter().all(|p| *p == [1.; 4]));
    }
    let saved = select(PixelMask::AsSaved, false);
    assert_eq!(bounds(&file, saved).unwrap(), preview);
    let raster = decode(&file, saved).unwrap();
    for other in [
        b"SoC".to_vec(),
        b"SoCo".to_vec(),
        [b"GdFl".as_slice(), &wrapped[4..]].concat(),
    ] {
        file.layers_mut()[0].blocks[0].data = other;
        assert_eq!(bounds(&file, ae).unwrap(), preview);
        assert_eq!(decode(&file, ae).unwrap().rgba, raster.rgba);
    }
    let layer = &mut file.layers_mut()[0];
    layer.blocks[0].data = wrapped;
    layer.rect = Rect::from_xywh(0, 0, 0, 0);
    layer.channels.clear();
    assert_eq!(bounds(&file, ae).unwrap(), doc);
    assert_eq!(decode(&file, ae).unwrap().rgba[270 * 960 + 480], [1.; 4]);
}

fn stroke_preview(fill: bool, stroke: bool) -> PsdFile {
    use bae_interop_psd::format::{
        Descriptor, TaggedBlock, VersionedDescriptor, descriptor::Value as D,
    };
    let mut file = wrapped_solid_preview();
    let layer = &mut file.layers_mut()[0];
    let style = Descriptor::new("strokeStyle")
        .with("strokeEnabled", D::Boolean(stroke))
        .with("fillEnabled", D::Boolean(fill));
    layer.blocks.push(TaggedBlock::new(
        *b"vstk",
        VersionedDescriptor::new(style).to_bytes(),
    ));
    // Opaque red outline around a white or transparent center.
    for channel in &mut layer.channels {
        for (i, v) in channel.data.iter_mut().enumerate() {
            let edge = matches!(i % 48, 0 | 47) || matches!(i / 48, 0 | 31);
            if stroke && edge {
                *v = if channel.id <= 0 { 255 } else { 0 };
            } else if !fill {
                *v = 0;
            }
        }
    }
    PsdFile::from_bytes(&file.to_bytes().unwrap()).unwrap()
}

fn assert_saved_stroke(file: &PsdFile, center: [f32; 4]) {
    let select = |canvas| {
        Some(LayerImage {
            key: LayerKey::Index(0),
            mask: PixelMask::AfterEffects,
            canvas,
        })
    };
    let cropped = decode(file, select(false)).unwrap();
    assert_eq!(
        (cropped.width, cropped.height),
        (48, 32),
        "keep the saved stroke"
    );
    assert_eq!(cropped.rgba[0], [1., 0., 0., 1.]);
    assert_eq!(cropped.rgba[16 * 48 + 24], center);
    let (shown, offset) = decode_shown(file, select(true)).unwrap();
    assert_eq!((shown.width, shown.height, offset), (50, 34, [3, 5]));
    let Samples::Eight(pixels) = shown.rgba else {
        panic!("expected 8-bit preview")
    };
    assert_eq!(pixels[51], [255, 0, 0, 255]);
    assert_eq!(pixels[0][3], 0);
}

#[test]
fn aep_wrapped_solid_with_disabled_fill_keeps_a_hollow_center() {
    assert_saved_stroke(&stroke_preview(false, true), [0.; 4]);
    let disabled = stroke_preview(false, false);
    let ae = LayerImage {
        key: LayerKey::Index(0),
        canvas: false,
        mask: PixelMask::AfterEffects,
    };
    assert!(
        decode(&disabled, Some(ae))
            .unwrap()
            .rgba
            .iter()
            .all(|p| p[3] == 0.)
    );
}

#[test]
fn aep_wrapped_solid_with_enabled_stroke_keeps_the_outline() {
    use bae_interop_psd::format::{TaggedBlock, layer::Rect};
    assert_saved_stroke(&stroke_preview(true, true), [1.; 4]);
    let mut file = stroke_preview(true, false);
    let ae = Some(LayerImage {
        key: LayerKey::Index(0),
        canvas: false,
        mask: PixelMask::AfterEffects,
    });
    let doc = Rect::from_xywh(0, 0, 960, 540);
    assert_eq!(bounds(&file, ae).unwrap(), doc);
    let layer = &mut file.layers_mut()[0];
    layer.blocks.last_mut().unwrap().data.truncate(6);
    assert_eq!(bounds(&file, ae).unwrap(), file.layers()[0].rect);
    let layer = &mut file.layers_mut()[0];
    let direct = layer.blocks[0].data[4..].to_vec();
    layer.blocks.push(TaggedBlock::new(*b"SoCo", direct));
    assert_eq!(bounds(&file, ae).unwrap(), doc);
}
