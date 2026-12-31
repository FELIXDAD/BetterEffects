    #[test]
    fn sprite_source_retries_with_the_hidden_precomp_metadata() {
        let mut pixels = vec![0; 640 * 360 * 8];
        let mut input = World {
            width: 640,
            height: 360,
            origin: [0; 2],
            depth: Depth::Sixteen,
            pixels: &mut pixels,
        };
        for with_facts in [false, true] {
            let when = crate::host::tests::still_frame();
            let mut comp = comp_layers();
            let layer = &mut comp[1];
            let f = layer.facts.as_mut().unwrap();
            assert!(!f.enabled);
            f.source = Some(SourceItem {
                id: 50, kind: "comp".into(), size: [64,64], has_video: true,
                ..SourceItem::default()
            });
            if !with_facts {
                for layer in &mut comp { layer.facts = None; }
            }
            Call::running_frame(when, &mut input, &mut [], &comp, true, |call| {
                let shows = call.frame.as_mut().unwrap().layer_handle(2).unwrap();
                let mut item = std::ptr::null_mut();
                let mut id = -1;
                // SAFETY: this frame owns the layer, outputs are local.
                let a = unsafe { source_item(shows, &mut item) };
                let b = unsafe { source_item_id(shows, &mut id) };
                let asked = call.frame.as_ref().unwrap().layers_wanted;
                eprintln!("facts={with_facts} source={a} source_id={b} requested={asked:?} item={} id={id}", !item.is_null());
                if with_facts {
                    assert_eq!((a,b,item_id(item),id), (ok(),ok(),Some(50),50));
                    assert_eq!(super::super::script::item_of(item).unwrap().1.unwrap().size,[64,64]);
                    assert!(asked.is_none() && call.unsupported().is_none());
                } else {
                    assert_ne!(a,ok());
                    assert_ne!(b,ok());
                    assert_eq!(call.unsupported(), Some("a layer's source"));
                    assert_eq!(asked, Some(LayerDetail::Facts));
                }
            });
        }
    }
