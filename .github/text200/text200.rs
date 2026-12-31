// Standalone probe. All counters and the two public entry points are CI-only.
use bae_anim::{EvaluatedLayer, EvaluatedPrim, evaluate_comp};
use bae_model::{AttrSpec, AuthorId, Op, PrimPath, PrimType, Stage, TextDocument, Time, Value};
use bae_render::LayerContent;
use bae_text::render::{TextProvider, TextSource, draw_cpu};
use kurbo::Affine;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::Arc,
    time::Instant,
};

thread_local! { static COUNTS: Cell<(u64,u64)> = const { Cell::new((0,0)) }; }
struct Count;
fn note(size: usize) {
    let (calls, bytes) = COUNTS.get();
    COUNTS.set((calls + 1, bytes + size as u64));
}
// SAFETY: Delegate all allocator operations to System unchanged.
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        note(l.size());
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note(n);
        unsafe { System.realloc(p, l, n) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static COUNT: Count = Count;

fn path(s: &str) -> PrimPath {
    PrimPath::new(s).unwrap()
}

fn sample() -> EvaluatedLayer {
    let mut stage = Stage::new();
    stage
        .transact(&AuthorId::new("user:test").unwrap(), "text sample", |tx| {
            for (s, kind) in [
                ("/comps", PrimType::FOLDER),
                ("/comps/main", PrimType::COMP),
                ("/comps/main/layers", PrimType::FOLDER),
                ("/comps/main/layers/a", PrimType::LAYER),
            ] {
                tx.apply(Op::CreatePrim {
                    path: path(s),
                    specifier: Default::default(),
                    prim_type: Some(kind),
                    index: None,
                })?;
            }
            for (s, key, value) in [
                (
                    "/comps/main",
                    "duration",
                    Value::Time(Time::from_seconds(2.)),
                ),
                ("/comps/main/layers/a", "kind", Value::Enum("text".into())),
            ] {
                tx.apply(Op::SetAttr {
                    path: path(s),
                    attr: key.into(),
                    spec: Some(AttrSpec::with_value(value)),
                })?;
            }
            Ok::<_, bae_model::ModelError>(())
        })
        .unwrap();
    evaluate_comp(&stage, &path("/comps/main"), Time::ZERO)
        .unwrap()
        .layers[0]
        .clone()
}

fn prim(ty: PrimType, attrs: &[(&str, Value)]) -> EvaluatedPrim {
    EvaluatedPrim {
        path: path("/test"),
        prim_type: Some(ty),
        attrs: attrs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect(),
        children: Vec::new().into(),
    }
}

fn scene(base: &EvaluatedLayer, animated: bool, offset: f64) -> Vec<EvaluatedLayer> {
    let mut group = prim(
        PrimType::TEXT_ANIMATOR,
        &[
            ("animator:position", Value::Vec3([0., 15., 0.])),
            ("animator:opacity", 40.0.into()),
        ],
    );
    group.children = vec![prim(
        PrimType::TEXT_SELECTOR,
        &[
            ("based_on", Value::Enum("characters".into())),
            ("units", Value::Enum("index".into())),
            ("start", 0.0.into()),
            ("end", 10.0.into()),
            ("offset", offset.into()),
        ],
    )]
    .into();
    (0..200)
        .map(|i| {
            let mut layer = base.clone();
            layer.path = path(&format!("/comps/main/layers/l{i}"));
            let text = format!("普通文字横向排列测试画面逐字动画第{i:03}");
            assert_eq!(text.chars().count(), 20);
            layer.text = Some(Box::new(TextDocument::new(
                text,
                "NotoSansCJKsc-Regular",
                17.0,
            )));
            if animated {
                layer.text_animators = vec![group.clone()].into();
            }
            layer
        })
        .collect()
}

fn source(provider: &TextProvider, layer: &EvaluatedLayer) -> (u64, Arc<TextSource>) {
    let LayerContent::Custom(content) = bae_render::anim::drawn(layer) else {
        unreachable!()
    };
    (content.hash, provider.text_source(&content).unwrap())
}

fn main() {
    let out = std::env::args().nth(1).unwrap();
    let base = sample();
    for (mode, animated) in [("static", false), ("animated", true)] {
        let p = TextProvider::new();
        p.load_fonts();
        let mut warm = base.clone();
        warm.text = Some(Box::new(TextDocument::new(
            "预热普通中文123",
            "NotoSansCJKsc-Regular",
            17.,
        )));
        std::hint::black_box(source(&p, &warm));
        for (phase, offset) in [("first", 0.), ("next", 1.)] {
            let input = scene(&base, animated, offset);
            let mut list = Vec::with_capacity(input.len());
            bae_text::counts();
            COUNTS.set((0, 0));
            let t = Instant::now();
            for layer in &input {
                list.push(source(&p, layer));
            }
            let elapsed = t.elapsed();
            let (calls, bytes) = COUNTS.get();
            let [hits, lookups, misses, builds] = bae_text::counts();
            let mut keys = Vec::new();
            for (hash, src) in &list {
                assert_eq!(src.layout().chars.len(), 20);
                assert!(
                    src.layout()
                        .runs
                        .iter()
                        .flat_map(|r| &r.glyphs)
                        .all(|g| g.id != 0)
                );
                if animated {
                    assert!(!src.layout().styles.is_empty());
                }
                keys.extend(hash.to_le_bytes());
            }
            std::fs::write(format!("{out}/{mode}-{phase}.keys"), keys).unwrap();
            let mut ctx = vello_cpu::RenderContext::new(3840, 2160);
            let mut image = vello_cpu::Pixmap::new(3840, 2160);
            let mut resources = vello_cpu::Resources::new();
            let t = Instant::now();
            for (i, (_, src)) in list.iter().enumerate() {
                draw_cpu(
                    &mut ctx,
                    src.layout(),
                    Affine::translate(((i % 10 * 384 + 16) as f64, (i / 10 * 108 + 48) as f64)),
                );
            }
            ctx.flush();
            ctx.render(&mut image, &mut resources);
            let raster = t.elapsed();
            let raw = image.data_as_u8_slice();
            assert!(raw.iter().any(|&v| v != 0));
            std::fs::write(format!("{out}/{mode}-{phase}.rgba"), raw).unwrap();
            println!(
                "{mode}\t{phase}\t{:.6}\t{:.6}\t{hits}\t{lookups}\t{misses}\t{builds}\t{calls}\t{bytes}",
                elapsed.as_secs_f64() * 1000.,
                raster.as_secs_f64() * 1000.
            );
        }
    }
}
