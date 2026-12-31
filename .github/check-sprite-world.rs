    #[test]
    fn sprite_pixels_are_the_source_square_at_full_size() {
        let mut pixels = vec![0; 640 * 360 * 8];
        let mut input = World {
            width: 640, height: 360, depth: Depth::Sixteen, origin: [0;2], pixels: &mut pixels,
        };
        let row = 64 * 8;
        let mut square = vec![0;row*64];
        for y in 16..48 {
            for p in square[y*row+16*8..y*row+48*8].chunks_exact_mut(2) {
                p.copy_from_slice(&32768u16.to_ne_bytes());
            }
        }
        let expected = square.clone();
        let mut texture = World {
            width: 64, height: 64, depth: Depth::Sixteen, origin: [0;2], pixels: &mut square,
        };
        for frame_num in [24,48,24] {
            let mut when = still_frame();
            when.at.time = frame_num;
            when.at.scale = 24;
            let time = LayerTime { time: frame_num, scale:24 };
            Call::running_frame(when, &mut input, &mut [], &[], true, |call| {
                let frame = call.frame.as_mut().unwrap();
                // SAFETY: zero is a valid layer parameter, the frame and both worlds are live.
                unsafe {
                    frame.defs = vec![std::mem::zeroed();2];
                    frame.defs[1].param_type = ae::PF_Param_LAYER;
                    frame.layer_ids = vec![(1,2)];
                    frame.others = vec![(1,time,texture.layer())];
                    let effect = (&raw mut *call).cast();
                    let mut result: ae::PF_CheckoutResult = std::mem::zeroed();
                    let err=checkout_layer(effect,1,7,std::ptr::null(),time.time,1,time.scale,&mut result);
                    assert_eq!((err,result.ref_width,result.ref_height), (0,64,64));
                    let mut world=std::ptr::null_mut();
                    assert_eq!(checkout_layer_pixels(effect,7,&mut world),0);
                    let w=world.as_ref().unwrap();
                    assert_eq!((w.width,w.height,world_format(w)), (64,64,ARGB64));
                    for y in 0..64 {
                        let given=std::slice::from_raw_parts(w.data.cast::<u8>().add(y*w.rowbytes as usize),row);
                        assert_eq!(given,&expected[y*row..(y+1)*row],"row {y}");
                    }
                    eprintln!("frame={frame_num} world=64x64 ARGB64, 4096 identical pixels");
                }
            });
        }
    }
