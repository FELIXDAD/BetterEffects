alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,49152>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,84672>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=84672u{return;}

let t=i/48u;let block=t/196u;let a=t%196u;
let row=(block/3u)*14u+a/14u;let col=(block%3u)*14u+a%14u;
if row<32u && col<32u{dst[i]=src[(row*32u+col)*48u+i%48u];}else{dst[i]=V(0.0);}
}