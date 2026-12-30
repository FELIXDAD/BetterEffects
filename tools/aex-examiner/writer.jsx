// Prepare an isolated project only. Scripts cannot change an output module's
// Format. Never edit templates or render to the default destination here.
(function () {
    var file = new File(new File($.fileName).parent.fsName + "/cells-source.aep");
    if (file.exists) throw Error("Need a fresh folder");
    if (app.project && (app.project.file || app.project.numItems ||
            app.project.renderQueue.numItems)) throw Error("Need an empty project");
    if (!app.project) app.newProject();
    var project = app.project;
    try {
        var comp = project.items.addComp("Cells", 64, 34, 1, 3 / 24, 24);
        var colors = [[1, 0, 0], [0, 0, 1], [0, 1, 0]];
        for (var i = 0; i < colors.length; ++i) {
            var layer = comp.layers.addSolid(colors[i], "Cell " + i, 64, 34, 1);
            layer.inPoint = i / 24;
            layer.outPoint = (i + 1) / 24;
        }
        project.renderQueue.items.add(comp);
        project.save(file);
        return [project.renderQueue.numItems, file.fsName].join("\t");
    } finally {
        project.close(CloseOptions.DO_NOT_SAVE_CHANGES);
    }
})();
