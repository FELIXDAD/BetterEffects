// Separate audio probe. Use a fresh kit and the isolated script host.
(function () {
    var dir = new File($.fileName).parent.fsName + "/";
    if (app.project && (app.project.file || app.project.numItems ||
            app.project.renderQueue.numItems)) throw Error("Need an empty project");
    if (!app.project) app.newProject();
    var project = app.project;
    var input = new File(dir + "pulse.b3a");
    var output = new File(dir + "pulse.mov");
    if (!input.exists || input.length !== 16 || output.exists) throw Error("Need a fresh kit");
    try {
        var opts = new ImportOptions(input);
        opts.sequence = false;
        var item = project.importFile(opts);
        say([app.version, item.hasAudio, item.duration, item.frameRate].join("\t"));
        if (!item.hasAudio) throw Error("No sound in source");
        var comp = project.items.addComp("Pulse", 66, 34, 1, 3 / 24, 24);
        comp.layers.add(item);
        var row = project.renderQueue.items.add(comp);
        var module = row.outputModule(1);
        var names = module.templates;
        var lossless = "";
        for (var i = 0; i < names.length; ++i) {
            if (names[i] === "Lossless" || names[i] === "无损") lossless = names[i];
        }
        if (!lossless) throw Error("No built-in lossless template");
        module.applyTemplate(lossless);
        module = row.outputModule(1);
        module.file = output;
        say(module.name + "\t" + module.file.fsName);
        project.renderQueue.render();
        say([row.status, output.exists, output.length].join("\t"));
    } finally {
        project.close(CloseOptions.DO_NOT_SAVE_CHANGES);
    }
})();
