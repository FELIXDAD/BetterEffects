alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,131072>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,131072>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=131072u{return;}

 let t=i/8u;let c=t%128u;let r=t/128u;
 let p=r/2u*64u+c/2u;let off=(r%2u)*2u+c%2u;
 dst[i]=src[p*32u+off*8u+i%8u];
}