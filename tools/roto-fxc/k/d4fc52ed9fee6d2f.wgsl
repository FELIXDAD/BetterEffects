alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,1081344>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,1081344>;
@group(0) @binding(2) var<storage,read> param:array<u32,40>;
var<workgroup> local:array<f32,128>;
@compute @workgroup_size(128)
fn main(@builtin(workgroup_id) wg:vec3u,@builtin(local_invocation_index) j:u32){
 let row=wg.x*1056u;
 var high=vec4f(-3.4e38);
 for(var i=j;i<1056u;i+=128u){ high=max(high,select(vec4f(-1e20),vec4f(src[row+i]),i<param[1]*256u+param[3])); }
 let v=max(max(high.x,high.y),max(high.z,high.w));
 local[j] = v;
workgroupBarrier(); if (j<64u) { local[j]=max(local[j],local[j+64u]); }
workgroupBarrier(); if (j<32u) { local[j]=max(local[j],local[j+32u]); }
workgroupBarrier(); if (j<16u) { local[j]=max(local[j],local[j+16u]); }
workgroupBarrier(); if (j<8u) { local[j]=max(local[j],local[j+8u]); }
workgroupBarrier(); if (j<4u) { local[j]=max(local[j],local[j+4u]); }
workgroupBarrier(); if (j<2u) { local[j]=max(local[j],local[j+2u]); }
workgroupBarrier(); if (j<1u) { local[j]=max(local[j],local[j+1u]); }
workgroupBarrier();let peak=local[0];workgroupBarrier();

 var total=vec4f(0.0);
 for(var i=j;i<1056u;i+=128u){total+=exp(select(vec4f(-1e20),vec4f(src[row+i]),i<param[1]*256u+param[3])-peak);}
 let count=dot(total,vec4f(1.0));
 local[j] = count;
workgroupBarrier(); if (j<64u) { local[j]=(local[j]+local[j+64u]); }
workgroupBarrier(); if (j<32u) { local[j]=(local[j]+local[j+32u]); }
workgroupBarrier(); if (j<16u) { local[j]=(local[j]+local[j+16u]); }
workgroupBarrier(); if (j<8u) { local[j]=(local[j]+local[j+8u]); }
workgroupBarrier(); if (j<4u) { local[j]=(local[j]+local[j+4u]); }
workgroupBarrier(); if (j<2u) { local[j]=(local[j]+local[j+2u]); }
workgroupBarrier(); if (j<1u) { local[j]=(local[j]+local[j+1u]); }
workgroupBarrier();let den=local[0];workgroupBarrier();

 let scale=1.0/den;
 for(var i=j;i<1056u;i+=128u){dst[row+i]=V(exp(select(vec4f(-1e20),vec4f(src[row+i]),i<param[1]*256u+param[3])-peak)*scale);}
}