alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,256>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,256>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=256u{return;}
let h=i/32u;dst[i]=src[(i/4u%8u)*32u+h*4u+i%4u];
}