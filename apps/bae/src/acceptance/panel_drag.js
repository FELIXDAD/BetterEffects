// Appended only to the installed test copy of the bundled Node Graph.
const seen = {events: [], trusted: false};
const publish = () => bae.store.set("drags", seen, "local");
amount.addEventListener("pointerdown", event => { seen.trusted = event.isTrusted; }, true);
async function observed(phase, steps) {
    if (phase === "begin" && initialSteps) steps = change(1, gain);
    const item = {phase, gain};
    try {
        return await bae.drag(phase, steps);
    } catch (error) {
        item.error = error.code || "unknown";
        throw error;
    } finally {
        seen.events.push(item);
        await publish();
    }
}

(async () => {
    try {
        const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
        for (let i=0; i<200 && (!layer || busy); ++i) await sleep(100);
        if (!layer) throw Error("No layer selected");
        await $("#apply").onclick();
        for (let i=0; i<100 && (!effect || busy); ++i) await sleep(80);
        if (!effect) throw Error("No effect");
        // Wait for this project's shader to be ready, even on a software GPU.
        const {width, height, data} = await bae.frame({effect, maxSide: 128});
        const center = 4 * (Math.floor(height / 2) * width + Math.floor(width / 2));
        if (data[center + 1] < 200) throw Error("Invert shader not ready");
        if (invert) await $("#invert").onclick();
        for (let i=0; i<100 && (amount.disabled || invert || busy); ++i) await sleep(80);
        if (amount.disabled || gain !== 1 || invert) throw Error("Unexpected initial values");
        amount.scrollIntoView({block: "center"});
        // A thin marker just above the track is visible in the desktop capture.
        // Leave the actual control and all of its pointer handling intact.
        const marker = document.createElement("div");
        marker.style.cssText = "position:fixed;pointer-events:none;background:#ff00ff;height:4px;z-index:999";
        document.body.appendChild(marker);
        function place() {
            const r = amount.getBoundingClientRect();
            marker.style.left = r.left + "px";
            marker.style.width = r.width + "px";
            marker.style.top = r.top + r.height / 2 - 13 + "px";
        }
        place();
        window.addEventListener("resize", place);
        seen.ready = true;
    } catch (error) {
        seen.error = String(error);
    }
    await publish();
})();
