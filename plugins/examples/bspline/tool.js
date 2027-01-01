// Uniform cubic B-spline, periodic when closed. Repeat the two end
// controls twice for an open curve that interpolates its endpoints.
// At a knot the Bezier handle offset is one third of the derivative.
function bezier(points, closed) {
    const n = points.length;
    const at = i => points[closed ? (i + n) % n : Math.max(0, Math.min(n - 1, i))];
    const path = {vertices: [], in_tangents: [], out_tangents: [], closed};
    for (let i = closed || n === 1 ? 0 : -1; i < (closed || n === 1 ? n : n + 1); ++i) {
        const a = at(i - 1), b = at(i), c = at(i + 1);
        path.vertices.push([(a[0] + 4*b[0] + c[0])/6, (a[1] + 4*b[1] + c[1])/6]);
        const x = (c[0]-a[0])/6, y = (c[1]-a[1])/6;
        path.in_tangents.push([-x, -y]);
        path.out_tangents.push([x, y]);
    }
    return path;
}

// The only transient state is the handle grabbed by this pointer.
// On every event the host supplies the committed points, including undo.
let grabbed, dragged;
export function onEvent(e) {
    if (e.type === "cancel") {
        grabbed = undefined;
        return {};
    }
    // A path changed by another editor no longer has matching controls.
    // In that case move the actual Bezier vertices and keep their handles.
    const plain = e.path && !e.controls;
    const points = plain ? e.path.vertices : e.controls || [];
    const hit = e.hit === undefined ? -1 : Number(e.hit);
    const closed = e.path?.closed || false;
    const closing = !plain && !closed && hit === 0 && points.length >= 3;
    if (e.type === "down") {
        grabbed = hit;
        dragged = false;
    }
    if (e.type === "drag") dragged = true;
    const reply = {cursor: hit >= 0 ? "move" : plain || closed ? "default" : "add"};
    if (e.type === "drag" || e.type === "up") {
        if (e.type === "up" && closing && grabbed === 0 && !dragged) {
            reply.path = bezier(points, true);
            reply.controls = points;
        } else if (grabbed >= 0 || (!closed && !plain && grabbed === -1)) {
            if (grabbed < 0) points.push(e.point);
            else points[grabbed] = e.point;
            reply.path = plain ? e.path : bezier(points, closed);
            if (!plain) reply.controls = points;
        }
    }
    if (e.type === "up" || e.type === "doubleClick") grabbed = undefined;
    reply.draw = points.map((p, i) => ({kind: "circle", id: String(i), points: [p], size: 8}));
    return reply;
}
