alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,65536>;
@group(0) @binding(1) var<storage,read> addend:array<V,65536>;
@group(0) @binding(2) var<storage,read> g:array<V,64>;
@group(0) @binding(3) var<storage,read_write> dst:array<V,65536>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=65536u{return;}
dst[i]=V(vec4f(src[i])+vec4f(addend[i])*vec4f(g[i%64u]));
}