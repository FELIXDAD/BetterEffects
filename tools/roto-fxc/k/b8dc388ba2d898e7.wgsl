alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> a:array<V,133120>;
@group(0) @binding(1) var<storage,read> b:array<V,133120>;
@group(0) @binding(2) var<storage,read_write> dst:array<V,133120>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=133120u{return;}
dst[i]=a[i]+b[i];
}