var windowProbe = new Window("palette", "Control probe");
var button = windowProbe.add("button", undefined, "Add");
button.onClick = function () {
    button.preferredSize.width = 90;
    button.size = [button.preferredSize.width, 30];
    var c = app.project.items.addComp("Panel", 320, 180, 1, 1, 25);
    c.layers.addNull().position.setValue([12, 34]);
};
"ready";
