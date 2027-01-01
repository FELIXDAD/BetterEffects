alias V = vec4<f32>;
@group(0) @binding(0) var<storage,read> bank:array<V,559232>;
@group(0) @binding(1) var<storage,read> param:array<u32,40>;
@group(0) @binding(2) var<storage,read> pe:array<V,16384>;
@group(0) @binding(3) var<storage,read> timepos:array<V,112>;
@group(0) @binding(4) var<storage,read_write> mem:array<V,133120>;
@group(0) @binding(5) var<storage,read_write> pos:array<V,133120>;
@compute @workgroup_size(128) fn main(@builtin(global_invocation_id) id:vec3u){let i=id.x;if i>=133120u{return;}

 if i<131072u{
 let slot=i/16384u;let refidx=param[6u+slot*2u];let dt=param[7u+slot*2u];
 mem[i]=bank[refidx*16448u+i%16384u];pos[i]=pe[i%16384u]+timepos[dt*16u+i%16u];
 }else{
 let ptr=(i-131072u)/64u;
 if ptr<param[3]{mem[i]=bank[param[22u+ptr]*16448u+16384u+i%64u];}else{mem[i]=V(0.0);}
 pos[i]=V(0.0);
 }
}