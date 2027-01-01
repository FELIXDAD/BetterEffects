alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,4096>;
@group(0) @binding(1) var<storage,read> info:array<u32,40>;
@group(0) @binding(2) var<storage,read_write> dst:array<V,65536>;

fn at(p:vec2u)->f32{let j=p.y*128u+p.x;return f32(src[j/4u][j%4u]);}
fn interp(i:u32)->f32{
 let t=(vec2f(f32(i%512u),f32(i/512u))+.5)*vec2f(128.0/512.0,128.0/512.0)-.5;
 let uv=clamp(t,vec2f(0.0),vec2f(127.0));let a=vec2u(uv);let b=min(a+1u,vec2u(127u));let r=fract(uv);
 return mix(mix(at(a),at(vec2u(b.x,a.y)),r.x),mix(at(vec2u(a.x,b.y)),at(b),r.x),r.y);
}

@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){
 let i=id.x;var r=vec4f(0.0);
 for(var j=0u;j<4u;j++){let v=interp(i*4u+j);r[j]=select(1.0/(1.0+exp(-v)),select(0.0,1.0,v>0.0),info[2]!=0u);}
 dst[i]=V(r*20.0-10.0);
}