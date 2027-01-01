alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> seed:array<u32,65536>;
@group(0) @binding(1) var<storage,read> w:array<V,4>;
@group(0) @binding(2) var<storage,read> b:array<V,1>;
@group(0) @binding(3) var<storage,read_write> dst:array<V,4096>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=4096u{return;}

 var v=vec4f(f32(b[0].x));
 for(var j=0u;j<4u;j++){let p=i*4u+j;let o=p/128u*512u+p%128u;
 for(var r=0u;r<4u;r++){let u=seed[o+r*128u];let a=vec4f((vec4u(u)>>vec4u(0,8,16,24))&vec4u(255));
 v[j]+=dot(a,vec4f(w[r]));}}
 dst[i]=V(v);
}