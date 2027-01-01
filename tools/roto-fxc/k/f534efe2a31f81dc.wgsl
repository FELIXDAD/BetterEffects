alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,512>;
@group(0) @binding(1) var<storage,read> sel:array<V,1>;
@group(0) @binding(2) var<storage,read_write> dst:array<V,256>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=256u{return;}
dst[i]=src[(2u+u32(sel[0].x))*64u+i%64u];
}