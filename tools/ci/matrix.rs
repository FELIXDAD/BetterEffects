
#[test]
fn flac_matrix() {
    use bae_media::{AudioSource, FileAudio, Waveform, mix::AudioMix, wav::WavWriter};
    let root = std::path::PathBuf::from(std::env::var("AUDIO_CASES").unwrap());
    let cases: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(root.join("cases.json")).unwrap()).unwrap();
    let mut broken = vec![];
    'scene: for case in &cases {
        let name=case["name"].as_str().unwrap();
        if !name.starts_with("unknown") && name!="wide.flac" && name!="narrow.flac" {continue;}
        let lossless=name.ends_with(".flac")||name.ends_with(".wav")||name.ends_with(".aiff");
        let file=root.join(name);
        let seconds=case["seconds"].as_u64().unwrap();
        let rate=case["rate"].as_u64().unwrap();
        let channels=case["channels"].as_u64().unwrap();
        let clock=std::time::Instant::now();
        let mut h = Harness::new();
        let mut builder = AppBuilder::new();
        builder.add_module(bae_effects::EffectsModule);
        let defs = builder.build().get_registry::<bae_model::EffectDef>().unwrap();
        bae_motion::effect::register_effect_commands(&mut h.reg, defs);
        let probe_at=std::time::Instant::now();
        let files = crate::import::probe(std::slice::from_ref(&file), &crate::import::ImportDefaults::default());
        let probe_us=probe_at.elapsed().as_micros();
        if files.files.is_empty() {
            eprintln!("IMPORT FAILED {name} {:?}",files.failed);
            broken.push(name);
            continue;
        }
        h.run("item.import",json!({"files":files.files}));
        let asset=h.stage.children(&PrimPath::new(query::ASSETS_FOLDER).unwrap())[0].clone();
        let source_length=bae_model::asset::item_duration(&h.stage.prim(&asset).unwrap()).map(|v|v.as_seconds());
        let comp:PrimPath=serde_json::from_value(h.run("comp.create_from_items",json!({"items":[asset],"fps":30.0}))["comps"][0].clone()).unwrap();
        h.session().lock().open_comp(&comp);
        let info=query::comp_info(&h.stage,&comp).unwrap();
        let mut source=FileAudio::open(&file).unwrap();
        let frames=source.info().frame_count;
        let meta=bae_media::audio::probe(&file);
        let past=FileAudio::open(&file).unwrap().read((seconds+3)*rate,10).map(|p|p.frames()).map_err(|e|e.to_string());
        eprintln!("META {name} rate={rate} channels={channels} open_us={probe_us} got={:?} probe={meta:?} asset={source_length:?} comp={} past={past:?}",source.info(),info.duration.as_seconds());
        if name=="unknown.flac" || name=="unknown_all.flac" {
            let mut work=AudioMix::from_stage(&h.stage,&comp);
            let mut out=[[0.0;2];1600];
            let after=work.render(3*48000,48000,&mut out);
            eprintln!("OFFSET {name} work_area_start=3s cold_mix={after:?}");
            if after.is_err() || out.iter().flatten().any(|&v| v!=0.) {broken.push(name);}
        }
        let begin=std::time::Instant::now();
        h.action(&mut TimelinePanel::default(),Invocation::new("motion.anim.convert_audio_to_keyframes"));
        let inv=loop {
            if let Some(inv)=h.dialog_frame(vec![]).invocations.into_iter().next() {break inv;}
            if let Some(crate::dialogs::Dialog::Alert{message,..})=&h.dialogs().lock().open {
                eprintln!("FAILED MENU {name} {message}"); broken.push(name); continue 'scene;
            }
            assert!(begin.elapsed().as_secs()<180,"timeout {name}");
            std::thread::sleep(std::time::Duration::from_millis(6));
        };
        let path:PrimPath=serde_json::from_value(h.run(&inv.id,inv.params)["path"].clone()).unwrap();
        let elapsed=begin.elapsed().as_millis();
        let sliders=bae_motion::effect::effects_of(&h.stage,&path);
        assert_eq!(sliders.len(),3);
        let mut values=Vec::new();
        for effect in &sliders {
            let attr=query::attr_spec(&h.stage,effect,&bae_model::effect::param_attr(1)).unwrap();
            let at=|i:i64|attr.keyframes[&info.frame_rate.frame_to_time(i)].value.as_f64().unwrap();
            values.push((attr.keyframes.len(),at(3),at(17),at(info.frame_count()-1)));
        }
        eprintln!("KEYS {name} ms={elapsed} lhs_rhs_both(count,early,late,end)={values:?}");
        h.stage.undo(&h.author).unwrap();
        assert!(h.stage.prim(&path).is_none());
        let waveform=Waveform::from_source(&mut source,512).unwrap();
        let peak=waveform.peak((rate/1024) as usize,0).unwrap();
        let mut mix=AudioMix::from_stage(&h.stage,&comp);
        let target=root.join("roundtrip.wav");
        let mut writer=WavWriter::create(&target,48000).unwrap();
        let mut pos=0;
        // The whole short clip, or one second at each end of a long composition.
        let mut chunk=vec![[0.0;2];1600];
        let count=info.frame_count();
        for n in (0..count).filter(|n|*n<30||*n>=count-30) {
            mix.render(n*1600,48000,&mut chunk).unwrap();
            writer.write(&chunk).unwrap();
            pos+=1600_u64;
        }
        writer.finish().unwrap();
        let mut wav=FileAudio::open(&target).unwrap();
        let signal=wav.read(24000,2400).unwrap();
        let back=wav.read(pos-4800,2400).unwrap();
        let rms=|xs:&[f32]|(xs.iter().step_by(2).map(|x|f64::from(*x).powi(2)).sum::<f64>()*2.0/xs.len() as f64).sqrt()*100.;
        let (heard,tail)=(rms(&signal.samples),rms(&back.samples));
        eprintln!("CHECK {name} buckets={} peak={peak:?} exportedRMS={heard:.3},{tail:.3} total_ms={}",waveform.buckets(),clock.elapsed().as_millis());
        let expected=37.5/std::f64::consts::SQRT_2;
        let right=if channels==1 {expected} else {expected*0.5};
        if name=="truncated.flac" {
            if values[0].0!=30 || values[0].2<23.0 || values[0].3!=0.0 || heard < 23.0 || tail > 0.0001 {broken.push(name);}
        } else if lossless {
            let keys=values.iter().zip([expected,right,(expected+right)/2.]).all(|(&(n,a,b,z),v)|n==seconds as usize*30 && (a-v/4.).abs()<0.025 && (b-v).abs()<0.025 && (z-v).abs()<0.025);
            if !keys || source_length!=Some(seconds as f64) || frames!=Some(rate*seconds)
              || !matches!(past,Ok(0)) || meta[0].frame_count!=frames || waveform.buckets()!=((rate*seconds).div_ceil(512) as usize)
              || waveform.channels as u64!=channels || (peak[1]-0.375).abs()>0.002 || (heard-expected).abs()>0.03 || (tail-expected).abs()>0.03 {broken.push(name);}
        } else if values[0].2<16.0 || heard < 16.0 || !source_length.is_some_and(|s|(s-1.).abs()<0.1) {broken.push(name);}
    }
    assert!(broken.is_empty(),"Bad inputs: {broken:?}");
}
