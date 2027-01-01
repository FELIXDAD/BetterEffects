alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,401408>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,401408>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=401408u{return;}

 let col=i/1568u;
 let a=(i%1568u)*256u+col/4u;
 let j=col%4u;
 dst[i]=V(src[a][j],src[a+64u][j],src[a+128u][j],src[a+192u][j]);
}