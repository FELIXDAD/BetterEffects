(function () {
    var p = Object.prototype, rows = [];
    function note(name, v) { rows.push(name + "=" + String(v)); }
    function works(o) {
        try {
            Object.defineProperty(o, "x", {});
            return "x" in o;
        } catch (e) { return false; }
    }
    note("umd", typeof define === "function" && define.amd ? "amd" : typeof exports === "object" ? "module" : "global");
    note("engineName", $.engineName);
    note("version", $.version);
    note("JSON.parse", typeof JSON === "object" && typeof JSON.parse);
    note("Array.isArray", typeof Array.isArray);
    note("returnExports", typeof this.returnExports);
    note("ownGetter", p.hasOwnProperty.call(p, "__defineGetter__"));
    note("ownSetter", p.hasOwnProperty.call(p, "__defineSetter__"));
    note("ownDP", p.hasOwnProperty.call(Object, "defineProperty"));
    note("DP", typeof Object.defineProperty);
    note("DPs", typeof Object.defineProperties);
    note("document", typeof document);
    var descriptors = false, obj = {}, hide = true;
    if (Object.defineProperty) {
        try {
            Object.defineProperty(obj, "x", {value:obj, enumerable:false});
            for (var k in obj) hide = false;
            descriptors = hide && obj.x === obj;
        } catch(e) {}
    }
    note("descriptors", descriptors);
    var onObj = "skip", onDom = "skip", fallback = false;
    if (Object.defineProperty) {
        onObj = works({});
        onDom = typeof document === "undefined" || works(document.createElement("div"));
        fallback = !onObj || !onDom;
    }
    note("object", onObj);
    note("dom", onDom);
    note("fallback", fallback);
    note("install", !Object.defineProperty || fallback);
    note("installMany", !Object.defineProperties || fallback);
    return rows.join(" | ");
}())
