// Run with node --test tools/market/panel-api.test.mjs. This exercises the
// actual injected bridge and example pages. Rust tests check host admission.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import test from "node:test";
import vm from "node:vm";

function page() {
    const calls = [], handlers = new Map(), elements = new Map();
    function element(id) {
        if (!elements.has(id)) elements.set(id, {
            style: {setProperty() {}}, dataset: {}, classList: {toggle() {}},
            getBoundingClientRect: () => ({left: 80, top: 20, width: 400, height: 140}),
            setPointerCapture() {}, setAttribute() {}
        });
        return elements.get(id);
    }
    const document = {body: element("body"), querySelector: element,
        querySelectorAll: type => type === "button" ? [element("x"), element("y")] : []};
    const context = {
        document, innerWidth: 800, innerHeight: 400, location: {protocol: "bae-panel:", host: "test"},
        TextEncoder, TextDecoder, Uint8ClampedArray, ArrayBuffer, DataView, console,
        ImageData: class { constructor(data, width, height) { Object.assign(this, {data, width, height}); } },
        ResizeObserver: class { observe() {} disconnect() {} },
        addEventListener(name, callback) {
            if (!handlers.has(name)) handlers.set(name, new Set());
            handlers.get(name).add(callback);
        },
        removeEventListener: (name, callback) => handlers.get(name)?.delete(callback),
        requestAnimationFrame: callback => setImmediate(callback),
        async fetch(url, {body}) {
            const call = url.endsWith("/__save") ? {op: "save", body} : JSON.parse(body);
            calls.push(call);
            const bytes = await context.respond(call);
            const binary = bytes instanceof ArrayBuffer;
            return {ok: true, headers: {get: () => binary ? "application/octet-stream" : "application/json"},
                json: () => bytes, arrayBuffer: () => bytes};
        },
        respond: () => ({result: null})
    };
    context.window = context;
    vm.createContext(context);
    const load = path => vm.runInContext(readFileSync(new URL("../../" + path, import.meta.url), "utf8"), context);
    load("apps/bae/src/shell/cep_views/bridge.js");
    const fire = (name, detail, target) => handlers.get(name)?.forEach(listener => listener({detail, target, pointerId: 7}));
    return {element, calls, context, bae: context.bae, load, fire};
}

test("focus on the gain slider returns undo to the host without taking text undo", () => {
    const {fire, calls} = page();
    for (const type of ["text", "range", "number"])
        fire("focusin", null, {type, matches: () => true});
    fire("focusout");
    assert.deepEqual(calls, [true, false, true, false]);
});

test("binary files and frames, errors and a bounded request", async () => {
    const {bae, context, calls} = page();
    assert.equal(bae.SECOND, 705600000);
    context.respond = call => {
        if (call.op === "open") return new Uint8Array([1,0,0,0,97,0,255]).buffer;
        if (call.op === "frame") return new Uint8Array([1,0,0,0,1,0,0,0,16,32,64,128]).buffer;
        if (call.op === "defineEffect") return {error: "No port", code: "shader", line: 2, column: 8};
        return {result: null};
    };
    const file = await bae.openFile();
    assert.equal(file.name, "a");
    await bae.saveFile(file.name, new Uint8Array([5,0,255,1]).subarray(1,3));
    assert.deepEqual([...calls[1].body], [1,0,0,0,97,0,255]);
    const image = await bae.frame({transparent: true});
    assert.equal(image.width, 1);
    assert.deepEqual([...image.data], [16,32,64,128]);
    await assert.rejects(bae.defineEffect({}), {code: "shader", line: 2, column: 8});
    await assert.rejects(bae.store.set("key", "值".repeat(400000)), {code: "limit"});
    assert.equal(calls.length, 4);
});

test("listeners detach, drag stays ordered and preview coordinates are fractional", async () => {
    const {bae, calls, element, fire} = page();
    const seen = [];
    const stop = bae.on("selectionChanged", detail => seen.push(detail));
    fire("selectionChanged", 1);
    stop();
    stop();
    fire("selectionChanged", 2);
    assert.deepEqual(seen, [1]);
    assert.deepEqual(calls.map(c => c.enabled), [true, false]);
    await Promise.all([bae.drag("begin"), bae.drag("update", []), bae.drag("end")]);
    assert.deepEqual(calls.slice(2).map(c => c.phase), ["begin","update","end"]);
    await bae.preview(element("image"), {layer: "/a"}, [element("menu")]);
    assert.deepEqual(calls.at(-1).geometry, {area: [.1,.05,.5,.35], over: [[.1,.05,.5,.35]]});
    await bae.preview(null);
    assert.equal(calls.at(-1).spec, null);
});

test("alignment preserves depth and uses each layer's key time", async () => {
    const {element, context, load, calls, fire} = page();
    context.respond = ({name, params}) => {
        if (name === "selection.get") return {result: {layers: ["/a","/b","/c"], time: context.bae.SECOND}};
        if (name === "properties.get") {
            return {result: params.items.map(({path}) => {
                const x = {"/a": 42,"/b": 10,"/c": 5}[path];
                return {key_time: x, value: {type: "vec3", value: [x, 17, -100]}};
            })};
        }
        return {result: null};
    };
    load("plugins/examples/panel-align/align.js");
    fire("selectionChanged", {layers: ["/a","/b","/c"]});
    await element("x").onclick();
    assert.equal(calls.filter(c => c.name === "properties.get").length, 1);
    const edits = calls.filter(c => c.op === "run");
    assert.equal(edits.length, 1);
    assert.deepEqual(edits[0].steps.map(s => [s.params.time, ...s.params.value.value]),
        [[10,42,17,-100],[5,42,17,-100]]);
});

test("sample controls follow the panel language and Stagger still works on API 1.1", async () => {
    for (const [file, selector, en, zh] of [
        ["panel-align/align", "x", "Align X", "对齐 X"],
        ["node-graph/graph", "#apply", "Apply graph", "应用节点图"],
        ["stagger/stagger", "#move", "Stagger by 0.1 s", "依次错开 0.1 秒"]
    ]) {
        const {element, context, load, fire} = page();
        context.navigator = {language: "en"};
        load("plugins/examples/" + file + ".js");
        for (const [language, label] of [["zh-CN", zh], ["en", en]]) {
            fire("appearanceChanged", {language, colors: {}});
            assert.equal(element(selector).textContent, label);
        }
    }

    const {element, context} = page();
    const source = readFileSync(new URL("../../plugins/examples/stagger/stagger.js", import.meta.url), "utf8");
    let edits;
    vm.runInNewContext(source, {
        document: context.document,
        navigator: {language: "zh-CN"},
        bae: {
            on(name) { assert.equal(name, "projectChanged"); },
            query: async () => ({layers: ["/a", "/b", "/c"]}),
            run(steps) { edits = steps; }
        }
    });
    assert.equal(element("#move").textContent, "依次错开 0.1 秒");
    await element("#move").onclick();
    assert.deepEqual(Array.from(edits, s => s.params.delta), [context.bae.SECOND / 10, context.bae.SECOND / 5]);
});

test("the native range thumb keeps pointer motion and the page sees an outside release", async () => {
    const {element, context, load, calls, fire} = page();
    context.respond = ({name, op}) => {
        if (name === "selection.get") return {result: {layers: ["/a"], time: 0}};
        if (op === "store") return {result: {value: {name: "fx", match: "test"}}};
        if (name === "prim.get") return {result: {attributes: {match_name: {value: {value: "test"}}}}};
        if (name === "property.get") return {result: {key_time: 0, value: {value: 1}}};
        return {result: null};
    };
    load("plugins/examples/node-graph/graph.js");
    fire("selectionChanged", {});
    await new Promise(resolve => setImmediate(resolve));
    const input = element("#amount");
    input.setPointerCapture = () => assert.fail("WebKit stops dragging its native thumb");
    input.onpointerdown({pointerId: 7});
    input.value = 0.6;
    input.oninput();
    fire("pointerup", null, element("body"));
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(calls.filter(c => c.op === "drag").map(c => c.phase), ["begin", "update", "end"]);
});

test("node graph saves a relative connection, restores it, and selects input ports", async () => {
    const {element, context, load, calls, fire} = page();
    let graph;
    context.respond = ({op, name, action, value, params}) => {
        if (name === "selection.get") return {result: {layers: ["/a"], time: 0}};
        if (name === "prim.get") return {result: {attributes: {match_name: {value: {value: "test"}}}}};
        if (name === "property.get")
            return {result: {key_time: 0, value: {value: params.attr === "param:0001" ? 1.15 : 0}}};
        if (op === "defineEffect") return {result: "test"};
        if (op === "run") return {result: [{effects: ["/a/effects/fx"]}]};
        if (op === "store" && action === "set") graph = value;
        if (op === "store") return {result: {value: graph}};
        return {result: null};
    };
    load("plugins/examples/node-graph/graph.js");
    fire("selectionChanged", {});
    await new Promise(resolve => setImmediate(resolve));
    await element("#apply").onclick();
    assert.deepEqual(graph, {name: "fx", match: "test"});
    assert.equal(calls.at(-1).spec.effect, "/a/effects/fx");
    assert.equal(element("output").textContent, "1.15");
    element("#gain").onclick();
    assert.equal(calls.at(-1).spec.before, true);
    assert.match(calls.at(-1).spec.wgsl, /1\.15000/);
});
