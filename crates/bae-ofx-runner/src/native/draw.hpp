#pragma once
#include "ofxDrawSuite.h"
#include "ofxKeySyms.h"

struct Event {
    uint64_t panel;
    unsigned param, kind, key, mods;
    int w, h;
    double point[2], pen[2], pixel[2], projection[9];
    OfxRGBAColourF colours[7];
    void *sink;
};
struct Style {
    OfxRGBAColourF colour;
    float width;
    int pattern;
};
extern "C" void ofx_draw(void *, const Style *, int, const OfxPointD *, int, const char *);
struct OfxDrawContext {
    const Event &event;
    Style style;
    explicit OfxDrawContext(const Event &e) : event(e), style{e.colours[1], 1, 0} {}
};
static OfxDrawSuiteV1 drawing = {
    [](OfxDrawContext *ctx, OfxStandardColour key, OfxRGBAColourF *colour) {
        if (!ctx)
            return kOfxStatFailed;
        if (!colour || unsigned(key) > 6)
            return kOfxStatErrValue;
        *colour = ctx->event.colours[key];
        return kOfxStatOK;
    },
    [](OfxDrawContext *ctx, const OfxRGBAColourF *colour) {
        if (!ctx)
            return kOfxStatFailed;
        if (!colour)
            return kOfxStatErrValue;
        ctx->style.colour = *colour;
        return kOfxStatOK;
    },
    [](OfxDrawContext *ctx, float width) {
        if (!ctx)
            return kOfxStatFailed;
        if (!(width > 0) || !std::isfinite(width))
            return kOfxStatErrValue;
        ctx->style.width = width;
        return kOfxStatOK;
    },
    [](OfxDrawContext *ctx, OfxDrawLineStipplePattern pattern) {
        if (!ctx)
            return kOfxStatFailed;
        if (unsigned(pattern) > 4)
            return kOfxStatErrValue;
        ctx->style.pattern = pattern;
        return kOfxStatOK;
    },
    [](OfxDrawContext *ctx, OfxDrawPrimitive primitive, const OfxPointD *points, int n) {
        if (!ctx)
            return kOfxStatFailed;
        if (!points || n < 2 || n > 65536 || unsigned(primitive) > 5 ||
            (primitive == kOfxDrawPrimitiveLines && n % 2) ||
            (primitive == kOfxDrawPrimitivePolygon && n < 3) ||
            ((primitive == kOfxDrawPrimitiveRectangle || primitive == kOfxDrawPrimitiveEllipse) &&
             n != 2))
            return kOfxStatErrValue;
        for (int i = 0; i < n; ++i)
            if (!std::isfinite(points[i].x) || !std::isfinite(points[i].y))
                return kOfxStatErrValue;
        ofx_draw(ctx->event.sink, &ctx->style, primitive, points, n, nullptr);
        return kOfxStatOK;
    },
    [](OfxDrawContext *ctx, const char *text, const OfxPointD *pos, int align) {
        if (!ctx)
            return kOfxStatFailed;
        if (!text || !pos || !std::isfinite(pos->x) || !std::isfinite(pos->y))
            return kOfxStatErrValue;
        ofx_draw(ctx->event.sink, &ctx->style, align, pos, 1, text);
        return kOfxStatOK;
    },
};

struct OfxInteract : Props {
    OfxPluginEntryPoint *entry = nullptr;
    bool created = false, redraw = false, legacy = false;
    bool captured = false;
    unsigned modifiers = 0;
    int curve = 0, selected = -1;
    int action(const char *action, Props *in = nullptr) {
        try {
            return entry(action, this, in, nullptr);
        } catch (...) {
            return kOfxStatErrFatal;
        }
    }
    ~OfxInteract() {
        if (created)
            action(kOfxActionDestroyInstance);
    }
};
static OfxInteractSuiteV1 interaction = {
    [](OfxInteract *i) {
        // With an offscreen surface the completed buffer is collected after Draw.
        if (!i)
            return kOfxStatErrBadHandle;
        return i->legacy ? kOfxStatOK : kOfxStatErrMissingHostFeature;
    },
    [](OfxInteract *i) {
        if (!i)
            return kOfxStatErrBadHandle;
        i->redraw = true;
        return kOfxStatOK;
    },
    propertiesOf<OfxInteract>,
};
static OfxPluginEntryPoint *entry(const Props &p, const char *property) {
    auto slot = p.get(property);
    return slot ? reinterpret_cast<OfxPluginEntryPoint *>(slot->ptr) : nullptr;
}
