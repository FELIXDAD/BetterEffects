alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> a:array<V,100352>;
@group(0) @binding(1) var<storage,read> b:array<V,100352>;
@group(0) @binding(2) var<storage,read_write> dst:array<V,100352>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=100352u{return;}
dst[i]=a[i]+b[i];
}