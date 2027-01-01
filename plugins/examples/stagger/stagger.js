const move = document.querySelector("#move");
const statusLine = document.querySelector("output");
let zh;
function setLanguage(language) {
    zh = language.startsWith("zh");
    move.textContent = zh ? "依次错开 0.1 秒" : "Stagger by 0.1 s";
    statusLine.textContent = "";
}
setLanguage(navigator.language);
// API 1.1 hosts only have the browser language and projectChanged.
if (typeof bae.appearance === "function") {
    bae.on("appearanceChanged", ({language}) => setLanguage(language));
}
bae.on("projectChanged", () => statusLine.textContent = zh ? "工程已更改" : "Project changed");
move.onclick = async () => {
    try {
        const {layers} = await bae.query("selection.get");
        if (layers.length < 2) throw Error(zh ? "请至少选两层" : "Select two or more layers");
        await bae.run(layers.slice(1).map((layer, i) => ({
            id: "layer.shift_time",
            params: {layers: [layer], delta: (bae.SECOND ?? 705600000) / 10 * (i + 1)}
        })));
    } catch (e) {
        statusLine.textContent = e.message;
    }
};
