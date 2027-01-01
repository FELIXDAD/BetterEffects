// The corner transform is projective, followed by a local displacement grid.
struct Solution {
    src: vec4i,
    out: vec4i,
    layer: vec4i,
    centre: vec2f,
    crop: vec2f,
    scale: vec2f,
    zoom: f32,
    clip: u32,
    grid: vec2u,
    store: u32,
    compact: u32,
    project: mat3x3f,
}
@group(0) @binding(0) var<uniform> u: Solution;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var<storage, read> shifts: array<i32>;
@group(0) @binding(3) var dst: texture_storage_2d<WORKING_FORMAT, write>;

fn at_cell(i: u32) -> vec2f {
    if u.compact != 0u {
        let v = shifts[i];
        return vec2f(vec2i((v << 16u) >> 16u, v >> 16u));
    }
    return vec2f(vec2i(shifts[i*2u], shifts[i*2u+1u]));
}

fn shift(uv: vec2f) -> vec2f {
    let q = clamp(uv,vec2f(0),vec2f(1))*vec2f(u.grid-vec2u(1));
    let cell = min(vec2u(q),u.grid-vec2u(2));
    let w = q-vec2f(cell);
    let i = cell.y*u.grid.x+cell.x;
    let j = i+u.grid.x;
    return mix(mix(at_cell(i),at_cell(i+1u),w.x),
               mix(at_cell(j),at_cell(j+1u),w.x),w.y) / 256.0;
}

fn local_uv(point: vec2f) -> vec2f {
    let h = u.project * vec3f(point,1);
    return h.xy / h.z;
}

fn pixel(p: vec2i) -> vec4f {
    if any(p<u.src.xy) || any(p>=u.src.zw) {return vec4f(0);}
    return textureLoad(src,p-u.src.xy,0);
}

fn stabilized(p: vec2i) -> vec4f {
    if u.zoom <= 0.0 {return vec4f(0);}
    let extent = vec2f(u.layer.zw-u.layer.xy);
    let rel = (vec2f(p-u.layer.xy)+0.5-extent*0.5) / (u.zoom*u.scale);
    if u.clip!=0u && any(abs(rel)*2.0>=u.crop) {return vec4f(0);}
    let point = rel+u.centre;
    var uv = local_uv(point);
    // Invert the small non-projective part at the recovered source position.
    uv = local_uv(point-shift(uv));
    uv = local_uv(point-shift(uv));
    // The projected quad ends at the outer pixel centres. Coverage at
    // either edge is in sixteenths (measured with an oversized comp).
    let local = uv*(extent-u.scale);
    let edge = min(local,extent-u.scale-local);
    let coverage = ceil(clamp(edge+0.5,vec2f(0),vec2f(1))*16.0)/16.0;
    let source = clamp(vec2f(u.layer.xy)+local+(u.scale-1.0)*0.5,
                       vec2f(u.layer.xy),vec2f(u.layer.zw)-1.0);
    let lo = vec2i(floor(source));
    let f = fract(source);
    return mix(mix(pixel(lo),pixel(lo+vec2i(1,0)),f.x),
               mix(pixel(lo+vec2i(0,1)),pixel(lo+vec2i(1)),f.x),f.y)*coverage.x*coverage.y;
}

@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2i(id.xy)+u.out.xy;
    if all(p<u.out.zw) {
        textureStore(dst,vec2i(id.xy),fx_stored(stabilized(p),u.store));
    }
}
