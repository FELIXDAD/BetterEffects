// One local project for the audio and alpha checks. Manually choose the
// output format. Never save a template or render to a default path.
(function () {
    var root = new File($.fileName).parent.fsName;
    var file = new File(root + "/av-source.aep");
    var pulse = new File(root + "/pulse.wav");
    if (file.exists || !pulse.exists) throw Error("Need a fresh AV kit");
    if (app.project && (app.project.file || app.project.numItems ||
            app.project.renderQueue.numItems)) throw Error("Need an empty project");
    if (!app.project) app.newProject();
    var p = app.project;
    try {
        var comp = p.items.addComp("Cells AV", 64, 34, 1, 27 / 24, 24);
        var red = comp.layers.addSolid([1, 0, 0], "Half red", 64, 34, 1);
        red.property("ADBE Transform Group").property("ADBE Opacity").setValue(50);
        comp.layers.add(p.importFile(new ImportOptions(pulse)));
        var item = p.renderQueue.items.add(comp);
        if (!comp.hasAudio || item.numOutputModules !== 1) throw Error("Missing audio or output");
        p.save(file);
        return [comp.hasAudio, comp.duration, file.fsName].join("\t");
    } finally {
        p.close(CloseOptions.DO_NOT_SAVE_CHANGES);
    }
})();
