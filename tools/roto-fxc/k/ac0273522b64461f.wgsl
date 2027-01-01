alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,512>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,512>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=512u{return;}
let h=i/64u;let c=i/2u%32u;let p=i%2u*256u+h*8u+c/4u;
 let j=c%4u;dst[i]=V(src[p][j],src[p+64u][j],src[p+128u][j],src[p+192u][j]);
}