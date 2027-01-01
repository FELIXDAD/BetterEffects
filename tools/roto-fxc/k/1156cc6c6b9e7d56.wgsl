alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> a:array<V,32>;
@group(0) @binding(1) var<storage,read> b:array<V,32>;
@group(0) @binding(2) var<storage,read> c:array<V,32>;
@group(0) @binding(3) var<storage,read> sel:array<V,1>;
@group(0) @binding(4) var<storage,read> src:array<V,131072>;
@group(0) @binding(5) var<storage,read_write> dst:array<V,4096>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=4096u{return;}

 let idx=u32(sel[0].x);var v=vec4f(0.0);
 if sel[0].y<=0.0{dst[i]=V(-1024.0);return;}
 for(var j=0u;j<8u;j++){let w=vec4f(select(select(a[j],b[j],idx==2u),c[j],idx==3u));
 for(var t=0u;t<4u;t++){v[t]+=dot(w,vec4f(src[(i*4u+t)*8u+j]));}}
 dst[i]=V(v);
}