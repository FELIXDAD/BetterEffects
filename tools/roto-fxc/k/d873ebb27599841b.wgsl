alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,65536>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,147456>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=147456u{return;}
let t=i/144u;let iy=i32((t/32u)*2u)-1;let ix=i32((t%32u)*2u)-1;let ch=i%144u;let x=ix+i32((ch/16u)%3u);let y=iy+i32(ch/48u);
 if x>=0 && y>=0 && x<64 && y<64{dst[i]=src[u32(y*64+x)*16u+ch%16u];}else{dst[i]=V(0.0);}
}