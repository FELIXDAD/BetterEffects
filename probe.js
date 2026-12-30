const test = async () => {
    const mode = document.title;
    const state = {mode, rtc: [typeof RTCPeerConnection, typeof webkitRTCPeerConnection], blocked: []};
    const log = () => document.querySelector("pre").textContent = JSON.stringify(state, null, 2);
    log();
    addEventListener("securitypolicyviolation", event => state.blocked.push(event.effectiveDirective));
    const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
    const report = async () => {
        log();
        await fetch("/__probe", {method:"POST",body:JSON.stringify(state)});
    };
    try {
        try {
            state.comps = (await bae.query("comp.list")).length;
            state.layers = (await bae.query("selection.get")).layers.length;
        } catch(e) {state.query = e.message;}
        const step = {id:"comp.create",params:{}};
        const stop = bae.on("projectChanged", e => {state.change=e;log();});
        try {
            await bae.run([step,step]);
            state.after = (await bae.query("comp.list")).length;
        } catch(e) {state.run=e.message;}
        if (mode !== "private") {
            const work = [];
            for (const port of [39147,39148]) {
                const start = "http://127.0.0.1:" + port + "/" + mode + "/";
                work.push(fetch(start + "fetch").catch(() => {}));
                const img = document.createElement("img");
                img.src = start+"image";
                document.body.append(img);
                if (mode !== "base") {
                    const frame = document.createElement("iframe");
                    frame.src = start+"frame";
                    document.body.append(frame);
                }
            }
            await Promise.race([Promise.all(work),pause(2500)]);
        }
        await pause(1100);
        stop();
        state.done = true;
        await report();
        if (mode !== "base") {
            window.open("http://127.0.0.1:39148/" + mode + "/popup");
            location.href = "http://127.0.0.1:39148/" + mode + "/jump";
        }
    } catch (e) {state.failure = String(e); await report();}
};
test();
