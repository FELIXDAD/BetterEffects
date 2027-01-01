// Measure one integer slider per effect. Menu values also use integers in BAE.
(function () {
    var c = app.project.items.addComp("Integer sliders", 128, 128, 1, 4, 25);
    var out = [], I = KeyframeInterpolationType;
    function probe(name, id) {
        var row = [name + "-" + id];
        try {
            var l = c.layers.addSolid([1, 0, 0], "Base", 128, 128, 1, 4);
            var p = l.property("ADBE Effect Parade").addProperty(name).property(row[0]);
            row.push(Number(p.propertyValueType), p.isInterpolationTypeValid(I.LINEAR),
                p.isInterpolationTypeValid(I.BEZIER), p.isInterpolationTypeValid(I.HOLD));
            p.setValueAtTime(0, 0);
            p.setValueAtTime(2, 80);
            l.selected = false;
            p.setSelectedAtKey(1, true);
            p.setSelectedAtKey(2, true);
            row.push(p.selectedKeys.join(","));
            for (var k = 1; k <= 2; k++) p.setInterpolationTypeAtKey(k, I.LINEAR, I.LINEAR);
            row.push(p.keyInInterpolationType(2) === I.LINEAR, p.valueAtTime(0.5, true));
            var e = [new KeyframeEase(0, 40)];
            for (var i = 1; i <= 2; i++) {
                p.setInterpolationTypeAtKey(i, I.BEZIER, I.BEZIER);
                p.setTemporalEaseAtKey(i, e, e);
            }
            row.push(p.keyInInterpolationType(2) === I.BEZIER, p.keyInTemporalEase(2)[0].influence,
                p.valueAtTime(0.5, true));
        } catch (error) {
            row.push("error", String(error));
        }
        out.push(row.join("|"));
    }
    probe("ADBE Fractal Noise", "0027");
    probe("ADBE Echo", "0002");
    probe("ADBE Wave Warp", "0002");
    return out.join("\n");
})();
