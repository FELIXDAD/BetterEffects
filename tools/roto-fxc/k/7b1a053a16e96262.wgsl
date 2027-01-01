alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> ptr:array<V,256>;
@group(0) @binding(1) var<storage,read> sel:array<V,1>;
@group(0) @binding(2) var<storage,read> absent:array<V,64>;
@group(0) @binding(3) var<storage,read> info:array<u32,40>;
@group(0) @binding(4) var<storage,read_write> bank:array<V,559232>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=64u{return;}
bank[info[0]*16448u+16384u+i]=select(absent[i],ptr[i],sel[0].y>0.0);
}