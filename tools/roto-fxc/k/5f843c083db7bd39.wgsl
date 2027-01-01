alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,65536>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,147456>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=147456u{return;}
let t=i/9u;let iy=i32((t/128u)*2u)-1;let ix=i32((t%128u)*2u)-1;let ch=i%9u;let x=ix+i32((ch/1u)%3u);let y=iy+i32(ch/3u);
 if x>=0 && y>=0 && x<256 && y<256{dst[i]=src[u32(y*256+x)*1u+ch%1u];}else{dst[i]=V(0.0);}
}