#pragma once
// Each panel owns a separate interact and drag selection. Destroy them before
// the parent effect, while kOfxPropEffectInstance is still usable.
static int keySymbol(unsigned key, bool shift, char (&text)[2]) {
    if (key == 1 || (key & 0x80000000u)) {
        int c = key == 1 ? ' ' : int(key & 127);
        if (!shift && c >= 'A' && c <= 'Z')
            c += 32;
        text[0] = char(c);
        return c;
    }
    const int first[] = {
        0, 0, kOfxKey_BackSpace, kOfxKey_Tab, kOfxKey_Return, kOfxKey_KP_Enter, kOfxKey_Escape};
    const int last[] = {kOfxKey_Insert,
                        kOfxKey_Delete,
                        kOfxKey_Home,
                        kOfxKey_End,
                        kOfxKey_Page_Up,
                        kOfxKey_Page_Down,
                        0,
                        kOfxKey_Clear,
                        kOfxKey_Left,
                        kOfxKey_Right,
                        kOfxKey_Up,
                        kOfxKey_Down};
    if (key < 7)
        return first[key];
    if (key <= 26)
        return kOfxKey_F1 + int(key) - 7;
    return key >= 34 && key <= 45 ? last[key - 34] : 0;
}
static int editCurve(Param &p, OfxInteract &i, const Event &e, OfxDrawContext &ctx,
                     unsigned &flags) {
    if (!dimensions(&p))
        return kOfxStatErrValue;
    auto lo = p.get(kOfxParamPropParametricRange)->real;
    auto hi = p.get(kOfxParamPropParametricRange, 1)->real;
    const int count = int(p.curves.size());
    const double w = std::max(1, e.w - 12), h = std::max(1, e.h - 26);
    auto at = [&](double x, double y) -> OfxPointD {
        return {6 + w * (x - lo) / (hi - lo), 6 + h * (y - lo) / (hi - lo)};
    };
    auto box = [&](double l, double b, double r, double t) {
        OfxPointD points[] = {{l, b}, {r, t}};
        drawing.draw(&ctx, kOfxDrawPrimitiveRectangle, points, 2);
    };
    bool tab = e.point[1] > h + 10;
    if (e.kind == 2 && tab) {
        i.curve = std::clamp(int(e.point[0] * count / e.w), 0, count - 1);
        i.selected = -1;
        flags = 1;
    }
    auto &curve = p.curves[i.curve];
    auto x = lo + (hi - lo) * std::clamp((e.point[0] - 6) / w, 0., 1.);
    auto y = lo + (hi - lo) * std::clamp((e.point[1] - 6) / h, 0., 1.);
    if (e.kind == 2 && !tab) {
        i.selected = -1;
        int n = 0;
        for (auto [key, value] : curve) {
            auto pos = at(key, value);
            if (std::hypot(pos.x - e.point[0], pos.y - e.point[1]) <= 6) {
                i.selected = n;
                break;
            }
            ++n;
        }
        if (i.selected < 0) {
            if (int status = setPoint(&p, i.curve, -1, x, y))
                return status;
            i.selected = int(std::distance(curve.begin(), curve.find(x)));
        }
        flags = 1;
    } else if (e.kind == 3 && unsigned(i.selected) < curve.size()) {
        if (int status = setPoint(&p, i.curve, i.selected, x, y))
            return status;
        i.selected = int(std::distance(curve.begin(), curve.find(x)));
        flags = 1;
    } else if (e.kind == 5 && (e.key == 35 || e.key == 2) && unsigned(i.selected) < curve.size()) {
        parametric.parametricParamDeleteControlPoint(&p, i.curve, i.selected);
        i.selected = -1;
        flags = 1;
    } else if (e.kind == 8 || e.kind == 1) {
        flags = 2;
        return kOfxStatOK;
    }
    ctx.style.colour = e.colours[5];
    box(0, 0, e.w, e.h);
    for (int n = 0; n < count; ++n) {
        ctx.style.colour = e.colours[n == i.curve ? 1 : 3];
        OfxPointD centre{(n + .5) * e.w / count, h + 13};
        auto label = p.text(kOfxPropLabel, n);
        auto fallback = std::to_string(n + 1);
        drawing.drawText(&ctx, *label ? label : fallback.c_str(), &centre,
                         kOfxDrawTextAlignmentCenterH);
        auto &c = p.curves[n];
        auto rgb = p.get(kOfxParamPropParametricUIColour, 3 * n + 2);
        if (rgb)
            ctx.style.colour = {float(p.get(kOfxParamPropParametricUIColour, 3 * n)->real),
                                float(p.get(kOfxParamPropParametricUIColour, 3 * n + 1)->real),
                                float(rgb->real), 1};
        vector<OfxPointD> line{at(lo, evaluate(c, lo))};
        for (auto [key, value] : c)
            if (key > lo && key < hi)
                line.push_back(at(key, value));
        line.push_back(at(hi, evaluate(c, hi)));
        drawing.draw(&ctx, kOfxDrawPrimitiveLineStrip, line.data(), int(line.size()));
        if (n == i.curve) {
            int k = 0;
            for (auto [key, value] : c) {
                auto pos = at(key, value);
                auto r = k++ == i.selected ? 4. : 2.;
                box(pos.x - r, pos.y - r, pos.x + r, pos.y + r);
            }
        }
    }
    return kOfxStatOK;
}
static int dispatch(OfxInteract &i, Fx &fx, const Event &e, unsigned &flags) {
    OfxDrawContext ctx(e);
    auto &s = fx.sample;
    auto &params = fx.controls.params;
    if (e.param != output && (!e.param || e.param > params.size()))
        return kOfxStatErrBadIndex;
    Param *p = e.param == output ? nullptr : &params[e.param - 1];
    if (p && p->kind == "Parametric")
        return editCurve(*p, i, e, ctx, flags);
    if (!i.created) {
        i.entry = p ? nullptr : entry(fx, kOfxImageEffectPluginPropOverlayInteractV2);
        if (!i.entry) {
            i.legacy = true;
            i.entry = p ? entry(*p, kOfxParamPropInteractV1)
                        : entry(fx, kOfxImageEffectPluginPropOverlayInteractV1);
        }
        if (!i.entry) {
            flags = 4;
            return kOfxStatOK;
        }
        i.set(kOfxInteractPropBitDepth, 8);
        i.set(kOfxInteractPropHasAlpha, 1);
        int status = i.action(kOfxActionDescribe);
        if (!success(status))
            return status;
        i.set(kOfxPropEffectInstance, static_cast<void *>(&fx));
        i.set(kOfxPropInstanceData, static_cast<void *>(nullptr));
        if (p) {
            i.set(kOfxPropName, p->name.c_str());
            p->put(kOfxParamPropInteractSize, {e.w, e.h});
        }
        i.put(kOfxInteractPropPixelScale, {e.pixel[0], e.pixel[1]});
        status = i.action(kOfxActionCreateInstance);
        if (!success(status))
            return status;
        i.created = true;
    }
    Props in;
    for (Props *a : {&in, static_cast<Props *>(&i)}) {
        a->put(kOfxInteractPropPixelScale, {e.pixel[0], e.pixel[1]});
        auto bg = e.colours[0], fg = e.colours[1];
        a->put(kOfxInteractPropBackgroundColour, {double(bg.r), double(bg.g), double(bg.b)});
        a->put(kOfxInteractPropSuggestedColour, {double(fg.r), double(fg.g), double(fg.b)});
    }
    in.set(kOfxPropTime, s.time);
    in.put(kOfxImageEffectPropRenderScale, {s.scale, s.scale});
    in.set(kOfxPropEffectInstance, static_cast<void *>(&fx));
    in.put(kOfxInteractPropPenPosition, {e.pen[0], e.pen[1]});
    in.put(kOfxInteractPropPenViewportPosition, {int(e.point[0]), int(e.point[1])});
    in.set(kOfxInteractPropPenPressure, e.kind == 2 || e.kind == 3 ? 1. : 0.);
    auto key = [&](int sym, const char *text, bool down) {
        in.set(kOfxPropKeySym, sym);
        in.set(kOfxPropKeyString, text);
        return i.action(down ? kOfxInteractActionKeyDown : kOfxInteractActionKeyUp, &in);
    };
    const int mods[] = {kOfxKey_Shift_L,
#ifdef __APPLE__
                        kOfxKey_Meta_L,
#else
                        kOfxKey_Control_L,
#endif
                        kOfxKey_Alt_L, kOfxKey_Control_L};
    unsigned modifiers = e.kind == 7 ? 0 : e.mods;
    for (unsigned j = 0; j < 4; ++j)
        if ((i.modifiers ^ modifiers) & (1u << j))
            key(mods[j], "", (modifiers & (1u << j)) != 0);
    i.modifiers = modifiers;
    // Hover is only sent when no button is held. An editor losing capture
    // (e.g. to another window) must not leave the plug-in dragging forever.
    if (i.captured && (e.kind == 1 || e.kind == 7 || e.kind == 2)) {
        in.set(kOfxInteractPropPenPressure, 0.);
        i.action(kOfxInteractActionPenUp, &in);
        i.captured = false;
        if (e.kind == 2)
            in.set(kOfxInteractPropPenPressure, 1.);
    }
    if (e.kind != 0 && e.kind != 8) {
        int status;
        if (e.kind == 5) {
            char text[2]{};
            int sym = keySymbol(e.key, e.mods & 1, text);
            status = key(sym, text, true);
            key(sym, text, false);
        } else {
            const char *names[] = {nullptr,
                                   kOfxInteractActionPenMotion,
                                   kOfxInteractActionPenDown,
                                   kOfxInteractActionPenMotion,
                                   kOfxInteractActionPenUp,
                                   nullptr,
                                   kOfxInteractActionGainFocus,
                                   kOfxInteractActionLoseFocus};
            status = i.action(names[e.kind], &in);
        }
        if (status == kOfxStatOK)
            flags |= 1;
        else if (!success(status) && status != kOfxStatFailed)
            return status;
    }
    if (!i.redraw && !flags && (e.kind == 1 || e.kind == 8)) {
        flags |= 2;
        return kOfxStatOK;
    }
    i.redraw = false;
    in.set(kOfxInteractPropDrawContext, static_cast<void *>(&ctx));
    int status = i.legacy ? legacyDraw(i, e, &in) : i.action(kOfxInteractActionDraw, &in);
    return success(status) ? kOfxStatOK : status;
}
extern "C" int ofx_interact(Module *m, uint64_t id, const Event *e, unsigned *flags) {
    auto &fx = m->instances.at(id);
    auto &interact = m->panels[id][{e->panel, e->param}];
    auto status = dispatch(interact, fx, *e, *flags);
    if (status != kOfxStatOK)
        return status;
    // A redraw or key event between motion and release must preserve
    // capture, otherwise the editor coalesces away the final pen-up.
    if (e->kind == 2)
        interact.captured = (*flags & 1) != 0;
    else if (e->kind == 4 || e->kind == 7 || e->kind == 1)
        interact.captured = false;
    if (interact.captured)
        *flags |= 8;
    Props in;
    in.set(kOfxPropTime, fx.sample.time);
    in.set(kOfxPropChangeReason, kOfxChangePluginEdited);
    in.put(kOfxImageEffectPropRenderScale, {fx.sample.scale, fx.sample.scale});
    vector<Param *> changed;
    for (auto &param : fx.controls.params)
        if (param.dirty)
            changed.push_back(&param);
    if (changed.empty())
        return kOfxStatOK;
    if (e->param != output)
        in.set(kOfxPropChangeReason, kOfxChangeUserEdited);
    int begin = call(m->plugin, kOfxActionBeginInstanceChanged, &fx, &in);
    if (!success(begin))
        return begin;
    for (auto p : changed) {
        in.set(kOfxPropType, kOfxTypeParameter);
        in.set(kOfxPropName, p->name.c_str());
        status = call(m->plugin, kOfxActionInstanceChanged, &fx, &in);
        if (!success(status))
            break;
    }
    int end = call(m->plugin, kOfxActionEndInstanceChanged, &fx, &in);
    if (!success(status))
        return status;
    return success(end) ? kOfxStatOK : end;
}
