
#[test]
fn measure_expanded_effects() {
    use crate::props::{Node, effect_nodes};
    let mut fx = Fx::new();
    let lang=std::env::var("BENCH_LANG").unwrap();
    bae_ui::i18n::set_lang(if lang=="zh" {bae_ui::Lang::Zh} else {bae_ui::Lang::En});
    let regs = registries(&fx.resources).unwrap();
    let mut def = (*regs.def("ADBE Fill").unwrap()).clone();
    def.plugin = Some(bae_model::effect::PluginRef {id:bae_aex::catalog::OWNER.to_owned(),version:"3.0.0-dev+1".into()});
    def.params = ["Brightness", "Threshold", "Glow Width", "Opacity", "Position", "Flow", "Render", "Size"].into_iter().zip([50,52,54,102,103,104,105,106]).map(|(name,id)| {
        let mut p=def.params.last().unwrap().clone(); p.kind=bae_model::ParamKind::Angle; p.default=Some(bae_model::Value::Float(1.0)); p.flags=Default::default();
        p.name=name.to_owned();
        p.id=id;
        p.flags.ae_type=Some(2);
        p
    }).collect();
    for name in ["S_Glow","New Test"] {
        def.match_name=name.into();
        def.name=name.into();
        regs.defs.register(bae_app::Owner::plugin(bae_aex::catalog::OWNER),bae_render::effect::registry_id(name),def.clone()).unwrap();
    }
    let mut layers=vec![fx.comp_with_layer()];
    let comp=bae_motion::query::owning_comp(&fx.stage,&layers[0]).unwrap();
    for _ in 1..200 {
        let out=fx.run("layer.create", json!({"comp":comp,"kind":"solid"}));
        layers.push(PrimPath::new(out["path"].as_str().unwrap()).unwrap());
    }
    for name in ["S_Glow","New Test"] {
        fx.run("effect.apply",json!({"layers": layers,"match_name":name}));
    }
    let frame=|| layers.iter().map(|l| {
        let nodes=std::hint::black_box(effect_nodes(&fx.stage,l));
        nodes.iter().map(|n|match n { Node::Group { children,.. } => children.iter().filter(|n|matches!(n,Node::Prop{..})).count(), _ => 0 }).sum::<usize>()
    }).sum::<usize>();
    let rows=frame();
    println!("expanded rows={rows}");
    assert_eq!(rows,3200);
    for _ in 0..50 {std::hint::black_box(frame());}
    let now=std::time::Instant::now();
    for _ in 0..1000 { std::hint::black_box(frame()); }
    println!("{lang} per frame {:.5}ms",now.elapsed().as_secs_f64());
}
