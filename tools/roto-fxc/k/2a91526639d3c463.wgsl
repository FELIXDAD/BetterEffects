alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,532480>;
@group(0) @binding(1) var<storage,read> freq:array<V,65536>;
@group(0) @binding(2) var<storage,read_write> dst:array<V,532480>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=532480u{return;}

 if i>=524288u{dst[i]=src[i];return;}
 let v=vec4f(src[i]);let c=vec4f(freq[i%65536u]);
 dst[i]=V(v*c.xxzz+vec4f(-v.y,v.x,-v.w,v.z)*c.yyww);
}