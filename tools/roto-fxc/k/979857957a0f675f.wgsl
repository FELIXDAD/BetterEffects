alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,84672>;
@group(0) @binding(1) var<storage,read> w:array<V,84672>;
@group(0) @binding(2) var<storage,read_write> dst:array<V,259308>;
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id:vec3u){
let r=id.y*4u;let c=id.x*1u;if r>=196u || c>=49u{return;}
let ia=(id.z*196u+r)*16u;let ib=id.z*3136u+c;let iy=(id.z*196u+r)*49u+c;
var s00=vec4f(0.0);
var s10=vec4f(0.0);
var s20=vec4f(0.0);
var s30=vec4f(0.0);
for(var t=0u;t<16u;t++){
let a0=vec4f(src[ia+0u+t]);
let a1=vec4f(src[ia+16u+t]);
let a2=vec4f(src[ia+32u+t]);
let a3=vec4f(src[ia+48u+t]);
let b00=vec4f(w[ib+t*196u+0u]);
s00=fma(vec4f(a0.x),b00,s00);
s10=fma(vec4f(a1.x),b00,s10);
s20=fma(vec4f(a2.x),b00,s20);
s30=fma(vec4f(a3.x),b00,s30);
let b10=vec4f(w[ib+t*196u+49u]);
s00=fma(vec4f(a0.y),b10,s00);
s10=fma(vec4f(a1.y),b10,s10);
s20=fma(vec4f(a2.y),b10,s20);
s30=fma(vec4f(a3.y),b10,s30);
let b20=vec4f(w[ib+t*196u+98u]);
s00=fma(vec4f(a0.z),b20,s00);
s10=fma(vec4f(a1.z),b20,s10);
s20=fma(vec4f(a2.z),b20,s20);
s30=fma(vec4f(a3.z),b20,s30);
let b30=vec4f(w[ib+t*196u+147u]);
s00=fma(vec4f(a0.w),b30,s00);
s10=fma(vec4f(a1.w),b30,s10);
s20=fma(vec4f(a2.w),b30,s20);
s30=fma(vec4f(a3.w),b30,s30);
}
dst[iy+0u]=V(s00*0.125);
dst[iy+49u]=V(s10*0.125);
dst[iy+98u]=V(s20*0.125);
dst[iy+147u]=V(s30*0.125);
}