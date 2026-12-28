// Compositions as the layers an effect reads: a plus sign for its particles (layer 1), a sound with beats (layer 2; sound.py
// writes it beside the output folder). Neither is seen itself. Particles are sprites, where the effect has them.
function setup(comp, layer, effect) {
    var items = app.project.items, plus = items.addComp("plus", 165, 165, 1, 3, 25), sound = items.addComp("sound", 64, 64, 1, 3, 25);
    plus.layers.addSolid([0.2, 0.5, 1], "across", 165, 45, 1);
    plus.layers.addSolid([0.2, 0.5, 1], "down", 45, 165, 1);
    sound.layers.add(app.project.importFile(new ImportOptions(new File(new File(S.out).parent.fsName + "/beats.wav"))));
    comp.layers.add(sound).enabled = false;
    comp.layers.add(plus).enabled = false;
    try { effect.property("Particle Type").setValue(9); } catch (e) {} // (Particular: Sprite)
}
