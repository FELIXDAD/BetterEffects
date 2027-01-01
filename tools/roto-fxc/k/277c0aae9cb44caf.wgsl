alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> src:array<V,65536>;
@group(0) @binding(1) var<storage,read_write> dst:array<V,65536>;
fn gelu(v:vec4f)->vec4f{
 let x=abs(v)*0.7071067811865475;let t=1.0/(1.0+0.3275911*x);
 let e=(((((1.061405429*t-1.453152027)*t)+1.421413741)*t-0.284496736)*t+0.254829592)*t;
 return 0.5*v*(1.0+sign(v)*(1.0-e*exp(-x*x)));
}

@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){
 let i=id.x;if i<65536u{dst[i]=V(gelu(vec4f(src[i])));}
}