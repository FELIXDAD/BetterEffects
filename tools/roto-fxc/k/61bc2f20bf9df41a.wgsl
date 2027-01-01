alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,32768>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,32768>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=32768u{return;}
let t=i/32u;let h=i/4u%8u;dst[i]=src[(h*1024u+t)*4u+i%4u];
}