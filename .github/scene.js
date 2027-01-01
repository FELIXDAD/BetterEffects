var project = app.project;
if (project.numItems !== 0) throw new Error("Please use an empty project");
var scenes = [];
for (var index=1;index<=3;index++) {
    var c=project.items.addComp("Still "+index, 320, 180, 1, 10, 25);
    c.motionBlur=index!==1;
    c.shutterAngle=180;
    c.shutterPhase=-90;
    c.motionBlurSamplesPerFrame=8;
    c.motionBlurAdaptiveSampleLimit=64;
    var owner=c.layers.addSolid([0.24,0.41,0.66],"Owner",320,180,1,10);
    owner.motionBlur=index!==2;
    var a=c.layers.addLight("Light A",[30,40]);
    a.lightType=LightType.POINT;
    a.property("ADBE Transform Group").property("ADBE Position").setValue([30,40,-110]);
    var b=c.layers.addLight("Light B",[200,30]);
    b.lightType=LightType.POINT;
    b.property("ADBE Transform Group").property("ADBE Position").setValue([200,30,-40]);
    var effect=owner.property("ADBE Effect Parade").addProperty("BAE Still Lights");
    effect.property(1).setValue(123);
    effect.property(2).setValueAtTime(0,1);
    effect.property(2).setValueAtTime(8,201);
    effect.property(3).setValue(index);
    c.time=199/25;
    scenes.push(c);
}
"Still Lights";
