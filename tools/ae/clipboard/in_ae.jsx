// What clipboard.py has After Effects do: copies each kind of layer, or pastes and says what came.
// Needs BAE_CLIP = {dir: "<folder>", does: "copy" | "paste"}, or `"build"` for the comp of layers alone,
// which is `BAE_SCENE` then (round_trip.py). clipboard.py asks with `go-<n>.txt` and
// waits for `did-<n>.json`; between two steps this script is not running, as a clipboard is filled
// when a program asks for its data. Works in a new project of its own and closes it unsaved.
(function () {
    var COPY = 19, PASTE = 20;
    var dir = BAE_CLIP.dir + "/", turn = 0, busy = false;
    var comp, other, steps;

    function write(name, value) {
        var file = new File(dir + name);
        file.encoding = "UTF-8";
        file.open("w");
        file.write(text(value));
        file.close();
        file.rename(name.replace(".part", ""));
    }
    function text(v) {
        var out = [], k;
        if (v === null || v === undefined) return "null";
        if (typeof v === "number" || typeof v === "boolean") return String(v);
        if (typeof v === "string") return '"' + v.replace(/\\/g, "\\\\").replace(/"/g, '\\"').replace(/[\r\n]/g, "\\n") + '"';
        if (v instanceof Array) {
            for (k = 0; k < v.length; k++) out.push(text(v[k]));
            return "[" + out.join(",") + "]";
        }
        for (k in v) if (v.hasOwnProperty(k)) out.push('"' + k + '":' + text(v[k]));
        return "{" + out.join(",") + "}";
    }

    function none() {
        var all = comp.selectedLayers, i;
        for (i = 0; i < all.length; i++) all[i].selected = false;
        for (i = 1; i <= app.project.numItems; i++) app.project.item(i).selected = false;
    }
    function layers(names) {
        none();
        for (var i = 0; i < names.length; i++) comp.layer(names[i]).selected = true;
    }
    function footage(name, sequence) {
        var options = new ImportOptions(new File(dir + name));
        if (sequence) options.sequence = true;
        return app.project.importFile(options);
    }

    // The layers, one of each kind.
    function build() {
        comp = app.project.items.addComp("Scene", 320, 180, 1, 4, 25);
        other = app.project.items.addComp("Other", 320, 180, 1, 4, 25);
        var inner = app.project.items.addComp("Inner", 160, 90, 1, 4, 25);
        var deep = app.project.items.addComp("Deep", 80, 40, 1, 4, 25);
        deep.layers.addSolid([0, 1, 0], "Leaf", 40, 20, 1);
        inner.layers.add(deep);
        var solid = comp.layers.addSolid([1, 0, 0], "Solid", 100, 60, 1);
        solid.position.setValuesAtTimes([0, 1], [[60, 60], [200, 90]]);
        var animated = comp.layers.addSolid([0, 0, 1], "Animated", 100, 60, 1);
        animated.position.setValuesAtTimes([0, 1, 2], [[60, 60], [200, 90], [100, 100]]);
        animated.opacity.expression = "50 + time * 10";
        var blur = animated.property("ADBE Effect Parade").addProperty("ADBE Gaussian Blur 2");
        blur.property(1).setValuesAtTimes([0, 1], [0, 20]);
        var mask = animated.property("ADBE Mask Parade").addProperty("ADBE Mask Atom"), shape = new Shape();
        shape.vertices = [[10, 10], [90, 10], [50, 50]];
        shape.closed = true;
        mask.property("ADBE Mask Shape").setValue(shape);
        comp.layers.addText("Words").name = "Text";
        var drawn = comp.layers.addShape(), group;
        drawn.name = "Shape";
        group = drawn.property("ADBE Root Vectors Group").addProperty("ADBE Vector Group").property("ADBE Vectors Group");
        group.addProperty("ADBE Vector Shape - Rect");
        group.addProperty("ADBE Vector Graphic - Fill");
        comp.layers.add(footage("still.png")).name = "Still";
        comp.layers.add(footage("film.mov")).name = "Film";
        comp.layers.add(footage("tone.wav")).name = "Sound";
        comp.layers.add(inner).name = "Precomp";
        var parent = comp.layers.addNull();
        parent.name = "Null";
        comp.layer("Solid").parent = parent;
        var adjustment = comp.layers.addSolid([1, 1, 1], "Adjustment", 320, 180, 1);
        adjustment.adjustmentLayer = true;
        comp.layers.addCamera("Camera", [160, 90]);
        comp.layers.addLight("Light", [160, 90]);
    }

    function item(name) {
        for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name === name) return app.project.item(i);
        return null;
    }
    function one(name) {
        return {name: name.toLowerCase(), does: function () { layers([name]); }};
    }
    var kinds = [
        one("Solid"), one("Animated"), one("Text"), one("Shape"), one("Still"), one("Film"), one("Sound"),
        one("Precomp"), one("Null"), one("Adjustment"), one("Camera"), one("Light"),
        {name: "all layers", does: function () {
            none();
            for (var i = 1; i <= comp.numLayers; i++) comp.layer(i).selected = true;
        }},
        {name: "keyframes", does: function () {
            none();
            var position = comp.layer("Solid").position;
            position.setSelectedAtKey(1, true);
            position.setSelectedAtKey(2, true);
        }},
        {name: "effect", does: function () {
            none();
            comp.layer("Animated").property("ADBE Effect Parade").property(1).selected = true;
        }},
        {name: "comp in the project", panel: true, does: function () {
            none();
            app.project.showWindow(true);
            item("Inner").selected = true;
        }}
    ];

    function menu(command) {
        app.findMenuCommandId("Copy"); // The menus follow the selection only then.
        app.executeCommand(command);
    }

    // Copies, and pastes in the other comp: that AE has it, whatever it gives to others.
    function copy(kind) {
        if (!kind.panel) comp.openInViewer();
        kind.does();
        menu(COPY);
        return {kind: kind.name};
    }
    function check(kind) {
        if (kind.panel || kind.name === "keyframes" || kind.name === "effect") return {kind: kind.name, inside: null};
        var before = other.numLayers;
        other.openInViewer();
        menu(PASTE);
        var came = other.numLayers - before;
        while (other.numLayers > 0) other.layer(1).remove();
        comp.openInViewer();
        return {kind: kind.name, inside: came};
    }

    // (`a ? b : c ? d : e` is `(a ? b : c) ? d : e` in ExtendScript.)
    function kindOf(source) {
        if (!source) return null;
        if (source instanceof CompItem) return "comp";
        if (source.mainSource instanceof SolidSource) return "solid";
        return source.mainSource instanceof FileSource ? "file" : "other";
    }
    function told(layer) {
        var effects = layer.property("ADBE Effect Parade");
        return {
            name: layer.name, type: layer.matchName, adjustment: layer.adjustmentLayer === true, source: kindOf(layer.source),
            keys: layer.property("ADBE Transform Group").property("ADBE Position").numKeys,
            effects: effects ? effects.numProperties : 0,
            "in": layer.inPoint, out: layer.outPoint
        };
    }
    function paste() {
        comp.openInViewer();
        var before = comp.numLayers, items = app.project.numItems, came = [], i;
        try { menu(PASTE); } catch (e) { return {error: e.message}; }
        for (i = 1; i <= comp.numLayers - before; i++) came.push(told(comp.layer(i)));
        items = app.project.numItems - items;
        while (comp.numLayers > 0) comp.layer(1).remove();
        return {layers: came, items: items};
    }

    $.global.BAE_CLIP_TURN = function () {
        if (busy) return;
        var go = new File(dir + "go-" + turn + ".txt");
        if (!go.exists) return;
        busy = true;
        go.open("r");
        var asked = go.read().replace(/\s+$/, "").split(" ");
        go.close();
        var did;
        try {
            if (asked[0] === "copy") did = copy(kinds[Number(asked[1])]);
            else if (asked[0] === "check") did = check(kinds[Number(asked[1])]);
            else if (asked[0] === "paste") did = paste();
            else did = {end: true};
        } catch (e) { did = {error: e.message + " (line " + e.line + ")"}; }
        write("did-" + turn + ".json.part", did);
        turn++;
        busy = false;
        if (did.end) {
            app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES);
            app.scheduleTask("app.quit()", 300, false);
        }
    };

    var ready;
    try {
        if (app.project && (app.project.file || app.project.numItems > 0)) throw new Error("a project is open");
        if (!app.project) app.newProject();
        if (BAE_CLIP.does !== "paste") build();
        else comp = app.project.items.addComp("Paste", 320, 180, 1, 4, 25);
        comp.openInViewer();
        var names = [];
        for (var i = 0; i < kinds.length; i++) names.push(kinds[i].name);
        ready = {version: app.version, language: app.isoLanguage, kinds: names};
        $.global.BAE_SCENE = comp;
        if (BAE_CLIP.does !== "build") app.scheduleTask("BAE_CLIP_TURN()", 100, true);
    } catch (e) { ready = {error: e.message + " (line " + e.line + ")"}; }
    write("ready.json.part", ready);
})();
