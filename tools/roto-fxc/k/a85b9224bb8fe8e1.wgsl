alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,4096>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,4096>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=4096u{return;}
let t=i/4u;let iy=i32((t/32u)*2u)-0;let ix=i32((t%32u)*2u)-0;let ch=i%4u;let x=ix+i32((ch/1u)%2u);let y=iy+i32(ch/2u);
 if x>=0 && y>=0 && x<64 && y<64{dst[i]=src[u32(y*64+x)*1u+ch%1u];}else{dst[i]=V(0.0);}
}