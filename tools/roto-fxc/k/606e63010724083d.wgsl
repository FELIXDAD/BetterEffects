alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,65536>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,196608>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=196608u{return;}
let t=i/3u;let iy=i32((t/256u)*2u)-1;let ix=i32((t%256u)*2u)-1;var v=vec4f(0.0);
 for(var j=0u;j<4u;j++){let ch=i%3u*4u+j;let x=ix+i32(ch%3u);let y=iy+i32(ch/3u);
 if ch<9u && x>=0 && y>=0 && x<512 && y<512{let p=u32(y*512+x);v[j]=f32(src[p/4u][p%4u]);}}
 dst[i]=V(v);
}