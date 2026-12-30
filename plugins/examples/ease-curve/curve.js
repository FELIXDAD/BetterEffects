const canvas = document.querySelector("canvas"), ctx = canvas.getContext("2d");
const apply = document.querySelector("button"), note = document.querySelector("output");
const label = (en, zh) => navigator.language.startsWith("zh") ? zh : en;
const hint = label("Select adjacent keys on one property", "请在同一属性上选择相邻的关键帧");
apply.textContent = label("Apply curve", "应用曲线");
note.textContent = hint;
let curve = [.35, 0, .65, 1.25], drag = -1, low, high;
const inputs = ["x1", "y1", "x2", "y2"].map((name, i) => {
    const field = document.createElement("label"), input = document.createElement("input");
    field.append(name, input);
    document.querySelector("section").append(field);
    Object.assign(input, {type:"number", min:i % 2 ? -10 : 0, max:i % 2 ? 10 : 1, step:"any"});
    input.onchange = () => {
        if (input.value && input.validity.valid) curve[i] = input.valueAsNumber;
        save();
    };
    return input;
});
function draw() {
    if (drag < 0) {
        low = Math.min(-.4, curve[1], curve[3]);
        high = Math.max(1.4, curve[1], curve[3]);
    }
    const w = canvas.width = canvas.clientWidth * devicePixelRatio;
    const h = canvas.height = canvas.clientHeight * devicePixelRatio;
    ctx.scale(w / 300, h / 200);
    inputs.forEach((v, i) => v.value = curve[i]);
    const point = (x, y) => [14 + 272*x, 12 + 176*(high-y)/(high-low)];
    const a = point(0,0), b = point(1,1), p = point(...curve), q = point(...curve.slice(2));
    ctx.strokeStyle = "#505050";
    ctx.strokeRect(a[0], b[1], 272, a[1] - b[1]);
    ctx.beginPath(); ctx.moveTo(...a); ctx.lineTo(...p); ctx.moveTo(...b); ctx.lineTo(...q);
    ctx.strokeStyle = "#abb7c5"; ctx.stroke();
    ctx.beginPath(); ctx.moveTo(...a); ctx.bezierCurveTo(...p, ...q, ...b);
    ctx.strokeStyle = "#82caff"; ctx.lineWidth = 2; ctx.stroke();
    for (const handle of [p, q]) {
        ctx.beginPath(); ctx.arc(...handle, 6, 0, 2*Math.PI); ctx.fillStyle = "#ffd196"; ctx.fill();
    }
    return [p,q];
}
function save() {
    draw();
    bae.storage.set(curve).catch(e => note.textContent = e.message);
}
const xy = e => [300*e.offsetX/canvas.clientWidth, 200*e.offsetY/canvas.clientHeight];
canvas.onpointerdown = e => {
    const [x,y] = xy(e);
    const [p,q] = draw().map(([u,v]) => Math.hypot(x-u, y-v));
    drag = p < q ? 0 : 2;
    canvas.setPointerCapture(e.pointerId);
};
canvas.onpointermove = e => {
    if (!canvas.hasPointerCapture(e.pointerId)) return;
    const [x,y] = xy(e);
    const limit = (v, i) => Math.min(+inputs[i].max, Math.max(+inputs[i].min, Math.round(v*100)/100));
    curve[drag] = limit((x-14)/272, drag);
    curve[drag+1] = limit(high-(y-12)*(high-low)/176, drag+1);
    draw();
};
canvas.onlostpointercapture = () => { drag = -1; save(); };
apply.onclick = async () => {
    try {
        const {keyframes} = await bae.query("selection.get");
        if (keyframes.length < 2) throw Error(hint);
        const keys = keyframes.map(({prim:path, attr, time}) => ({path, attr, time}));
        await bae.run([{id:"key.ease_curve", params:{keys, curve}}]);
        note.textContent = label("Applied to adjacent keys", "已应用到相邻关键帧");
    } catch (e) { note.textContent = e.message; }
};
bae.storage.get().then(saved => {
    if (Array.isArray(saved) && saved.length === 4 && saved.every((v,i) =>
        Number.isFinite(v) && v >= +inputs[i].min && v <= +inputs[i].max)) curve = saved;
}).catch(e => note.textContent = e.message).finally(() => {
    new ResizeObserver(draw).observe(canvas);
    apply.disabled = false;
});
