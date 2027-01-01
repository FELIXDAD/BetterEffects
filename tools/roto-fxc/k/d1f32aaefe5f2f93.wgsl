alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,65536>;
@group(0) @binding(1) var<storage,read> w:array<V,2048>;
@group(0) @binding(2) var<storage,read> bias:array<V,32>;
@group(0) @binding(3) var<storage,read_write> dst:array<V,131072>;
fn gelu(v:vec4f)->vec4f{
 let x=abs(v)*0.7071067811865475;
 let t=1.0/(1.0+0.3275911*x);
 let e=(((((1.061405429*t-1.453152027)*t)+1.421413741)*t-0.284496736)*t+0.254829592)*t;
 return 0.5*v*(1.0+sign(v)*(1.0-e*exp(-x*x)));
}
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id:vec3u){
let r=id.y*4u;let c=id.x*2u;if r>=4096u || c>=32u{return;}
let ia=(id.z*4096u+r)*16u;let ib=id.z*2048u+c;let iy=(id.z*4096u+r)*32u+c;
var s00=vec4f(0.0);
var s01=vec4f(0.0);
var s10=vec4f(0.0);
var s11=vec4f(0.0);
var s20=vec4f(0.0);
var s21=vec4f(0.0);
var s30=vec4f(0.0);
var s31=vec4f(0.0);
for(var t=0u;t<16u;t++){
let a0=vec4f(src[ia+0u+t]);
let a1=vec4f(src[ia+16u+t]);
let a2=vec4f(src[ia+32u+t]);
let a3=vec4f(src[ia+48u+t]);
let b00=vec4f(w[ib+t*128u+0u]);
s00=fma(vec4f(a0.x),b00,s00);
s10=fma(vec4f(a1.x),b00,s10);
s20=fma(vec4f(a2.x),b00,s20);
s30=fma(vec4f(a3.x),b00,s30);
let b01=vec4f(w[ib+t*128u+1u]);
s01=fma(vec4f(a0.x),b01,s01);
s11=fma(vec4f(a1.x),b01,s11);
s21=fma(vec4f(a2.x),b01,s21);
s31=fma(vec4f(a3.x),b01,s31);
let b10=vec4f(w[ib+t*128u+32u]);
s00=fma(vec4f(a0.y),b10,s00);
s10=fma(vec4f(a1.y),b10,s10);
s20=fma(vec4f(a2.y),b10,s20);
s30=fma(vec4f(a3.y),b10,s30);
let b11=vec4f(w[ib+t*128u+33u]);
s01=fma(vec4f(a0.y),b11,s01);
s11=fma(vec4f(a1.y),b11,s11);
s21=fma(vec4f(a2.y),b11,s21);
s31=fma(vec4f(a3.y),b11,s31);
let b20=vec4f(w[ib+t*128u+64u]);
s00=fma(vec4f(a0.z),b20,s00);
s10=fma(vec4f(a1.z),b20,s10);
s20=fma(vec4f(a2.z),b20,s20);
s30=fma(vec4f(a3.z),b20,s30);
let b21=vec4f(w[ib+t*128u+65u]);
s01=fma(vec4f(a0.z),b21,s01);
s11=fma(vec4f(a1.z),b21,s11);
s21=fma(vec4f(a2.z),b21,s21);
s31=fma(vec4f(a3.z),b21,s31);
let b30=vec4f(w[ib+t*128u+96u]);
s00=fma(vec4f(a0.w),b30,s00);
s10=fma(vec4f(a1.w),b30,s10);
s20=fma(vec4f(a2.w),b30,s20);
s30=fma(vec4f(a3.w),b30,s30);
let b31=vec4f(w[ib+t*128u+97u]);
s01=fma(vec4f(a0.w),b31,s01);
s11=fma(vec4f(a1.w),b31,s11);
s21=fma(vec4f(a2.w),b31,s21);
s31=fma(vec4f(a3.w),b31,s31);
}
dst[iy+0u]=V(gelu(s00+vec4f(bias[c+0u])));
dst[iy+1u]=V(gelu(s01+vec4f(bias[c+1u])));
dst[iy+32u]=V(gelu(s10+vec4f(bias[c+0u])));
dst[iy+33u]=V(gelu(s11+vec4f(bias[c+1u])));
dst[iy+64u]=V(gelu(s20+vec4f(bias[c+0u])));
dst[iy+65u]=V(gelu(s21+vec4f(bias[c+1u])));
dst[iy+96u]=V(gelu(s30+vec4f(bias[c+0u])));
dst[iy+97u]=V(gelu(s31+vec4f(bias[c+1u])));
}