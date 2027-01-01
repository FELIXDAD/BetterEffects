alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,16384>;
@group(0) @binding(1) var<storage,read> info:array<u32,40>;
@group(0) @binding(2) var<storage,read_write> bank:array<V,559232>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=16384u{return;}

 let bits=bitcast<vec4u>(vec4f(src[i]));
 let rounded=(bits+vec4u(32767u)+((bits>>vec4u(16u))&vec4u(1u)))&vec4u(0xffff0000u);
 bank[info[0]*16448u+i]=V(bitcast<vec4f>(rounded));
}