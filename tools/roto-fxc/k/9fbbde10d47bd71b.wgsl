alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,32768>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,32768>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=32768u{return;}
let h=i/4096u;let c=i/256u%16u;let p=i%256u*128u+h*4u+c/4u;
 let j=c%4u;dst[i]=V(src[p][j],src[p+32u][j],src[p+64u][j],src[p+96u][j]);
}