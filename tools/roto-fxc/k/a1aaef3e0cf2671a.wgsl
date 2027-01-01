alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,4096>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,4096>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=4096u{return;}
let t=i/1u;let iy=i32((t/64u)*2u)-0;let ix=i32((t%64u)*2u)-0;var v=vec4f(0.0);
 for(var j=0u;j<4u;j++){let ch=i%1u*4u+j;let x=ix+i32(ch%2u);let y=iy+i32(ch/2u);
 if ch<4u && x>=0 && y>=0 && x<128 && y<128{let p=u32(y*128+x);v[j]=f32(src[p/4u][p%4u]);}}
 dst[i]=V(v);
}