alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> rgb:array<u32,262144>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,196608>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=196608u{return;}

let t=i/192u;let start=(t/32u)*8192u+t%32u*16u;
var x=vec4f(0.0);
for(var j=0u;j<4u;j++){let off=i%192u*4u+j;let p=off/3u;let c=off%3u;
 let v=rgb[start+p/16u*512u+p%16u];let f=f32((v>>(c*8u))&255u)/255.0;
 x[j]=(f-vec3f(.485,.456,.406)[c])/vec3f(.229,.224,.225)[c];}
dst[i]=V(x);
}