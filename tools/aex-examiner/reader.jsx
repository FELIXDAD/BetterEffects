// Run once via tools/ae/ae_script --plug-ins <kit>/plug-ins <kit>/reader.jsx.
// The bundle is in the script host's temporary home only.
(function () {
    var dir = new File($.fileName).parent.fsName + "/";
    var order = [0, 2, 1];
    if (app.project && (app.project.file || app.project.numItems)) throw Error("Need an empty project");
    if (!app.project) app.newProject();
    var p = app.project;
    var saved = new File(dir + "reader-roundtrip.aep");
    if (saved.exists) throw Error("Need a fresh project path");
    for (var i = 0; i < order.length; ++i) {
        if (new File(dir + order[i] + ".png").exists) throw Error("Need a fresh kit");
    }
    p.bitsPerChannel = 8;
    var file = new File(dir + "three.b3f");
    say([app.version, file.name, file.exists, file.length].join("\t"));
    if (!file.exists || file.length !== 16) throw Error("Invalid fixture");
    var opts = new ImportOptions(file);
    say("footage\t" + opts.canImportAs(ImportAsType.FOOTAGE));
    opts.sequence = false;
    var item = p.importFile(opts);
    say([app.version, item.width, item.height, item.duration, item.frameRate, item.mainSource.hasAlpha].join("\t"));
    var c = p.items.addComp("Three", 65, 33, 1, 3 / 24, 24);
    c.layers.add(item);
    for (i = 0; i < order.length; ++i) {
        var index = order[i];
        var out = new File(dir + index + ".png");
        c.saveFrameToPng(index / 24, out);
        for (var j = 0; j < 100 && !out.exists; ++j) $.sleep(50);
        if (!out.exists) throw Error("Missing frame " + index);
        say("frame " + index + " saved");
    }
    p.save(saved);
    say("project saved");
    if (!p.close(CloseOptions.DO_NOT_SAVE_CHANGES)) throw Error("Could not close the probe project");
    var reopened = app.open(saved);
    if (!reopened) throw Error("Could not reopen the probe project");
    for (i = 1; i <= reopened.numItems; ++i) {
        var source = reopened.item(i);
        if (source instanceof FootageItem) {
            say(["reopened", source.width, source.height, source.duration, source.frameRate, source.footageMissing].join("\t"));
        }
    }
    reopened.close(CloseOptions.DO_NOT_SAVE_CHANGES);
})();
