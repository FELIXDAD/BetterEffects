// The installed fonts and those the project uses (AE 24): `app.fonts`, the
// Font objects of a TextDocument, `project.usedFonts` and `replaceFont`.
(function (g) {
  "use strict";
  var H = __lib.host, all = null, byName = new Map(), byId = new Map(), lastId = 0, revision = 0;
  // The main engine lives across runs. A replacement can keep the PostScript name.
  function refresh() {
    var now = H("fonts", { revision: true });
    if (now !== revision) {
      revision = now;
      all = null;
      byName = new Map();
      byId = new Map();
    }
    return now;
  }
  function wrong(member, v) {
    throw new Error("After Effects error: Unable to " + member + " " + v + " is not of the correct type.");
  }
  // A face: the same object every time a script asks for it.
  function Font() {}
  function font(face) {
    var known = byName.get(face.postScriptName);
    if (known) return known;
    known = new Font();
    Object.defineProperty(known, "_id", { value: ++lastId });
    Object.defineProperty(known, "_face", { value: face });
    byId.set(lastId, known);
    byName.set(face.postScriptName, known);
    return known;
  }
  var MEMBERS = {
    fontID: function () { return this._id; },
    // A variable font's axes and where this one is on them.
    designAxesData: axes(function (a) { return { name: a.name, tag: a.tag, min: a.min, max: a.max, default: a.default }; }),
    designVector: axes(function (a) { return a.value; }),
    designVectorIsDefault: function () {
      return this.hasDesignAxes ? !this._face.axes.some(function (a) { return a.value !== a.default; }) : undefined;
    },
    otherFontsWithSameDict: function () {
      if (!this.hasDesignAxes) return undefined;
      var self = this;
      return H("fonts", { family: this.familyName }).map(font).filter(function (f) { return f !== self && self.hasSameDict(f); });
    }
  };
  function axes(of) { return function () { return this.hasDesignAxes ? this._face.axes.map(of) : undefined; }; }
  ["postScriptName", "familyName", "styleName", "fullName", "nativeFamilyName", "nativeStyleName", "nativeFullName",
    "location", "version", "technology", "type", "hasDesignAxes", "isSubstitute", "isFromAdobeFonts", "familyPrefix"
  ].forEach(function (name) { MEMBERS[name] = function () { return this._face[name]; }; });
  function getters(o, members) {
    Object.keys(members).forEach(function (name) {
      Object.defineProperty(o, name, { configurable: true, enumerable: true, get: members[name] });
    });
  }
  getters(Font.prototype, MEMBERS);
  // The same file, elsewhere on its axes.
  Font.prototype.hasSameDict = function (other) {
    return other === this || (this.hasDesignAxes && other.hasDesignAxes && other.location === this.location &&
      other._face.prefix === this._face.prefix);
  };
  Font.prototype.postScriptNameForDesignVector = function (vector) {
    if (!this.hasDesignAxes) throw new Error("After Effects error: The font has no design axes.");
    var there = this.otherFontsWithSameDict.concat([this]).filter(function (f) {
      return !f._face.axes.some(function (a, i) { return !(Math.abs(a.value - vector[i]) < 0.0005); });
    })[0];
    return there ? there.postScriptName : this._face.prefix + this._face.axes.map(function (a, i) {
      return "_" + Number(vector[i]).toFixed(3) + a.tag;
    }).join("");
  };
  // The font a text names; one that is not installed is a substitute.
  function named(name) { refresh(); return byName.get(name) || font(H("fonts", { name: name })); }
  function used() { return H("usedFonts"); }
  function Fonts() {}
  getters(Fonts.prototype, {
    allFonts: function () {
      refresh();
      all = all || H("fonts", {}).map(function (family) { return family.map(font); });
      return all.map(function (family) { return family.slice(); });
    },
    missingOrSubstitutedFonts: function () {
      return used().map(function (u) { return named(u.font); }).filter(function (f) { return f.isSubstitute; });
    },
    fontsWithDefaultDesignAxes: function () {
      return [].concat.apply([], this.allFonts).filter(function (f) { return f.hasDesignAxes; });
    },
    fontsDuplicateByPostScriptName: function () { return []; },
    favoriteFontFamilyList: function () { return []; },
    mruFontFamilyList: function () { return []; },
    fontServerRevision: refresh
  });
  Fonts.prototype.getFontsByPostScriptName = function (name) {
    var f = named(String(name));
    return f.isSubstitute || f.postScriptName !== String(name) ? [] : [f];
  };
  Fonts.prototype.getFontsByFamilyNameAndStyleName = function (family, style) {
    refresh();
    return H("fonts", { family: String(family) }).map(font).filter(function (f) {
      return f.familyName === String(family) && f.styleName === String(style);
    });
  };
  Fonts.prototype.getFontByID = function (id) { refresh(); return byId.get(Number(id)); };
  Fonts.prototype.pollForAndPushNonSystemFontFoldersChanges = function () { return false; };
  g.Font = Font;
  var fonts = new Fonts();
  getters(g.app, { fonts: function () { return fonts; } });

  // A TextDocument's font by its other names, and as an object.
  getters(g.TextDocument.prototype, {
    fontFamily: function () { return this.fontObject.familyName; },
    fontStyle: function () { return this.fontObject.styleName; },
    fontLocation: function () { return this.fontObject.location; }
  });
  Object.defineProperty(g.TextDocument.prototype, "fontObject", {
    configurable: true, enumerable: true,
    get: function () { return named(this.font); },
    set: function (v) {
      if (!(v instanceof Font)) wrong("set \u201cfontObject\u201d.", v);
      this.font = v.postScriptName;
    }
  });

  getters(g.app.project, {
    usedFonts: function () { return used().map(function (u) { return { font: named(u.font), usedAt: u.usedAt }; }); }
  });
  g.app.project.replaceFont = function (from, to) {
    [from, to].forEach(function (f, i) {
      if (!(f instanceof Font)) wrong("call \u201creplaceFont\u201d because of parameter " + (i + 1) + ".", f);
    });
    return H("replaceFont", { from: from.postScriptName, to: to.postScriptName });
  };
})(globalThis);
