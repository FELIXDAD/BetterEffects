// BAE <-> After Effects: layers that are copied in one and pasted in the other.
//
// ExtendScript (ES3), like bae-export.jsx, which it needs: BAE puts that one in front of it.
// BAE_LAYERS.copy(comp, layers, file)  writes the layers as an interchange file, for BAE to paste.
// BAE_LAYERS.paste(comp, file)         puts the layers of BAE's project `file` (an .aep of one comp
//                                      called "BAE Clipboard" and what that uses) into `comp`, above
//                                      its selected layers. AE can split the undo group on project import.
// BAE_LAYERS.answer(does, file, to)    does either ("copy", "paste") for BAE, with the open comp, and
//                                      writes to the file `to` how it went.
// Neither saves the project or gives it another file, nor touches the clipboard.

(function (global) {
    var LAYERS = {};
    var COMP = "BAE Clipboard";

    /** Reads only: the project stays as it is. Returns the document. */
    LAYERS.copy = function (comp, layers, file) {
        return global.BAE_EXPORT.exportProject({outputPath: file, layersOf: comp, layers: layers, pretty: false});
    };

    // ------------------------------------------------------------------ paste

    function each(list, f) {
        for (var i = 0; i < list.length; i++) {
            f(list[i], i);
        }
    }

    function items(folder) {
        var out = [];
        for (var i = 1; i <= folder.numItems; i++) {
            var item = folder.item(i);
            out.push(item);
            if (item instanceof FolderItem) {
                out = out.concat(items(item));
            }
        }
        return out;
    }

    function isFile(item) {
        return item instanceof FootageItem && item.mainSource instanceof FileSource;
    }

    function isSolid(item) {
        return item instanceof FootageItem && item.mainSource instanceof SolidSource;
    }

    /** Equal for two footage items of the same file read the same way, or two equal solids. */
    function identity(item) {
        var s = item.mainSource;
        var size = [item.width, item.height, item.pixelAspect];
        if (isSolid(item)) {
            return ["solid", item.name, size.join(), s.color.join()].join("|");
        }
        if (!isFile(item) || item.footageMissing) {
            return null;
        }
        return ["file", s.file.fsName, size.join(), s.isStill, s.alphaMode, s.invertAlpha, s.premulColor.join(),
            s.conformFrameRate, s.fieldSeparationType, s.removePulldown, s.loop].join("|");
    }

    /** The effects' parameters that name a layer: how to find each, and the layer's index. */
    function layerParameters(layer) {
        var out = [];
        function look(group, path) {
            for (var i = 1; i <= group.numProperties; i++) {
                var p = group.property(i);
                if (p.propertyType !== PropertyType.PROPERTY) {
                    look(p, path.concat([i]));
                } else if (p.propertyValueType === PropertyValueType.LAYER_INDEX && p.value > 0) {
                    out.push({path: path.concat([i]), index: p.value});
                }
            }
        }
        var effects = layer.property("ADBE Effect Parade");
        if (effects) {
            look(effects, []);
        }
        return out;
    }

    function follow(layer, path) {
        var p = layer.property("ADBE Effect Parade");
        each(path, function (i) {
            p = p.property(i);
        });
        return p;
    }

    /** A copy of a layer does not know the others that are copied: what ties each to them. */
    function ties(from) {
        var out = [];
        for (var i = 1; i <= from.numLayers; i++) {
            var layer = from.layer(i);
            var tie = {locked: layer.locked, parent: layer.parent ? layer.parent.index : 0, matte: 0, parameters: []};
            layer.locked = false;
            if (layer.hasTrackMatte) {
                tie.matte = layer.trackMatteLayer ? layer.trackMatteLayer.index : i - 1;
                tie.matteType = layer.trackMatteType;
            }
            tie.parameters = layerParameters(layer);
            out.push(tie);
        }
        return out;
    }

    /** `above`: the index of the layer of `to` they are put above; 0: on top. Returns them. */
    function copyLayers(from, to, above) {
        var tied = ties(from);
        var count = from.numLayers;
        var made = [];
        var i;
        // Without its parent a copy is moved to where it is seen. It is to keep its values.
        for (i = 1; i <= count; i++) {
            if (from.layer(i).parent) {
                from.layer(i).setParentWithJump(null);
            }
        }
        // Each copy comes on top while no layer is selected, else above that one.
        each(to.selectedLayers, function (layer) {
            layer.selected = false;
        });
        for (i = count; i >= 1; i--) {
            from.layer(i).copyToComp(to);
        }
        for (i = 0; above && i < count; i++) {
            to.layer(1).moveBefore(to.layer(above + count));
        }
        for (i = 0; i < count; i++) {
            made.push(to.layer((above || 1) + i));
        }
        each(made, function (layer, n) {
            var tie = tied[n];
            if (tie.parent) {
                layer.setParentWithJump(made[tie.parent - 1]);
            }
            if (tie.matte && layer.setTrackMatte) {
                layer.setTrackMatte(made[tie.matte - 1], tie.matteType);
            } else if (tie.matte) {
                // Before After Effects 23 the matte is the layer right above.
                layer.trackMatteType = tie.matteType;
            }
            each(tie.parameters, function (p) {
                follow(layer, p.path).setValue(made[p.index - 1].index);
            });
        });
        each(made, function (layer, n) {
            layer.locked = tied[n].locked;
        });
        return made;
    }

    /** The items that came in `folder` go where the project has such ones; equal footage is used, not added. */
    function settle(folder, here) {
        var known = {};
        var solids = null;
        each(here, function (item) {
            var key = item instanceof FootageItem ? identity(item) : null;
            if (key && !known["$" + key]) {
                known["$" + key] = item;
            }
            if (isSolid(item) && !solids) {
                solids = item.parentFolder;
            }
        });
        each(items(folder), function (item) {
            if (item instanceof FolderItem) {
                return;
            }
            var same = item instanceof FootageItem ? known["$" + identity(item)] : null;
            if (same) {
                each(item.usedIn, function (comp) {
                    for (var i = 1; i <= comp.numLayers; i++) {
                        var layer = comp.layer(i);
                        if (layer.source && layer.source.id === item.id) {
                            var locked = layer.locked;
                            layer.locked = false;
                            layer.replaceSource(same, false);
                            layer.locked = locked;
                        }
                    }
                });
                item.remove();
            } else if (!isSolid(item)) {
                item.parentFolder = app.project.rootFolder;
            } else if (solids) {
                item.parentFolder = solids;
            } else {
                solids = item.parentFolder;
                solids.parentFolder = app.project.rootFolder;
            }
        });
        folder.remove();
    }

    LAYERS.paste = function (comp, file) {
        var here = items(app.project.rootFolder);
        var selected = comp.selectedLayers;
        var above = 0;
        each(selected, function (layer) {
            above = above ? Math.min(above, layer.index) : layer.index;
        });
        var made = [];
        app.beginUndoGroup(LAYERS.words("pasteStep"));
        app.beginSuppressDialogs();
        try {
            var options = new ImportOptions(new File(file));
            options.importAs = ImportAsType.PROJECT;
            var folder = app.project.importFile(options);
            var from = null;
            each(items(folder), function (item) {
                if (item instanceof CompItem && item.name === COMP) {
                    from = item;
                }
            });
            if (!from) {
                folder.remove();
                throw new Error("no comp " + COMP);
            }
            made = copyLayers(from, comp, above);
            from.remove();
            settle(folder, here);
            each(made, function (layer) {
                layer.selected = true;
            });
        } finally {
            app.endSuppressDialogs(false);
            app.endUndoGroup();
        }
        return made;
    };

    // ------------------------------------------------------------------ words

    // Not ASCII is escaped: AE reads a .jsx in the system's code page.
    var WORDS = {
        en: {pasteStep: "Paste from BAE"},
        zh: {pasteStep: "\u4ECE BAE \u7C98\u8D34"}
    };

    LAYERS.words = function (key) {
        var zh = String(app.isoLanguage || "").substr(0, 2) === "zh";
        return (zh ? WORDS.zh : WORDS.en)[key];
    };

    // ------------------------------------------------------------------ for BAE

    /** Whether it could. (Where scripts may not write files, `open` makes an empty one and `write` throws.) */
    function write(name, value) {
        var file = new File(name);
        var wrote = false;
        file.encoding = "UTF-8";
        try {
            wrote = file.open("w") && file.write(global.BAE_EXPORT.stringify(value, ""));
        } catch (e) {
            wrote = false;
        }
        file.close();
        return wrote;
    }

    function done(does, file) {
        var comp = app.project ? app.project.activeItem : null;
        if (!(comp instanceof CompItem)) {
            return {error: "no comp"};
        }
        if (does === "paste") {
            var saved = app.project.file;
            return {layers: LAYERS.paste(comp, file).length, comp: comp.name, project: saved ? File.decode(saved.name) : ""};
        }
        var layers = comp.selectedLayers;
        if (!layers.length) {
            return {error: "no layers"};
        }
        LAYERS.copy(comp, layers, file);
        return {layers: layers.length, comp: comp.name};
    }

    /**
     * BAE waits for `to`, and first for `to`.begun: After Effects may not run the script at all. It can
     * come to it late, too: `to`.wanted is gone once BAE does not wait any more. An empty `to`.begun says
     * that scripts may not write files here.
     */
    LAYERS.answer = function (does, file, to) {
        var said;
        if (!new File(to + ".wanted").exists || !write(to + ".begun", {})) {
            return;
        }
        try {
            said = done(does, file);
        } catch (e) {
            said = {error: "failed", why: e.message + (e.line ? " (line " + e.line + ")" : "")};
        }
        write(to + ".part", said);
        new File(to + ".part").rename(new File(to).name);
    };

    global.BAE_LAYERS = LAYERS;
}(typeof $ !== "undefined" && $.global ? $.global : this));
