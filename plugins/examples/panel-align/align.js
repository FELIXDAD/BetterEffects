// Align position coordinates in each layer's parent space. Keep the
// other axes intact. Animated positions get a key at their own layer time.
let settings;
bae.settings.on(next => { settings = next; });
const buttons = [...document.querySelectorAll("button")];
const message = document.querySelector("output");
bae.on("appearanceChanged", ({language, colors}) => {
    const zh = language.startsWith("zh");
    const style = document.body.style;
    style.background = colors.background;
    style.color = colors.text;
    style.setProperty("--field", colors.field);
    style.setProperty("--accent", colors.accent);
    document.querySelector("p").textContent = zh ? "以首个选中图层的位置为准" : "Match the first selected position";
    buttons[0].textContent = zh ? "对齐 X" : "Align X";
    buttons[1].textContent = zh ? "对齐 Y" : "Align Y";
});
bae.on("selectionChanged", ({layers}) => {
    message.textContent = "";
    buttons.forEach(button => button.disabled = layers.length < 2);
});
buttons.forEach((button, axis) => button.onclick = async () => {
    message.textContent = "";
    try {
        const {layers, time} = await bae.query("selection.get");
        if (layers.length < 2) return;
        const attr = "transform:position";
        const values = [];
        for (let i = 0; i < layers.length; i += 512) {
            const items = layers.slice(i, i + 512).map(path => ({path, attr, time}));
            values.push(...await bae.query("properties.get", {items}));
        }
        const {offset, round} = settings ?? await bae.settings.get();
        const target = values[0].value.value[axis] + offset;
        const steps = [];
        for (let i = 1; i < layers.length; ++i) {
            const path = layers[i];
            const {key_time, value} = values[i];
            value.value[axis] = round ? Math.round(target) : target;
            steps.push({id: "attr.set_at", params: {path, attr, time: key_time, value}});
        }
        await bae.run(steps);
    } catch (error) {
        message.textContent = error.message;
    }
});
