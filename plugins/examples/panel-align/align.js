// Align position coordinates in each layer's parent space. Keep the
// other axes intact. Animated positions get a key at their own layer time.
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
        const read = path => bae.query("property.get", {path, attr, time});
        const first = await read(layers[0]);
        const steps = [];
        for (const path of layers.slice(1)) {
            const {key_time, value} = await read(path);
            value.value[axis] = first.value.value[axis];
            steps.push({id: "attr.set_at", params: {path, attr, time: key_time, value}});
        }
        await bae.run(steps);
    } catch (error) {
        message.textContent = error.message;
    }
});
