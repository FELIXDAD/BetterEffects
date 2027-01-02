//! Draws and point queries share the same scene. Reuse the existing CompInfo
//! codec (including strings and markers) and Bytes envelope. The numerical
//! payload is local to a matching host/runner pair. No object representations,
//! padding or addresses are copied, and decoding accepts no trailing bytes.

use super::{Bin, Draw, Field, Layer, Mark, Picture, Scene, Space, Transform, Viewport};
use crate::ipc::{CompInfo, Depth, LayerInfo, LayerKind, Rect};

/// The only scene representation on the control channel.
pub type Packet = Box<(CompInfo, bae_model::Bytes)>;

trait Wire: Sized {
    fn put(&self, dst: &mut Vec<u8>);
    fn get(src: &mut &[u8]) -> Option<Self>;
}

macro_rules! numbers {
    ($($t:ty),*) => {$(
        impl Wire for $t {
            fn put(&self, dst: &mut Vec<u8>) {
                dst.extend_from_slice(&self.to_le_bytes());
            }
            fn get(src: &mut &[u8]) -> Option<Self> {
                let (head, rest) = src.split_first_chunk()?;
                *src = rest;
                Some(Self::from_le_bytes(*head))
            }
        }
    )*};
}
numbers!(u8, i16, u32, i32, u64, usize, f32, f64);

impl Wire for bool {
    fn put(&self, dst: &mut Vec<u8>) {
        dst.push(u8::from(*self));
    }
    fn get(src: &mut &[u8]) -> Option<Self> {
        match u8::get(src)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

impl<T: Wire> Wire for Option<T> {
    fn put(&self, dst: &mut Vec<u8>) {
        self.is_some().put(dst);
        if let Some(value) = self {
            value.put(dst);
        }
    }
    fn get(src: &mut &[u8]) -> Option<Self> {
        Some(if bool::get(src)? {
            Some(T::get(src)?)
        } else {
            None
        })
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn put(&self, dst: &mut Vec<u8>) {
        self.len().put(dst);
        for value in self {
            value.put(dst);
        }
    }
    fn get(src: &mut &[u8]) -> Option<Self> {
        // Every entry takes at least one byte. Never reserve from an
        // unchecked length, even for an interrupted local message.
        let n = usize::get(src)?;
        if n > src.len() {
            return None;
        }
        let mut values = Vec::new();
        for _ in 0..n {
            values.push(T::get(src)?);
        }
        Some(values)
    }
}

impl<T: Wire + Default, const N: usize> Wire for [T; N] {
    fn put(&self, dst: &mut Vec<u8>) {
        for value in self {
            value.put(dst);
        }
    }
    fn get(src: &mut &[u8]) -> Option<Self> {
        let mut values = std::array::from_fn(|_| T::default());
        for v in &mut values {
            *v = T::get(src)?;
        }
        Some(values)
    }
}

impl Wire for (usize, i32) {
    fn put(&self, dst: &mut Vec<u8>) {
        self.0.put(dst);
        self.1.put(dst);
    }
    fn get(src: &mut &[u8]) -> Option<Self> {
        Some((Wire::get(src)?, Wire::get(src)?))
    }
}

macro_rules! variants {
    ($t:ty, $($v:ident),+) => {
        impl Wire for $t {
            fn put(&self, dst: &mut Vec<u8>) {
                dst.push(*self as u8);
            }
            fn get(src: &mut &[u8]) -> Option<Self> {
                let tag = u8::get(src)?;
                $(if tag == Self::$v as u8 { return Some(Self::$v); })+
                None
            }
        }
    };
}
variants!(Field, Frame, Upper, Lower);
variants!(Depth, Eight, Sixteen, Float);
variants!(Space, Layer, World, View, Screen);
variants!(LayerKind, Av, Text, Shape, Model, Camera, Light, Sound);

// One field list for both directions. The struct literal fails to compile
// when a field is added without specifying its place in the packet.
macro_rules! record {
    ($t:ty, $($field:ident),+ $(; $extra:ident)?) => {
        impl Wire for $t {
            fn put(&self, dst: &mut Vec<u8>) {
                $(self.$field.put(dst);)+
            }
            fn get(src: &mut &[u8]) -> Option<Self> {
                Some(Self { $($field: Wire::get(src)?,)+ $($extra: Default::default(),)? })
            }
        }
    };
}
record!(Rect, left, top, right, bottom);
record!(Bin, three_d, layers);
record!(Picture, index, whole, size, origin);
record!(
    LayerInfo,
    start,
    in_point,
    out_point,
    stretch,
    draft,
    pixel_aspect,
    duration,
    adjustment,
    three_d,
    solid,
    bounds,
    comp_background,
    to_world,
    kind,
    id
);
record!(
    Layer,
    info,
    flat,
    parent,
    matte,
    source_time,
    opacity,
    active,
    effects,
    flatten,
    keys
);
record!(Mark, kind, points, color, width);
record!(
    Viewport, scale, origin, size, fallow, checker, frozen, cell, colors, channel, exposure,
    transform, lines
);
record!(Scene, view, bins, layers, current, time, roi, field, blank, downsample, bits; comp);
record!(Draw, scene, depth, inputs, output);
record!(Transform, scene, spaces, layer, camera, view_time, matrix);

macro_rules! packet {
    ($t:ty) => {
        impl $t {
            pub(crate) fn pack(self) -> Packet {
                let mut dst = Vec::new();
                self.put(&mut dst);
                // Scene queries need composition facts, never a project path.
                let mut comp = self.scene.comp;
                comp.project = None;
                Box::new((comp, dst.into()))
            }

            /// Decode a complete message from the host.
            pub fn unpack(packet: Packet) -> Option<Self> {
                let (comp, bytes) = *packet;
                let mut src: &[u8] = &bytes;
                let mut value = Self::get(&mut src)?;
                value.scene.comp = comp;
                src.is_empty().then_some(value)
            }
        }
    };
}
packet!(Draw);
packet!(Transform);

impl Transform {
    /// Use the same binary representation in both directions. Returning
    /// the matrix through JSON numbers would lose non-canonical float bits.
    pub fn matrix_bytes(matrix: [[f64; 4]; 4]) -> bae_model::Bytes {
        let mut bytes = Vec::with_capacity(128);
        matrix.put(&mut bytes);
        bytes.into()
    }

    pub(crate) fn read_matrix(mut bytes: &[u8]) -> Option<[[f64; 4]; 4]> {
        let matrix = Wire::get(&mut bytes)?;
        bytes.is_empty().then_some(matrix)
    }
}

#[test]
fn scene_packet_preserves_bits_and_rejects_partial_messages() {
    let mut scene = Scene::default();
    scene.comp.name = "Scene 🎬".into();
    scene.comp.project = Some("private.aep".into());
    scene.time = -1001;
    scene.bins.push(Bin {
        three_d: true,
        layers: vec![0],
    });
    let info = LayerInfo {
        start: -0.,
        in_point: 0.,
        out_point: 5.,
        stretch: -1.,
        draft: true,
        pixel_aspect: 1.5,
        duration: 5.,
        adjustment: false,
        three_d: true,
        solid: false,
        bounds: [0., 0., 3., 2.],
        comp_background: [0.; 3],
        to_world: Some(crate::ipc::IDENTITY),
        kind: LayerKind::Camera,
        id: 8,
    };
    scene.layers.push(Layer {
        info,
        flat: Some(crate::ipc::IDENTITY),
        parent: Some((0, -2)),
        matte: None,
        source_time: 2.,
        opacity: 0.125,
        active: true,
        effects: 2,
        flatten: false,
        keys: [None, Some(u64::MAX)],
    });
    let packet = Transform {
        scene,
        spaces: [Space::View, Space::World],
        layer: 0,
        camera: Some(0),
        view_time: 500,
        matrix: crate::ipc::IDENTITY,
    }
    .pack();
    let t = Transform::unpack(packet.clone()).unwrap();
    assert_eq!(t.scene.comp.name, "Scene 🎬");
    assert!(t.scene.comp.project.is_none());
    assert_eq!(t.scene.layers[0].info, info);
    assert_eq!(t.scene.layers[0].info.start.to_bits(), (-0.0f64).to_bits());
    assert_eq!(t.scene.layers[0].keys, [None, Some(u64::MAX)]);
    assert_eq!(t.pack(), packet);
    let mut bytes = packet.1.to_vec();
    bytes.push(0);
    assert!(Transform::unpack(Box::new((CompInfo::default(), bytes.clone().into()))).is_none());
    bytes.truncate(bytes.len() - 2);
    assert!(Transform::unpack(Box::new((CompInfo::default(), bytes.into()))).is_none());
    assert!(Vec::<Layer>::get(&mut usize::MAX.to_le_bytes().as_slice()).is_none());
}
