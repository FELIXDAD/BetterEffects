alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<u32,65536>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,4096>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=4096u{return;}

 var value=vec4f(0.0);
 for(var j=0u;j<4u;j++){
 let t=i*4u+j;let x=i32(t%128u)*4;let y=i32(t/128u)*4;var total=0.0;var s=0.0;
 for(var r=-2;r<=5;r++){for(var c=-2;c<=5;c++){
 let xx=x+c;let yy=y+r;
 if xx>=0 && yy>=0 && xx<512 && yy<512{
 let w=(4.0-abs(f32(r)-1.5))*(4.0-abs(f32(c)-1.5));
 let b=(src[u32(yy*128+xx/4)]>>(u32(xx%4)*8u))&255u;
 total+=w;s+=f32(b)*w;}}}
 value[j]=s/total*20.0-10.0;}
 dst[i]=V(value);
}