// The render is frame 200. The lights are layers 0 and 1 in the Layer suite.
// Neither light is parented. Both move in all three dimensions.
var project = app.project;
if (project.numItems !== 0) throw new Error("Please use an empty project");
var scene = project.items.addComp("Light history", 320, 180, 1, 9, 25);
var subject = scene.layers.addSolid([0.24, 0.41, 0.66], "Subject", 320, 180, 1, 9);
var keyed = scene.layers.addLight("Keyed", [30, 40]);
keyed.lightType = LightType.POINT;
var motion = keyed.property("ADBE Transform Group").property("ADBE Position");
motion.setValueAtTime(0, [30, 40, -110]);
motion.setValueAtTime(8, [230, 140, 90]);
var driven = scene.layers.addLight("Driven", [200, 30]);
driven.lightType = LightType.POINT;
var path = driven.property("ADBE Transform Group").property("ADBE Position");
path.setValue([200, 30, -40]);
path.expression = "[200 - 12.5*time, 30 + 15*time, -40 - 25*time]";
scene.time = 8;
var probe = subject.property("ADBE Effect Parade").addProperty("BAE Light History");
probe.property(1).setValueAtTime(0, 1);
probe.property(1).setValueAtTime(8, 201);
scene.name;
