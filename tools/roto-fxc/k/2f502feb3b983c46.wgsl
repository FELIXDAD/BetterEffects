alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,65536>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,147456>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=147456u{return;}
let t=i/36u;let iy=i32((t/64u)*2u)-1;let ix=i32((t%64u)*2u)-1;let ch=i%36u;let x=ix+i32((ch/4u)%3u);let y=iy+i32(ch/12u);
 if x>=0 && y>=0 && x<128 && y<128{dst[i]=src[u32(y*128+x)*4u+ch%4u];}else{dst[i]=V(0.0);}
}