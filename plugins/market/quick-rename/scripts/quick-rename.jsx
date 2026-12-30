// Quick Rename: names the selected layers, from top to bottom.
(function (host) {
    var chinese = String(app.isoLanguage).indexOf("zh") === 0;
    function say(english, other) {
        return chinese ? other : english;
    }

    function digits(number, width) {
        var text = String(number);
        while (text.length < width) {
            text = "0" + text;
        }
        return text;
    }

    function rename(name, first, width) {
        var comp = app.project.activeItem;
        if (!(comp instanceof CompItem) || comp.selectedLayers.length === 0) {
            return say("Select some layers first.", "先选中图层。");
        }
        var layers = comp.selectedLayers.slice(0);
        layers.sort(function (a, b) {
            return a.index - b.index;
        });
        app.beginUndoGroup(say("Quick Rename", "快速改名"));
        for (var i = 0; i < layers.length; i++) {
            var number = isNaN(first) ? "" : digits(first + i, width);
            layers[i].name = name + (name && number ? " " : "") + number;
        }
        app.endUndoGroup();
        return say(layers.length + " layers renamed.", "改了 " + layers.length + " 个图层。");
    }

    var panel = host instanceof Panel ? host : new Window("palette", say("Quick Rename", "快速改名"), undefined, { resizeable: true });
    panel.orientation = "column";
    panel.alignChildren = ["fill", "top"];
    panel.margins = 12;
    panel.spacing = 8;

    function row(label, text) {
        var line = panel.add("group");
        line.alignChildren = ["left", "center"];
        line.add("statictext", undefined, label).preferredSize.width = 70;
        var field = line.add("edittext", undefined, text);
        field.alignment = ["fill", "center"];
        field.characters = 14;
        return field;
    }
    var name = row(say("Name", "名字"), say("Layer", "图层"));
    var first = row(say("First number", "第一个编号"), "01");
    first.helpTip = say("Empty: no number. 001 counts with three digits.", "留空就不加编号。写 001，编号就是三位数。");

    var go = panel.add("button", undefined, say("Rename", "改名"));
    var status = panel.add("statictext", undefined, "", { truncate: "end" });
    go.onClick = function () {
        var number = first.text.replace(/\s/g, "");
        status.text = rename(name.text, parseInt(number, 10), number.length);
    };

    panel.onResizing = panel.onResize = function () {
        this.layout.resize();
    };
    panel.layout.layout(true);
    if (panel instanceof Window) {
        panel.center();
        panel.show();
    }
})(this);
