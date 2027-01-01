// Run via ae_script with the independently signed AlphaMain bundle.
(function () {
    var dir = new File($.fileName).parent.fsName + "/";
    var file = new File(dir + "unlabeled.b3n");
    var out = new File(dir + "alpha.png");
    if (app.project && (app.project.file || app.project.numItems)) throw Error("Need an empty project");
    if (out.exists || !file.exists || file.length !== 16) throw Error("Need a fresh alpha kit");
    if (!app.project) app.newProject();
    var p = app.project;
    try {
        p.bitsPerChannel = 8;
        var opts = new ImportOptions(file);
        opts.sequence = false;
        var item = p.importFile(opts);
        say([app.version, item.width, item.height, item.duration, item.frameRate].join("\t"));
        var fields = ["hasAlpha", "alphaMode", "premulColor", "invertAlpha"];
        for (var i = 0; i < fields.length; ++i) {
            var key = fields[i];
            try {
                say(key + "\t" + item.mainSource[key]);
            } catch (e) {
                say(key + "\terror\t" + String(e));
            }
        }
        var c = p.items.addComp("Untagged", 65, 33, 1, 3 / 24, 24);
        c.layers.add(item);
        c.saveFrameToPng(0, out);
        for (var j = 0; j < 100 && !out.exists; ++j) $.sleep(50);
        if (!out.exists) throw Error("Missing alpha frame");
        say("alpha.png saved");
    } finally {
        p.close(CloseOptions.DO_NOT_SAVE_CHANGES);
    }
})();
