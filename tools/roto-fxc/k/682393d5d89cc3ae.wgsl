alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,49152>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,49152>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=49152u{return;}
let t=i/48u;let b=0u;let p=t;
let h=(i/16u)%3u;dst[i]=src[((b*3u+h)*1024u+p)*16u+i%16u];
}