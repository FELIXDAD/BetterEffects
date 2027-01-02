// All there is to say of a comp's layers, to compare two of them: BAE_TELL(comp) is JSON.
// A property with keyframes is told with them, another with its value; a number to four places.
(function () {
    function number(v) { return Math.round(v * 10000) / 10000; }
    function plain(v) {
        var out, k;
        if (typeof v === "number") return String(number(v));
        if (typeof v === "boolean" || v === null || v === undefined) return String(v);
        if (typeof v === "string") return quoted(v);
        if (v instanceof Array) {
            out = [];
            for (k = 0; k < v.length; k++) out.push(plain(v[k]));
            return "[" + out.join(",") + "]";
        }
        if (v instanceof Shape) return "[" + plain(v.vertices) + "," + plain(v.inTangents) + "," + plain(v.outTangents) + "," + v.closed + "]";
        if (v instanceof TextDocument) return "[" + plain(v.text) + "," + plain(v.font) + "," + plain(v.fontSize) + "," + plain(v.fillColor) + "," + plain(v.justification) + "," + plain(v.tracking) + "]";
        return quoted(String(v));
    }
    function quoted(s) { return '"' + s.replace(/\\/g, "\\\\").replace(/"/g, '\\"').replace(/[\r\n\u0003]/g, "\\n") + '"'; }

    function property(p) {
        var out = [], i, k;
        for (k = 1; k <= p.numKeys; k++) {
            i = [number(p.keyTime(k)), p.keyValue(k), p.keyInInterpolationType(k), p.keyOutInterpolationType(k)];
            out.push(plain(i));
        }
        if (!out.length) out.push(plain(p.value));
        if (p.canSetExpression && p.expression) out.push(plain("= " + p.expression));
        return out.join(" ");
    }
    function look(group, path, out) {
        for (var i = 1; i <= group.numProperties; i++) {
            var p = group.property(i), at = path + "/" + p.matchName + (group.propertyType === PropertyType.INDEXED_GROUP ? "#" + i : "");
            if (p.propertyType !== PropertyType.PROPERTY) {
                if (p.matchName !== "ADBE Marker") look(p, at, out);
            } else if (p.propertyValueType !== PropertyValueType.NO_VALUE && p.propertyValueType !== PropertyValueType.CUSTOM_VALUE) {
                try { out.push(quoted(at) + ":" + quoted(property(p))); } catch (e) { out.push(quoted(at) + ":" + quoted("! " + e.message)); }
            }
        }
    }
    var SAID = ["name", "matchName", "inPoint", "outPoint", "startTime", "stretch", "enabled", "audioEnabled", "blendingMode", "threeDLayer",
        "adjustmentLayer", "nullLayer", "guideLayer", "motionBlur", "timeRemapEnabled", "collapseTransformation", "autoOrient", "label", "lightType"];
    $.global.BAE_TELL = function (comp) {
        var all = [], i, k, layer, out, s;
        for (i = 1; i <= comp.numLayers; i++) {
            layer = comp.layer(i);
            out = [];
            for (k = 0; k < SAID.length; k++) try { out.push(quoted("." + SAID[k]) + ":" + quoted(plain(layer[SAID[k]]))); } catch (e) {}
            out.push('".parent":' + quoted(layer.parent ? layer.parent.name : "-"));
            out.push('".matte":' + quoted(layer.hasTrackMatte ? layer.trackMatteLayer.name : "-"));
            s = layer.source;
            if (s) out.push('".source":' + quoted([s.name, s.width, s.height, number(s.duration), number(s.frameRate)].join(" ")));
            look(layer, "", out);
            all.push("{" + out.join(",") + "}");
        }
        return "[" + all.join(",") + "]";
    };
})();
