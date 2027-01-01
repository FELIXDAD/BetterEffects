alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,84672>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,49152>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=49152u{return;}
let t=i/48u;let y=t/32u;let x=t%32u;let b=(y/14u)*3u+x/14u;let p=(y%14u)*14u+x%14u;
let h=(i/16u)%3u;dst[i]=src[((b*3u+h)*196u+p)*16u+i%16u];
}