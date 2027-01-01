alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,786432>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,786432>;
var<workgroup> local:array<f32,128>;
@compute @workgroup_size(128)
fn main(@builtin(workgroup_id) wg:vec3u,@builtin(local_invocation_index) j:u32){
 let row=wg.x*256u;
 var high=vec4f(-3.4e38);
 for(var i=j;i<256u;i+=128u){ high=max(high,vec4f(src[row+i])); }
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
 for(var i=j;i<256u;i+=128u){total+=exp(vec4f(src[row+i])-peak);}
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
 for(var i=j;i<256u;i+=128u){dst[row+i]=V(exp(vec4f(src[row+i])-peak)*scale);}
}