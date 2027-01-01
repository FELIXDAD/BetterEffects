alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,49152>;
@group(0) @binding(1) var<storage,read> w:array<V,48>;
@group(0) @binding(2) var<storage,read> b:array<V,48>;
@group(0) @binding(3) var<storage,read_write> dst:array<V,49152>;
var<workgroup> local:array<f32,32>;
@compute @workgroup_size(32)
fn main(@builtin(workgroup_id) wg:vec3u,@builtin(local_invocation_index) j:u32){
  let row=wg.x*48u;
  var sum=0.0;var sq=0.0;
  for(var k=j;k<48u;k+=32u){let v=vec4f(src[row+k]);sum+=dot(v,vec4f(1.0));sq+=dot(v,v);}
  local[j] = sum;
workgroupBarrier(); if (j<16u) { local[j]=(local[j]+local[j+16u]); }
workgroupBarrier(); if (j<8u) { local[j]=(local[j]+local[j+8u]); }
workgroupBarrier(); if (j<4u) { local[j]=(local[j]+local[j+4u]); }
workgroupBarrier(); if (j<2u) { local[j]=(local[j]+local[j+2u]); }
workgroupBarrier(); if (j<1u) { local[j]=(local[j]+local[j+1u]); }
workgroupBarrier();let s=local[0];workgroupBarrier();

  local[j] = sq;
workgroupBarrier(); if (j<16u) { local[j]=(local[j]+local[j+16u]); }
workgroupBarrier(); if (j<8u) { local[j]=(local[j]+local[j+8u]); }
workgroupBarrier(); if (j<4u) { local[j]=(local[j]+local[j+4u]); }
workgroupBarrier(); if (j<2u) { local[j]=(local[j]+local[j+2u]); }
workgroupBarrier(); if (j<1u) { local[j]=(local[j]+local[j+1u]); }
workgroupBarrier();let s2=local[0];workgroupBarrier();

  let mu=s/192.0;
  let inv=inverseSqrt(max(0.0,s2/192.0-mu*mu)+1e-06);
  for(var k=j;k<48u;k+=32u){let v=vec4f(src[row+k]);dst[row+k]=V((v-mu)*inv*vec4f(w[k])+vec4f(b[k]));}
}
