alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,512>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,512>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=512u{return;}
let t=i/64u;let h=i/8u%8u;dst[i]=src[(h*8u+t)*8u+i%8u];
}