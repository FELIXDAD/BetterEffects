        PARAMS => unsafe {
            use after_effects_sys as ae;
            let info = &*(_asked as *const ae::PF_InData);
            let translated = NAME == "S_Glow\0";
            let inputs = if translated {
                [(50, "Brightness"),(52, "Threshold"),(54, "Glow Width"),(61, "Affect Alpha"),(65, "Source Opacity")]
            } else {
                [(1,"Opacity"),(2,"Width"),(3,"Flow"),(4,"Screen"),(5,"Random Seed")]
            };
            for (id, name) in inputs {
                let mut p: ae::PF_ParamDef = std::mem::zeroed();
                p.uu.id = id;
                p.param_type = ae::PF_Param_FIX_SLIDER;
                for (dest, c) in p.name_do_not_use_directly.iter_mut().zip(name.bytes()) {
                    *dest = c as _;
                }
                p.u.fd.valid_max=100<<16;
                p.u.fd.slider_max=100<<16;
                p.u.fd.value=1<<16;
                p.u.fd.dephault=1<<16;
                let ret=info.inter.add_param.unwrap()(info.effect_ref,-1,&mut p);
                if ret != 0 {return ret;}
            }
            (*answer).params = 6;
        },
