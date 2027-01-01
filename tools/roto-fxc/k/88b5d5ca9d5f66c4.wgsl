alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,65536>;
@group(0) @binding(1) var<storage,read> w:array<V,3136>;
@group(0) @binding(2) var<storage,read> b:array<V,64>;
@group(0) @binding(3) var<storage,read_write> dst:array<V,65536>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=65536u{return;}

 let c=i%64u;let t=i/64u;let r=i32(t/32u);let col=i32(t%32u);
 var v=vec4f(b[c]);
 for(var dy=-3;dy<=3;dy++){for(var dx=-3;dx<=3;dx++){
 let xx=col+dx;let yy=r+dy;
 if xx>=0 && yy>=0 && xx<32 && yy<32{
 let a=vec4f(src[u32(yy*32+xx)*64u+c]);let wt=vec4f(w[u32((dy+3)*7+dx+3)*64u+c]);v=fma(a,wt,v);
 }}}
 dst[i]=V(v);
}