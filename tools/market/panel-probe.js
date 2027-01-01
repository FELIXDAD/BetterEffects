// Append to an isolated copy of the node graph sample on a CI desktop.
// No input events, system picker, remote content, or production profile.
(async () => {
    const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
    const evidence = {events: {}};
    const save = phase => bae.store.set("probe", {...evidence, phase}, "local");
    const check = (ok, why) => { if (!ok) throw Error(why); };
    const pixel = async spec => {
        const start = performance.now();
        const {width: w, height: h, data} = await bae.frame({...spec, maxSide: 512});
        const i = ((h >> 1) * w + (w >> 1)) * 4;
        return {w, h, rgba: [...data.slice(i, i + 4)], ms: performance.now() - start};
    };
    try {
        await save("opened");
        const events = ["projectChanged", "selectionChanged", "appearanceChanged", "timeChanged"];
        for (const name of events)
            bae.on(name, () => { evidence.events[name] = (evidence.events[name] || 0) + 1; });
        for (let i = 0; i < 160 && (!layer || !events.every(name => evidence.events[name])); ++i)
            await sleep(100);
        check(layer && !$("#apply").disabled, "selection unavailable: " + $("p").textContent);
        check(events.every(name => evidence.events[name]), "missing initial state");
        const look = await bae.appearance();
        evidence.appearance = look;
        for (const key of ["surface", "border", "textDim", "hover", "selected", "warning", "error"])
            check(/^#[a-f0-9]{6}$/i.test(look.colors[key]), "missing color " + key);
        check(look.radius >= 0 && look.fontSize > 0 && look.density > 0, "missing metrics");
        const {comp, time} = await bae.query("selection.get");
        const {width, height} = await bae.query("comp.get", {comp});
        check(width === 3840 && height === 2160, "expected 4K viewer");
        await sleep(6500);
        await save("input");
        await sleep(2000);
        await $("#apply").onclick();
        const link = await bae.store.get("graph", layer);
        check(link && effect && effect.endsWith("/" + link.name),
            "effect was not restored by the example: " + $("p").textContent);
        evidence.link = link;
        const items = [1, 2].map(n => ({path: effect, attr: attr(n), time}));
        const read = () => bae.query("properties.get", {items});
        check((await read()).every(p => p.value.value === 1), "wrong initial controls");
        await bae.drag("begin");
        await bae.drag("update", change(1, 0.3));
        await bae.drag("update", change(1, 0.5));
        await bae.drag("end", change(1, 0.75));
        check((await read())[0].value.value === 0.75, "drag not committed");
        await bae.drag("begin");
        await bae.drag("update", change(1, 0.2));
        await bae.drag("cancel");
        check((await read())[0].value.value === 0.75, "cancel did not restore the value");
        await bae.run(change(1, 1));
        await sleep(6500);
        await save("output");
        await sleep(2000);
        evidence.before = await pixel({effect, before: true});
        evidence.after = await pixel({effect});
        const {before, after} = evidence;
        check(before.w <= 512 && before.h > 0 && before.rgba[0] > 240 &&
            before.rgba[1] < 15 && before.rgba[2] < 15, "expected red before graph");
        check(after.rgba[0] < 15 && after.rgba[1] > 240 && after.rgba[2] > 240,
            "expected cyan after graph");
        await $("#sample").onclick();
        await save("sample");
        await sleep(2000);
        // Keep the sample from requesting a fresh preview on seek/pause.
        busy = true;
        const picture = $("#picture");
        for (const enabled of [false, true]) {
            await bae.seek(0);
            await bae.preview(enabled ? picture : null, {comp, maxSide: 512});
            await sleep(6500);
            await save(enabled ? "on" : "off");
            await sleep(1800);
            const ticks = evidence.events.timeChanged;
            await bae.play();
            await sleep(50000);
            await bae.pause();
            await sleep(500);
            evidence[enabled ? "playingOn" : "playingOff"] = evidence.events.timeChanged - ticks;
        }
        check(evidence.playingOff > 5 && evidence.playingOn > 5, "playhead did not move");
        await save("done");
    } catch (e) {
        evidence.error = String(e.message || e);
        evidence.detail = $("p").textContent;
        await save("failed");
    }
})();
