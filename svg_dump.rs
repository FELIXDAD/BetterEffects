
#[test]
fn svg_import_renders_fixtures() {
    let dir = PathBuf::from(std::env::var("SVG_DIR").unwrap());
    for name in ["inkscape", "figma", "illustrator", "geometry", "gradients", "unsupported"] {
        let xml=std::fs::read_to_string(dir.join(format!("{name}.svg"))).unwrap();
        let mut skipped=BTreeSet::new();
        let board=parse(&xml,name,&mut skipped).unwrap();
        eprintln!("{name} skipped {skipped:?}, board {:?}",board.size);
        if name!="unsupported"{assert!(skipped.is_empty());}
        let doc=AiDocument{name:name.to_string(),artboards:vec![board],..Default::default()};
        let mut stage=bae_model::Stage::new();
        let plan=plan_import(&doc,&stage,&ImportOptions{artboard_prims:false,..Default::default()}).unwrap();
        plan.batch.execute(&bae_model::CommandRegistry::with_builtins(),&mut stage,&bae_model::AuthorId::system()).unwrap();
        let evaluated=bae_anim::evaluate_comp(&stage,&plan.report.comps[0],bae_model::Time::ZERO).unwrap();
        let mut ctx=vello_cpu::RenderContext::new(240,160);
        for layer in evaluated.layers.iter().rev(){
            let mut warnings=Vec::new();
            let scene=bae_vector::shape_layer_scene(layer,&mut warnings);
            assert!(!scene.items.is_empty(),"empty {name}");
            eprintln!("{name}: {} shapes {warnings:?}",scene.items.len());
            bae_vector::render::draw_cpu(&mut ctx,&scene,Affine::translate((120.,80.)));
        }
        ctx.flush();
        let mut pixmap=vello_cpu::Pixmap::new(240,160);
        ctx.render(&mut pixmap,&mut vello_cpu::Resources::new());
        std::fs::write(dir.join(format!("{name}.rgba")),pixmap.data_as_u8_slice()).unwrap();
    }
}
