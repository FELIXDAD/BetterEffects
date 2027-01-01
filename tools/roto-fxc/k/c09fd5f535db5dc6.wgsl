alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,147456>;
@group(0) @binding(1) var<storage,read_write> q:array<V,49152>;
@group(0) @binding(2) var<storage,read_write> kt:array<V,49152>;
@group(0) @binding(3) var<storage,read_write> values:array<V,49152>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=49152u{return;}

let head=i/16384u;let token=(i/16u)%1024u;let block=head/3u;
let start=(block*1024u+token)*144u+(head%3u)*16u+i%16u;
q[i]=src[start];values[i]=src[start+96u];
let ch=(i/256u)%64u;
let p=(block*1024u+(i%256u)*4u)*144u+48u+(head%3u)*16u+ch/4u;
kt[i]=V(src[p][ch%4u],src[p+144u][ch%4u],src[p+288u][ch%4u],src[p+432u][ch%4u]);
}