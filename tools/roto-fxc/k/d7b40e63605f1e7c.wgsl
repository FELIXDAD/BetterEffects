alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> iou:array<V,8>;
@group(0) @binding(1) var<storage,read> score:array<V,8>;
@group(0) @binding(2) var<storage,read> info:array<u32,40>;
@group(0) @binding(3) var<storage,read_write> dst:array<V,1>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=1u{return;}

 let a=vec4f(iou[1]);var j=1u;if a.z>a[j]{j=2u;}if a.w>a[j]{j=3u;}
 if info[2]!=0u{j=0u;}
 dst[0]=V(vec4f(f32(j),f32(score[0].x),0.0,0.0));
}