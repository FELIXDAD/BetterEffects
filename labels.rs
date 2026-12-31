        PARAMS => unsafe {
            use after_effects_sys as ae;
            let info = &*(_asked as *const ae::PF_InData);
            let translated = NAME == "S_Glow\0";
            let inputs = if translated {
                [(50, "Brightness"),(52, "Threshold"),(54, "Glow Width"),(100,"Show"),(238,"Save Preset")]
            } else {
                [(1,"Opacity"),(2,"Width"),(3,"Flow"),(4,"Screen"),(5,"Random Seed")]
            };
            for (id, name) in inputs {
                let mut p: ae::PF_ParamDef = std::mem::zeroed();
                p.uu.id = id;
                if id == 100 {
                    p.param_type = ae::PF_Param_POPUP as _;
                    p.u.pd.num_choices = 2;
                    p.u.pd.u.namesptr = c"Result|Threshold".as_ptr();
                    p.u.pd.value = 1;
                    p.u.pd.dephault = 1;
                } else if id == 238 {
                    p.param_type = ae::PF_Param_BUTTON as _;
                    p.flags = ae::PF_ParamFlag_SUPERVISE as _;
                    p.u.button_d.u.namesptr = c"Save Preset".as_ptr();
                } else {
                    p.param_type = ae::PF_Param_FIX_SLIDER as _;
                    p.u.fd.valid_max=100<<16;
                    p.u.fd.slider_max=100<<16;
                    p.u.fd.value=1<<16;
                    p.u.fd.dephault=1<<16;
                }
                for (dest, c) in p.name_do_not_use_directly.iter_mut().zip(name.bytes()) {
                    *dest = c as _;
                }
                let ret=info.inter.add_param.unwrap()(info.effect_ref,-1,&mut p);
                if ret != 0 {return ret;}
            }
            (*answer).params = 6;
        },
