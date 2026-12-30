        let steps = [-4,-2,-1,0,1,2,4,6];
        if cmd == ae::PF_Cmd_SMART_PRE_RENDER as u32 {
            let x = &*extra.cast::<ae::PF_PreRenderExtra>();
            for half in steps {
                let t = i.current_time + half * i.time_step / 2;
                let id = 100 + half;
                let mut result: ae::PF_CheckoutResult = std::mem::zeroed();
                let err = (*x.cb).checkout_layer.unwrap()(i.effect_ref, 0, id, &(*x.input).output_request,
                    t, i.time_step, i.time_scale, &mut result);
                let r = result.result_rect;
                log::note("pre", &half.to_string(), &a.when, err as i32, &format!(
                    "t={}/{} rect={},{},{},{} ref={}x{}",t,i.time_scale,r.left,r.top,r.right,r.bottom,
                    result.ref_width,result.ref_height));
            }
        }
        if cmd == ae::PF_Cmd_SMART_RENDER as u32 {
            let x = &*extra.cast::<ae::PF_SmartRenderExtra>();
            let extra_case = a.when.starts_with("SMART_RENDER 9 ");
            for half in steps.into_iter().chain(extra_case.then_some(99)) {
                let id = 100 + half;
                let mut ptr = std::ptr::null_mut();
                let err = (*x.cb).checkout_layer_pixels.unwrap()(i.effect_ref, id, &mut ptr);
                let answer = match (err,ptr.is_null()) {
                    (0,false) => {
                        let p = &*ptr;
                        let mut info = format!("{}x{} data={} rowbytes={}",p.width,p.height,!p.data.is_null(),p.rowbytes);
                        if (*x.input).bitdepth == 8 && !p.data.is_null() && p.width>0 && p.height>0 && p.rowbytes>=4 {
                            let argb = std::slice::from_raw_parts(p.data.cast::<u8>(),4);
                            info.push_str(&format!(" argb={argb:?}"));
                        }
                        (*x.cb).checkin_layer_pixels.unwrap()(i.effect_ref,id);
                        info
                    }
                    (_,null) => format!("null={null}"),
                };
                log::note("pixels", &half.to_string(), &a.when, err as i32, &answer);
            }
        }
