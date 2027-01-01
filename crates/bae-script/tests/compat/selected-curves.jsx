// One property per row. Run once in After Effects, then compare the same script in BAE.
// Each row starts with no selection. Selecting the keys alone must reach the panel.
(function () {
    var src = app.project.items.addComp("Source", 128, 128, 1, 2, 25);
    var c = app.project.items.addComp("Selected curves", 400, 300, 1, 4, 25);
    var out = [], I = KeyframeInterpolationType, B = I.BEZIER;
    function solid() { return c.layers.addSolid([1,0,0], "Base", 128, 128, 1, 4); }
    function clear() { for (var i = 1; i <= c.numLayers; i++) c.layer(i).selected = false; }
    function fmt(x) {
        if (x instanceof Array) {
            var a = [];
            for (var j = 0; j < x.length; j++) a.push(fmt(x[j]));
            return "[" + a.join(",") + "]";
        }
        if (typeof x === "number") return String(Math.round(x * 100) / 100);
        if (x instanceof Shape) return fmt(x.vertices);
        if (x instanceof TextDocument) return x.text;
        // AE returns a plain object for a marker. Keep its default string representation.
        return String(x);
    }
    function attempt(f) { try { return fmt(f()); } catch (e) { return "refused"; } }
    function ease(p) {
        var a = p.keyInTemporalEase(2), r = [];
        for (var j = 0; j < a.length; j++) r.push([a[j].speed, a[j].influence]);
        return r;
    }
    function probe(label, make, a, b) {
        var row = [label];
        try {
            var p = make();
            if (a !== undefined) {
                p.setValueAtTime(0, a);
                p.setValueAtTime(2, b);
            }
            clear();
            p.setSelectedAtKey(1, true);
            p.setSelectedAtKey(2, true);
            var layers = c.selectedLayers, props = c.selectedProperties, names = [], found = null;
            for (var j = 0; j < props.length; j++) {
                var q = props[j];
                names.push(q.matchName);
                if (q.propertyType === PropertyType.PROPERTY && q.matchName === p.matchName) found = q;
            }
            row.push(layers.length, names.join(","), Number(p.propertyType), Number(p.propertyValueType),
                p.canVaryOverTime, p.numKeys, fmt(p.selectedKeys), found ? fmt(found.selectedKeys) : "-",
                fmt([p.keyTime(1),p.keyTime(2)]), fmt([p.keyValue(1),p.keyValue(2)]));
            row.push(attempt(function () {
                return [p.isInterpolationTypeValid(I.LINEAR), p.isInterpolationTypeValid(B), p.isInterpolationTypeValid(I.HOLD)];
            }), attempt(function () { return ease(p); }));
            row.push(attempt(function () {
                p.setInterpolationTypeAtKey(1, B, B);
                p.setInterpolationTypeAtKey(2, B, B);
                return p.keyInInterpolationType(2) === B;
            }));
            row.push(attempt(function () {
                var es = [], n = 1;
                try { n = p.keyInTemporalEase(2).length; } catch (e) {}
                for (var i = 0; i < n; i++) es.push(new KeyframeEase(0, 40));
                p.setTemporalEaseAtKey(1, es, es);
                p.setTemporalEaseAtKey(2, es, es);
                return true;
            }), attempt(function () { return ease(p); }), attempt(function () { return p.valueAtTime(0.5, true); }));
        } catch (e) { row.push("error", String(e)); }
        out.push(row.join("|"));
    }
    probe("Time Remap", function () {
        var l = c.layers.add(src);
        l.timeRemapEnabled = true;
        return l.property("ADBE Time Remapping");
    });
    probe("Position", function () { return solid().position; }, [0,0], [60,80]);
    function axis(i) {
        var p = solid().position;
        p.dimensionsSeparated = true;
        return p.getSeparationFollower(i);
    }
    probe("Position X", function () { return axis(0); }, 0, 60);
    probe("Position Y", function () { return axis(1); }, 0, 80);
    probe("Scale", function () { return solid().scale; }, [100,100,100], [150,80,100]);
    probe("Rotation", function () { return solid().rotation; }, 0, 90);
    probe("Opacity", function () { return solid().opacity; }, 0, 80);
    probe("Orientation", function () {
        var l = solid(); l.threeDLayer = true; return l.transform.orientation;
    }, [0,0,0], [0,0,90]);
    function group() {
        return c.layers.addShape().property("ADBE Root Vectors Group").addProperty("ADBE Vector Group").property("ADBE Vectors Group");
    }
    probe("Fill color", function () {
        return group().addProperty("ADBE Vector Graphic - Fill").property("ADBE Vector Fill Color");
    }, [1,0,0,1], [0,1,0,1]);
    function mask() { return solid().property("ADBE Mask Parade").addProperty("ADBE Mask Atom"); }
    var small = new Shape(), large = new Shape();
    small.vertices = [[0,0],[30,0],[0,30]]; large.vertices = [[0,0],[60,0],[0,60]];
    probe("Mask path", function () { return mask().property("ADBE Mask Shape"); }, small, large);
    probe("Mask feather", function () { return mask().property("ADBE Mask Feather"); }, [0,0], [12,16]);
    probe("Rectangle roundness", function () {
        return group().addProperty("ADBE Vector Shape - Rect").property("ADBE Vector Rect Roundness");
    }, 0, 40);
    function control(name, a, b) {
        probe("Effect " + name, function () {
            return solid().property("ADBE Effect Parade").addProperty("ADBE " + name + " Control").property(1);
        }, a, b);
    }
    control("Slider", 0, 40);
    control("Point", [0,0], [60,80]);
    control("Point3D", [0,0,0], [60,80,10]);
    control("Angle", 0, 90);
    control("Color", [1,0,0,1], [0,1,0,1]);
    control("Dropdown", 1, 2);
    control("Checkbox", 0, 1);
    probe("Source text", function () {
        return c.layers.addText("A").property("ADBE Text Properties").property("ADBE Text Document");
    }, new TextDocument("A"), new TextDocument("B"));
    probe("Animator opacity", function () {
        return c.layers.addText("A").property("ADBE Text Properties").property("ADBE Text Animators")
            .addProperty("ADBE Text Animator").property("ADBE Text Animator Properties").addProperty("ADBE Text Opacity");
    }, 0, 80);
    probe("Marker", function () { return solid().marker; }, new MarkerValue("A"), new MarkerValue("B"));
    probe("Drop shadow opacity", function () {
        var l = solid();
        clear();
        l.selected = true;
        // In AE without a viewer, use a layer with this style already installed.
        // The reference row was taken separately from the t27 project in that way.
        app.executeCommand(9000);
        return l.property("ADBE Layer Styles").property("dropShadow/enabled").property("dropShadow/opacity");
    }, 0, 80);
    return out.join("\n");
})();
