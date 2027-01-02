            let mut count=0;
            if suite.PF_GetLayerChannelCount.unwrap()(i.effect_ref,0,&mut count)!=0 || count!=13 {return 8}
            let float=i32::from_be_bytes(*b"FLT4");
            let long=i32::from_be_bytes(*b"LON4");
            let names=["A","B","G","Motion.X","Motion.Y","Normal.X","Normal.Y","Normal.Z","ObjectID","R","Z","Motion.XY","Normal.XYZ"];
            for index in 0..=13 {
                let mut found=0;
                let mut reference=std::mem::zeroed();
                let mut desc:ae::PF_ChannelDesc=std::mem::zeroed();
                let status=suite.PF_GetLayerChannelIndexedRefAndDesc.unwrap()(i.effect_ref,0,index,&mut found,&mut reference,&mut desc);
                if index==13 {
                    if status!=9997 || found!=0 {return 9}
                    break
                }
                let name=std::ffi::CStr::from_ptr(desc.name.as_ptr().cast()).to_bytes();
                let ty=if index==8 {long} else {float};
                let dim=if index==11 {2} else if index==12 {3} else {1};
                let semantic=i32::from_be_bytes(if index==10 {*b"DPTH"} else {*b"UNKN"});
                if status!=0 || found!=1 || name!=names[index as usize].as_bytes() || desc.dimension!=dim || desc.channel_type!=semantic || desc.data_type!=ty {return 10+index}
                if !matches!(index,8|10|11|12) {continue}
                for time in [1024,0,2048] {
                    if index>10 && time!=1024 { continue }
                    let mut chunk:ae::PF_ChannelChunk=std::mem::zeroed();
                    let get=suite.PF_CheckoutLayerChannel.unwrap()(i.effect_ref,&mut reference,time,1024,25600,ty,&mut chunk);
                    if get!=0 || chunk.widthL!=17 || chunk.heightL!=5 || chunk.dimensionL!=dim || chunk.row_bytesL!=68*dim || chunk.data_type!=ty || chunk.channel_ref.opaque!=reference.opaque || chunk.dataH.is_null() || chunk.dataPV.is_null() {return 30+index}
                    for sample in 0..85 {
                        for k in 0..dim as usize {
                            let bits=chunk.dataPV.cast::<u32>().add(sample*dim as usize+k).read_unaligned();
                            let expected=match index {
                                8 => if time==1024 {3200+sample as u32} else {16_777_217},
                                10 => if time==1024 {(55.0+sample as f32).to_bits()} else {42.5f32.to_bits()},
                                11 => [2.0f32,-1.0][k].to_bits(),
                                _ => [0.5f32,-0.5,0.0][k].to_bits(),
                            };
                            if bits!=expected {return 50+index}
                        }
                    }
                    if suite.PF_CheckinLayerChannel.unwrap()(i.effect_ref,&mut reference,&mut chunk)!=0 {return 70+index}
                }
            }
            basic.ReleaseSuite.unwrap()(name,1);
            (*output).data.cast::<[u8;4]>().write([255,13,6,0]);
        }
        0
    }
}
