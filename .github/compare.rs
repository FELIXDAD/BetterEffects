
#[test]
fn original_and_new_defaults() {
    let dir = std::path::PathBuf::from(std::env::var("OUT").unwrap());
    let old = std::env::var_os("RUN_OLD").is_some();
    let mut fx = Fx::new();
    let comp = p(fx.run("comp.create", json!({"width":640,"height":360,"fps":25}))["path"].as_str().unwrap());
    let layer = fx.solid(&comp,[0.,0.,0.25],[640,360]);
    fx.apply(&layer, "ADBE Numbers2");
    let draw = |fx:&mut Fx,name:&str| {
        let r = fx.renderer.as_mut().unwrap();
        let rc = fx.eval.evaluate(&fx.stage,&comp,Time::ZERO).unwrap();
        let f = r.render_frame(&rc,&RenderRequest::full()).unwrap();
        let data = r.read_rgba8(&f, OutputAlpha::Premultiplied).unwrap().data;
        std::fs::write(dir.join(name),&data).unwrap();
    };
    let path=dir.join("old.bae");
    if old {
        draw(&mut fx,"old.rgba");
        Project::from_stage(fx.stage).save_as(&path).unwrap();
    } else {
        draw(&mut fx,"new.rgba");
        let project=Project::open(&path).unwrap();
        let mut fx=Fx::new();
        fx.stage=project.stage;
        let comp=bae_motion::query::comps(&fx.stage)[0].clone();
        let r=fx.renderer.as_mut().unwrap();
        let rc=fx.eval.evaluate(&fx.stage,&comp,Time::ZERO).unwrap();
        let f=r.render_frame(&rc,&RenderRequest::full()).unwrap();
        let data=r.read_rgba8(&f,OutputAlpha::Premultiplied).unwrap().data;
        let before=std::fs::read(dir.join("old.rgba")).unwrap();
        let diff=before.iter().zip(data.iter()).filter(|(a,b)|a!=b).count();
        println!("Old BAE changed bytes = {diff} / {}",before.len());
        assert_eq!(before.len(),data.len()); assert_eq!(diff,0);
    }
}
