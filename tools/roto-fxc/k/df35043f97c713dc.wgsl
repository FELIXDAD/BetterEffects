alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,65536>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,65536>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=65536u{return;}

 let t=i/16u;let c=t%64u;let r=t/64u;
 let p=r/2u*32u+c/2u;let off=(r%2u)*2u+c%2u;
 dst[i]=src[p*64u+off*16u+i%16u];
}