alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,65536>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,589824>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=589824u{return;}
let t=i/576u;let iy=i32((t/32u)*1u)-1;let ix=i32((t%32u)*1u)-1;let ch=i%576u;let x=ix+i32((ch/64u)%3u);let y=iy+i32(ch/192u);
 if x>=0 && y>=0 && x<32 && y<32{dst[i]=src[u32(y*32+x)*64u+ch%64u];}else{dst[i]=V(0.0);}
}