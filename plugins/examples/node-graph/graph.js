// An optional invert node after a gain. Only the graph's connection to
// the layer is private. Both controls are ordinary animatable parameters.
const $ = selector => document.querySelector(selector);
const amount = $("#amount");
const words = {
    input: ["Input", "输入"], gain: ["Gain", "增益"], invert: ["Invert", "反相"],
    output: ["Output", "输出"], sample: ["Sample center", "取中心色"],
    add: ["Apply graph", "应用节点图"], update: ["Refresh shader", "更新着色器"],
    hint: ["Pick a layer to start.", "请先选择图层。"],
    help: ["Click Invert to bypass it. Click a port to inspect its image.", "点反相切换旁路，点其他节点查看画面。"]
};
let language = 0;
const text = key => words[key][language];
let layer, effect, keyTime, busy = false, dragging = false, round = 0;
let gain = 1, invert = true, port = "output";
const attr = id => id === 1 ? "param:0001" : "param:0002";
const definition = {
    id: "nodes", name: "Node Graph",
    param: [
        {id: 1, key: "gain", type: "float", name: "Gain", range: [0, 2], default: 1},
        {id: 2, key: "invert", type: "float", name: "Invert", range: [0, 1], default: 1}
    ],
    wgsl: "fn pixel(c: vec4<f32>, p: BaePixel) -> vec4<f32> {" +
        " let rgb = c.rgb * params.gain;" +
        " return vec4<f32>(mix(rgb, vec3<f32>(c.a) - rgb, params.invert), c.a); }"
};

function draw() {
    document.querySelectorAll("[data-label]").forEach(node => node.textContent = text(node.dataset.label));
    $("#apply").textContent = text(effect ? "update" : "add");
    $("#invert").classList.toggle("bypass", !invert);
    document.querySelectorAll("button").forEach(button => button.disabled = busy || !layer);
    for (const id of ["input", "gain", "output"])
        $("#" + id).setAttribute("aria-pressed", String(id === port));
    $("#invert").disabled = busy || !effect;
    amount.disabled = busy || !effect;
    amount.value = gain;
    $("output").textContent = gain.toFixed(2);
    $("p").textContent = text(layer ? "help" : "hint");
}
function report(error) {
    if (error.code !== "cancelled") $("p").textContent = error.message;
}
function target() {
    const spec = effect ? {effect, before: port !== "output"} : {layer};
    if (port === "gain")
        spec.wgsl = "fn pixel(c: vec4<f32>, p: BaePixel) -> vec4<f32> { return vec4<f32>(c.rgb * " +
            gain.toFixed(5) + ", c.a); }";
    return spec;
}
async function show() {
    draw();
    if (layer) await bae.preview($("#picture"), target());
    else await bae.preview(null);
}
function change(id, value) {
    return [{id: "attr.set_at", params: {path: effect, attr: attr(id), time: keyTime,
        value: {type: "float", value}}}];
}
async function load() {
    if (busy || dragging) return;
    const token = ++round;
    const {layers, time} = await bae.query("selection.get");
    const path = layers[0];
    const link = path && await bae.store.get("graph", path);
    let node, values;
    if (link?.name && !link.name.includes("/")) {
        const candidate = path + "/effects/" + link.name;
        try {
            const prim = await bae.query("prim.get", {path: candidate});
            if (prim.attributes.match_name.value.value === link.match) {
                values = await Promise.all([1, 2].map(id =>
                    bae.query("property.get", {path: candidate, attr: attr(id), time})));
                node = candidate;
            }
        } catch { /* The effect may have been removed from the layer. */ }
    }
    if (token !== round || dragging || busy) return;
    layer = path;
    effect = node;
    gain = values?.[0].value.value ?? 1;
    invert = (values?.[1].value.value ?? 1) >= 0.5;
    keyTime = values?.[0].key_time;
    await show();
}
async function edit(task) {
    ++round;
    busy = true;
    draw();
    try { await task(); }
    finally { busy = false; await load(); }
}
$("#apply").onclick = () => edit(async () => {
    const match = await bae.defineEffect(definition);
    if (!effect) {
        const [result] = await bae.run([{id: "effect.apply", params: {layers: [layer], match_name: match}}]);
        const name = result.effects[0].split("/").pop();
        await bae.store.set("graph", {name, match}, layer);
    }
}).catch(report);
$("#invert").onclick = () => edit(() => bae.run(change(2, invert ? 0 : 1))).catch(report);
for (const id of ["input", "gain", "output"]) $("#" + id).onclick = () => {
    port = id;
    show().catch(report);
};
$("#sample").onclick = async () => {
    try {
        const {width, height, data} = await bae.frame({...target(), maxSide: 128});
        const start = 4 * (Math.floor(height / 2) * width + Math.floor(width / 2));
        const rgb = data.slice(start, start + 3).join(", ");
        $("#swatch").style.background = "rgb(" + rgb + ")";
        $("p").textContent = "RGB " + rgb;
    } catch (error) { report(error); }
};
let dragPointer;
amount.onpointerdown = event => {
    if (!effect || dragging) return;
    // Explicit capture on the input prevents WebKit's native thumb from moving.
    dragPointer = event.pointerId;
    dragging = true;
    bae.drag("begin").catch(error => { dragging = false; report(error); });
};
amount.oninput = () => {
    gain = Number(amount.value);
    $("output").textContent = gain.toFixed(2);
    if (dragging) bae.drag("update", change(1, gain)).catch(report);
};
async function finish(commit) {
    if (!dragging) return;
    dragging = false;
    await edit(() => bae.drag(commit ? "end" : "cancel", commit ? change(1, gain) : undefined));
}
addEventListener("pointerup", event => {
    if (event.pointerId === dragPointer) finish(true).catch(report);
});
addEventListener("pointercancel", event => {
    if (event.pointerId === dragPointer) finish(false).catch(report);
});
addEventListener("keydown", event => {
    if (event.key === "Escape") finish(false).catch(report);
});
amount.onchange = () => {
    if (!dragging && !busy) edit(() => bae.run(change(1, gain))).catch(report);
};
bae.on("appearanceChanged", ({language: tag, colors}) => {
    language = Number(tag.startsWith("zh"));
    const style = document.body.style;
    style.background = colors.background;
    style.color = colors.text;
    style.setProperty("--field", colors.field);
    style.setProperty("--accent", colors.accent);
    draw();
});
let queued = false;
function refresh() {
    if (queued || busy || dragging) return;
    queued = true;
    requestAnimationFrame(() => { queued = false; load().catch(report); });
}
bae.on("selectionChanged", refresh);
bae.on("projectChanged", refresh);
bae.on("timeChanged", ({playing}) => { if (!playing) refresh(); });
draw();
