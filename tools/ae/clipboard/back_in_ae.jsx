// Puts the layers BAE wrote (crates/bae-host/tests/to_after_effects.rs) into a comp beside the one they
// came from, and says what is not as it was: for `tools/ae/ae_script`, no window needed.
// BACK = {scene: "<the .aep of in_ae.jsx's comp>", layers: "<BAE's .aep>", repo: "<this repository>", out: "<folder>"}
(function () {
    function comp(name) {
        for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i) instanceof CompItem && app.project.item(i).name === name) return app.project.item(i);
        return null;
    }
    function write(name, text) {
        var f = new File(BACK.out + "/" + name);
        f.encoding = "UTF-8";
        f.open("w");
        f.write(text);
        f.close();
    }
    $.global.BAE_EXPORT_NO_AUTORUN = true;
    $.evalFile(BACK.repo + "/bridges/ae/bae-export.jsx");
    $.evalFile(BACK.repo + "/bridges/ae/bae-layers.jsx");
    $.evalFile(BACK.repo + "/tools/ae/clipboard/tell.jsx");
    app.open(new File(BACK.scene));
    var scene = comp("Scene"), items = app.project.numItems;
    var back = app.project.items.addComp("Back", scene.width, scene.height, 1, scene.duration, scene.frameRate);
    back.layers.addNull().name = "under";
    back.layer("under").selected = true;
    var made = BAE_LAYERS.paste(back, BACK.layers);
    say(made.length + " layers, " + items + " items before, " + app.project.numItems + " after");
    write("scene.json", BAE_TELL(scene));
    write("back.json", BAE_TELL(back));
    back.layer("under").enabled = false;
    // The same layers in the comp they came from: the others are off.
    var names = {}, i;
    for (i = 0; i < made.length; i++) names["$" + made[i].name] = true;
    for (i = 1; i <= scene.numLayers; i++) if (!names["$" + scene.layer(i).name]) scene.layer(i).enabled = false;
    var times = [0, 0.52, 1, 2];
    for (i = 0; i < times.length; i++) {
        scene.saveFrameToPng(times[i], new File(BACK.out + "/scene-" + i + ".png"));
        back.saveFrameToPng(times[i], new File(BACK.out + "/back-" + i + ".png"));
    }
    $.sleep(1500);
})();
