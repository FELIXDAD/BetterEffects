// Run only in the measurement group's empty project, with the probe loaded.
// Leave the viewer open for interactive queries; the log records actual order.
(function () {
    if (!app.project || app.project.numItems !== 0) {
        throw new Error("The renderer probe needs an empty project");
    }
    var folder = File($.fileName).parent;
    var result = new File(folder.fsName + "/scene.tsv");
    if (result.exists || !result.open("w")) {
        throw new Error("Use a fresh directory for this measurement");
    }
    app.beginUndoGroup("BAE Renderer Probe");
    try {
        var items = app.project.items;
        var comp = items.addComp("BAE Scene", 65, 33, 1, 2, 24);
        var child = items.addComp("BAE Child", 65, 33, 1, 2, 24);
        var nested = child.layers.addSolid([1, 0, 0], "Nested", 13, 19, 1);
        nested.threeDLayer = true;
        var back = comp.layers.addSolid([0, 1, 1], "Back", 37, 17, 1);
        back.threeDLayer = true;
        back.startTime = -0.5;
        back.stretch = 200;
        var flat = comp.layers.addSolid([1, 0, 1], "Separator", 9, 33, 1);
        var front = comp.layers.add(child);
        front.threeDLayer = true;
        front.collapseTransformation = true;
        var parent = comp.layers.addNull();
        parent.threeDLayer = true;
        front.parent = parent;
        var matte = comp.layers.addSolid([1, 1, 1], "Matte", 5, 33, 1);
        flat.setTrackMatte(matte, TrackMatteType.ALPHA);
        comp.layers.addCamera("Camera", [32, 16]);
        comp.layers.addLight("Light", [46, 11]);
        var i;
        for (i = 1; i <= comp.numLayers; ++i) {
            var layer = comp.layer(i);
            result.writeln([layer.index, layer.id, layer.name].join("\t"));
        }
        var names = comp.renderers;
        result.writeln("available\t" + names.join("\t"));
        for (i = 0; i < names.length; ++i) {
            if (names[i] === "BAE Test Scene" || names[i] === "BAE Scene") {
                comp.renderer = names[i];
            }
        }
        result.writeln("selected\t" + comp.renderer);
        comp.time = 0.5;
        comp.openInViewer();
    } finally {
        result.close();
        app.endUndoGroup();
    }
})();
