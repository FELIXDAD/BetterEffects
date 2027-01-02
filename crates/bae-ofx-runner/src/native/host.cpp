// This translation unit alone sees the OFX ABI. All C++ objects stay in the helper.
#include "suites.hpp"
#include "ofxColour.h"

static Props hostProps;
static OfxHost host = {&hostProps, fetch};
static const char *depths[] = {kOfxBitDepthByte, kOfxBitDepthShort, kOfxBitDepthHalf,
                               kOfxBitDepthFloat};
static const char *contexts[] = {kOfxImageEffectContextFilter, kOfxImageEffectContextGeneral,
                                 kOfxImageEffectContextGenerator, kOfxImageEffectContextTransition};
static const char *channels[] = {kOfxImageComponentRGBA, kOfxImageComponentRGB,
                                 kOfxImageComponentAlpha};
static constexpr unsigned output = ~0u;

extern "C" OfxHost *ofx_host(unsigned gpu) {
    auto &h = hostProps;
    h.set(kOfxPropType, kOfxTypeImageEffectHost);
    h.set(kOfxPropName, "rimfx");
    h.set(kOfxPropLabel, "rimfx");
    h.put(kOfxPropAPIVersion, {1, 5, 1});
    h.put(kOfxPropVersion, {0, 2, 20});
    h.set(kOfxImageEffectHostPropIsBackground, 1);
    h.set(kOfxImageEffectPropColourManagementStyle, kOfxImageEffectColourManagementCore);
    h.set(kOfxImageEffectPropColourManagementAvailableConfigs, kOfxConfigIdentifier);
    h.set(kOfxImageEffectHostPropNativeOrigin, kOfxHostNativeOriginTopLeft);
    h.set(kOfxImageEffectPropCPURenderSupported, "true");
    h.set(kOfxImageEffectPropCudaRenderSupported, gpu & 1 ? "true" : "false");
    h.set(kOfxImageEffectPropCudaStreamSupported, gpu & 1 ? "true" : "false");
    h.set(kOfxImageEffectPropMetalRenderSupported, gpu & 2 ? "true" : "false");
    h.set(kOfxImageEffectPropOpenCLRenderSupported, gpu & 4 ? "true" : "false");
    h.set(kOfxImageEffectPropOpenCLSupported, "false");
    h.set(kOfxImageEffectPropOpenGLRenderSupported, gl.available() ? "true" : "false");
    h.set(kOfxImageEffectPropSupportsTiles, 0);
    h.set(kOfxImageEffectPropSupportsOverlays, 1);
    h.set(kOfxImageEffectPropSupportsMultiResolution, 1);
    h.set(kOfxImageEffectPropTemporalClipAccess, 1);
    h.set(kOfxImageEffectPropSupportsMultipleClipDepths, 1);
    h.set(kOfxImageEffectPropSupportsMultipleClipPARs, 0);
    h.set(kOfxParamHostPropSupportsCustomInteract, int(gl.available()));
    h.set(kOfxParamHostPropSupportsParametricAnimation, 0);
    h.set(kOfxParamHostPropSupportsStringAnimation, 0);
    h.set(kOfxParamHostPropSupportsCustomAnimation, 0);
    h.set(kOfxParamHostPropSupportsChoiceAnimation, 1);
    h.set(kOfxParamHostPropSupportsBooleanAnimation, 1);
    h.set(kOfxParamHostPropSupportsStrChoice, 1);
    setMany(&h, kOfxImageEffectPropSupportedContexts, 4, contexts);
    setMany(&h, kOfxImageEffectPropSupportedPixelDepths, 4, depths);
    setMany(&h, kOfxImageEffectPropSupportedComponents, 3, channels);
    return &host;
}
static bool success(int status) { return status == kOfxStatOK || status == kOfxStatReplyDefault; }
static int call(OfxPlugin *p, const char *action, Fx *fx = nullptr, Props *in = nullptr,
                Props *out = nullptr) {
    try {
        return p->mainEntry(action, fx, in, out);
    } catch (...) {
        diagnostic = string("Exception during ") + action;
        return kOfxStatErrFatal;
    }
}

struct Module {
    OfxPlugin *plugin;
    Fx descriptor;
    bool loaded = false;
    unsigned accelerator = 0;
    std::map<uint64_t, Fx> instances;
    std::map<uint64_t, std::map<std::pair<uint64_t, unsigned>, OfxInteract>> panels;
    explicit Module(OfxPlugin *p) : plugin(p) {}
    void forget(uint64_t id) {
        auto it = instances.find(id);
        if (it == instances.end())
            return;
        panels.erase(id);
        if (it->second.created)
            call(plugin, kOfxActionDestroyInstance, &it->second);
        instances.erase(it);
    }
    ~Module() {
        while (!instances.empty())
            forget(instances.begin()->first);
        if (loaded)
            call(plugin, kOfxActionUnload);
    }
};

#include "interact.hpp"

struct Description {
    const char *id, *label, *context, *group;
    unsigned major, minor, count;
    int depth, overlay;
    unsigned accelerator;
    int cpu;
};
extern "C" const char *ofx_reason() { return diagnostic.c_str(); }
extern "C" void ofx_close(Module *m) { delete m; }
extern "C" void ofx_forget(Module *m, uint64_t id) { m->forget(id); }
extern "C" Module *ofx_open(OfxPlugin *p, const char *path, Description *out) {
    diagnostic.clear();
    auto fail = [](const char *why, int code = 0) -> Module * {
        diagnostic = string(why) + (code ? " (" + std::to_string(code) + ")" : "") +
                     (diagnostic.empty() ? "" : ": " + diagnostic);
        return nullptr;
    };
    if (!p || !p->pluginApi || std::strcmp(p->pluginApi, kOfxImageEffectPluginApi) ||
        p->apiVersion != 1 || !p->pluginIdentifier || !p->mainEntry || !p->setHost)
        return fail("Unsupported OpenFX API");
    auto m = std::make_unique<Module>(p);
    p->setHost(&host);
    int status = call(p, kOfxActionLoad);
    if (!success(status))
        return fail("Plugin declined Load on rimfx", status);
    m->loaded = true;
    auto &d = m->descriptor;
    d.set(kOfxPropName, p->pluginIdentifier);
    d.set(kOfxPropType, kOfxTypeImageEffect);
    d.set(kOfxPluginPropFilePath, path);
    d.set(kOfxImageEffectPropPluginHandle, static_cast<void *>(p));
    d.set(kOfxImageEffectPropCPURenderSupported, "true");
    d.set(kOfxImageEffectPropColourManagementStyle, kOfxImageEffectColourManagementNone);
    d.set(kOfxImageEffectPropSupportsTiles, 1);
    d.set(kOfxImageEffectPropSupportsMultiResolution, 1);
    status = call(p, kOfxActionDescribe, &d);
    if (!success(status))
        return fail("OpenFX Describe failed", status);
    bool legacy = d.has(kOfxImageEffectPropOpenGLRenderSupported, "needed");
    bool cpu = d.has(kOfxImageEffectPropCPURenderSupported, "true") && !legacy;
    if (!legacy && d.has(kOfxImageEffectPropSupportedPixelDepths, kOfxBitDepthFloat)) {
        auto accepts = [&](const char *name) {
            return hostProps.has(name, "true") && d.has(name, "true");
        };
        if (accepts(kOfxImageEffectPropMetalRenderSupported))
            m->accelerator = 2;
        else if (accepts(kOfxImageEffectPropCudaRenderSupported))
            m->accelerator = 1;
        else if (accepts(kOfxImageEffectPropOpenCLRenderSupported))
            m->accelerator = 4;
    }
    if (!cpu && !m->accelerator &&
        !((legacy || d.has(kOfxImageEffectPropOpenGLRenderSupported, "true")) && gl.available()))
        return fail("GPU rendering required");
    if (d.has(kOfxImageEffectPropColourManagementStyle, kOfxImageEffectColourManagementFull) ||
        d.has(kOfxImageEffectPropColourManagementStyle, kOfxImageEffectColourManagementOCIO)) {
        d.set(kOfxImageEffectPropColourManagementStyle, kOfxImageEffectColourManagementCore);
    }
    d.set(kOfxImageEffectPropColourManagementConfig, kOfxConfigIdentifier);
    const char *context = nullptr;
    for (auto c : contexts)
        if (d.has(kOfxImageEffectPropSupportedContexts, c)) {
            context = c;
            break;
        }
    if (!context)
        return fail("No supported OpenFX context");
    Props in;
    d.set(kOfxImageEffectPropContext, context);
    in.set(kOfxImageEffectPropContext, context);
    status = call(p, kOfxImageEffectActionDescribeInContext, &d, &in);
    if (!success(status))
        return fail("OpenFX DescribeInContext failed", status);
    for (auto &param : d.controls.params) {
        if (param.kind == "Parametric") {
            if (!dimensions(&param))
                return fail("Invalid parametric curve range or dimension");
            storeCurves(param);
            param.dirty = false;
            param.set(kOfxParamPropAnimates, 0);
            continue;
        }
        if (!param.textual)
            continue;
        if (auto value = param.get(kOfxParamPropDefault))
            param.value = value->text;
    }
    if (!d.controls.layout())
        return fail("Cyclic or excessively deep OpenFX parameter group");
    int depth = -1;
    for (int i = 0; i < 4; i++)
        if (d.has(kOfxImageEffectPropSupportedPixelDepths, depths[i]))
            depth = i;
    if (depth < 0)
        return fail("No supported pixel depth");
    d.depth = depth;
    bool hasOutput = false, source = false;
    for (auto &c : d.clips) {
        if (c.name == "Output") {
            c.port = output;
            hasOutput = true;
        } else if (c.name == "Source" || c.name == "SourceFrom") {
            c.port = 0;
            source = true;
        } else {
            auto &param = d.controls.params.emplace_back();
            param.kind = "Layer";
            param.name = c.name;
            param.count = 0;
            param.set(kOfxPropLabel, c.text(kOfxPropLabel));
            c.port = unsigned(d.controls.params.size());
        }
        const char *format = nullptr;
        for (auto name : channels)
            if (c.has(kOfxImageEffectPropSupportedComponents, name)) {
                format = name;
                break;
            }
        if (!format)
            return fail("No supported components");
        if (m->accelerator && std::strcmp(format, kOfxImageComponentRGBA)) {
            if (!cpu)
                return fail("GPU requires float RGBA clips");
            m->accelerator = 0;
        }
        c.set(kOfxImageEffectPropComponents, format);
        c.set(kOfxImageEffectPropPixelDepth, depths[depth]);
    }
    if (!hasOutput || (!source && !std::strcmp(context, kOfxImageEffectContextFilter)))
        return fail("Missing required clips");
    *out = {p->pluginIdentifier,
            d.text(kOfxPropLabel, 0, p->pluginIdentifier),
            context + std::strlen("OfxImageEffectContext"),
            d.text(kOfxImageEffectPluginPropGrouping),
            p->pluginVersionMajor,
            p->pluginVersionMinor,
            unsigned(d.controls.params.size()),
            depth,
            entry(d, kOfxImageEffectPluginPropOverlayInteractV2) ||
                (entry(d, kOfxImageEffectPluginPropOverlayInteractV1) && gl.available()),
            m->accelerator,
            int(cpu)};
    return m.release();
}

struct Definition {
    const char *name, *label, *kind, *parent, *text, *coord;
    size_t length;
    double values[4], lo, hi, min, max;
    int enabled, hidden, animate, width, height;
};
extern "C" void ofx_param(Module *m, unsigned i, Definition *out) {
    auto &p = m->descriptor.controls.params.at(i);
    auto value = [&](const char *key, double fallback, int j = 0) {
        auto v = p.get(key, j);
        return !v ? fallback : (p.integral ? v->integer : v->real);
    };
    double low = p.integral ? -2147483648.0 : -1e30, high = p.integral ? 2147483647. : 1e30;
    out->name = p.name.c_str();
    out->label = p.text(kOfxPropLabel);
    out->kind = p.kind.c_str();
    out->parent = p.text(kOfxParamPropParent);
    out->coord = p.text(kOfxParamPropDefaultCoordinateSystem);
    out->text = p.value.c_str();
    out->length = p.value.size();
    for (int j = 0; j < 4; ++j)
        out->values[j] = value(kOfxParamPropDefault, 0, j);
    out->lo = value(kOfxParamPropMin, low);
    out->hi = value(kOfxParamPropMax, high);
    out->min = value(kOfxParamPropDisplayMin, std::max(0., out->lo));
    out->max = value(kOfxParamPropDisplayMax, std::min(100., out->hi));
    out->enabled = p.number(kOfxParamPropEnabled, 1);
    out->hidden = p.number(kOfxParamPropSecret, 0);
    out->animate = p.number(kOfxParamPropAnimates, 0);
    if (p.kind == "Parametric" || entry(p, kOfxParamPropInteractV1)) {
        auto size = [&](int dim, int fallback) {
            auto pref = p.get(kOfxParamPropInteractPreferedSize, dim);
            auto min = p.get(kOfxParamPropInteractMinimumSize, dim);
            return std::clamp(std::max(pref ? pref->integer : fallback, min ? min->integer : 0), 8,
                              4096);
        };
        out->width = size(0, 200);
        out->height = size(1, 128);
    }
}
extern "C" const char *ofx_choice(Module *m, unsigned i, int j, int key) {
    auto &p = m->descriptor.controls.params.at(i);
    return p.text(key ? kOfxParamPropChoiceEnum : kOfxParamPropChoiceOption, j, nullptr);
}
extern "C" const char *ofx_menu_item(Module *m, uint64_t id, unsigned i, int j, int *order,
                                     const char **key) {
    auto &p = m->instances.at(id).controls.params.at(i);
    auto position = p.get(kOfxParamPropChoiceOrder, j);
    *order = position ? position->integer : j;
    *key = p.kind == "StrChoice" ? p.text(kOfxParamPropChoiceEnum, j, nullptr) : nullptr;
    return p.text(kOfxParamPropChoiceOption, j, nullptr);
}
struct Value {
    double numbers[4];
    const char *text;
    size_t length;
    int present;
    const void *track;
    const double *times;
    unsigned nkeys;
};
struct Plan {
    int rect[4];
    int roi[4];
    unsigned count;
    unsigned ports[256];
    double frames[256];
};

static void configure(Fx &f, Sample s, const Value *values) {
    f.sample = s;
    f.set(kOfxPropType, kOfxTypeImageEffectInstance);
    f.set(kOfxImageEffectPropProjectPixelAspectRatio, s.par);
    f.set(kOfxImageEffectPropFrameRate, s.rate);
    f.set(kOfxImageEffectInstancePropEffectDuration, s.duration);
    f.put(kOfxImageEffectPropProjectSize, {s.width * s.par, double(s.height)});
    f.put(kOfxImageEffectPropProjectExtent, {s.width * s.par, double(s.height)});
    f.put(kOfxImageEffectPropProjectOffset, {0., 0.});
    for (auto &c : f.clips) {
        bool connected = c.port == 0 || c.port == output || values[c.port - 1].present;
        c.set(kOfxImageClipPropConnected, int(connected));
        c.set(kOfxImagePropPixelAspectRatio, s.par);
        c.set(kOfxImageClipPropColourspace,
              s.linear ? kOfxColourspaceOfxSceneLinear : kOfxColourspaceOfxDisplaySdr);
        c.set(kOfxImageEffectPropFrameRate, s.rate);
        c.set(kOfxImageEffectPropUnmappedFrameRate, s.rate);
        c.put(kOfxImageEffectPropFrameRange, {0., std::max(0., s.duration - 1)});
        c.put(kOfxImageEffectPropUnmappedFrameRange, {0., std::max(0., s.duration - 1)});
        c.set(kOfxImageClipPropUnmappedPixelDepth, depths[s.sourceDepth]);
        const auto *requested = depths[s.sourceDepth];
        c.set(kOfxImageEffectPropPixelDepth,
              f.has(kOfxImageEffectPropSupportedPixelDepths, requested) ? requested
                                                                        : depths[f.depth]);
        c.set(kOfxImageClipPropUnmappedComponents, c.text(kOfxImageEffectPropComponents));
        // The common image runner transports straight ARGB, even on a premultiplied GPU surface.
        c.set(kOfxImageEffectPropPreMultiplication, kOfxImageUnPreMultiplied);
        c.set(kOfxImageClipPropFieldOrder, kOfxImageFieldNone);
        c.rod = {0., 0., s.width * s.par, double(s.height)};
    }
}
static void setRect(int *dst, const Props &p, const char *key, Sample s) {
    if (!p.get(key, 3))
        return;
    auto pixel = [&](int i) {
        double v = p.get(key, i)->real;
        if (!std::isfinite(v))
            v = 0;
        return std::clamp(((i % 2) ? s.height - v : v / s.par) * s.scale, -1e7, 1e7);
    };
    dst[0] = int(std::floor(pixel(0)));
    dst[1] = int(std::floor(pixel(3)));
    dst[2] = int(std::ceil(pixel(2)));
    dst[3] = int(std::ceil(pixel(1)));
}
// The mapping belongs to one synchronous request. A later Unmap or Forget may
// run after an error in any action, so never leave its flag in the instance.
struct ResetCancel {
    Fx &fx;
    ~ResetCancel() { fx.sample.cancel = nullptr; }
};

extern "C" int ofx_prepare(Module *m, uint64_t id, const Sample *sample, const Value *values,
                           Plan *plan) {
    auto &f = m->instances.try_emplace(id, m->descriptor).first->second;
    auto s = *sample;
    const bool changedTime = !s.edited && f.sample.time != s.time;
    configure(f, s, values);
    ResetCancel reset{f};
    Props in, out;
    in.set(kOfxPropTime, s.time);
    in.put(kOfxImageEffectPropRenderScale, {s.scale, s.scale});
    in.set(kOfxPropChangeReason, changedTime ? kOfxChangeTime : kOfxChangeUserEdited);
    vector<Param *> changes;
    const auto *first = values;
    for (auto &p : f.controls.params) {
        const auto &v = *values++;
        p.dirty = false;
        p.current = s.time;
        p.height = s.height;
        p.par = s.par;
        p.scale = s.scale;
        p.track = v.track;
        p.times = v.times;
        p.nkeys = v.nkeys;
        p.set(kOfxParamPropIsAnimating, int(v.track != nullptr));
        p.set(kOfxPropType, kOfxTypeParameterInstance);
        if (!p.count)
            continue;
        bool changed = false;
        if (p.textual) {
            const auto index = static_cast<size_t>(values - first - 1);
            string str =
                v.text ? string(v.text, v.length) : m->descriptor.controls.params[index].value;
            changed = str != p.value;
            if (changed && p.kind == "Parametric" && !loadCurves(p, str))
                return kOfxStatErrValue;
            p.value = std::move(str);
        } else
            for (int j = 0; j < p.count; ++j) {
                auto d = p.get(kOfxParamPropDefault, j);
                double a = v.present ? v.numbers[j] : !d ? 0 : p.integral ? d->integer : d->real;
                if (v.present)
                    a = p.convert(j, a);
                else if (p.has(kOfxParamPropDefaultCoordinateSystem,
                               kOfxParamCoordinatesNormalised))
                    a *= j == 0 ? s.width * s.par : s.height;
                changed |= p.values[j] != a;
                p.values[j] = a;
            }
        if (changed)
            changes.push_back(&p);
    }
    auto invoke = [&](const char *a, Props *args, Props *result) {
        return call(m->plugin, a, &f, args, result);
    };
    if (!f.created) {
        f.set(kOfxPropInstanceData, static_cast<void *>(nullptr));
        int status = invoke(kOfxActionCreateInstance, nullptr, nullptr);
        if (!success(status))
            return status;
        f.created = true;
        changes.clear();
    }
    if (s.edited) {
        if (s.edited > f.controls.params.size())
            return kOfxStatErrBadIndex;
        changes = {&f.controls.params[s.edited - 1]};
    }
    if (!changes.empty()) {
        PendingDialog dialog;
        int status = invoke(kOfxActionBeginInstanceChanged, &in, nullptr);
        if (!success(status))
            return status;
        for (auto p : changes) {
            in.set(kOfxPropType, kOfxTypeParameter);
            in.set(kOfxPropName, p->name.c_str());
            pending = s.edited ? &dialog : nullptr;
            status = invoke(kOfxActionInstanceChanged, &in, nullptr);
            pending = nullptr;
            if (!success(status))
                break;
        }
        int end = invoke(kOfxActionEndInstanceChanged, &in, nullptr);
        if (!success(status))
            return status;
        if (!success(end))
            return end;
        if (dialog.requested) {
            // The opaque argument is the sole handle for this suite action.
            try {
                status = m->plugin->mainEntry(kOfxActionDialog, dialog.data, nullptr, nullptr);
            } catch (...) {
                return kOfxStatErrFatal;
            }
            if (!success(status))
                return status;
        }
    }
    if (s.edited) {
        int sync = invoke(kOfxActionSyncPrivateData, nullptr, nullptr);
        if (!success(sync))
            return sync;
    }
    int status = invoke(kOfxImageEffectActionGetClipPreferences, nullptr, &out);
    if (!success(status))
        return status;
    for (auto &c : f.clips) {
        for (auto prefix : {"OfxImageClipPropComponents_", "OfxImageClipPropDepth_"}) {
            auto key = string(prefix) + c.name;
            auto val = out.get(key.c_str());
            if (!val)
                continue;
            if (prefix[16] == 'C') {
                if (!c.has(kOfxImageEffectPropSupportedComponents, val->text.c_str()))
                    return kOfxStatErrUnsupported;
                c.set(kOfxImageEffectPropComponents, val->text.c_str());
            } else {
                if (!f.has(kOfxImageEffectPropSupportedPixelDepths, val->text.c_str()))
                    return kOfxStatErrUnsupported;
                c.set(kOfxImageEffectPropPixelDepth, val->text.c_str());
            }
        }
    }
    if (auto mode = out.get(kOfxImageEffectPropPreMultiplication)) {
        for (auto &clip : f.clips)
            if (clip.port == output)
                clip.set(kOfxImageEffectPropPreMultiplication, mode->text.c_str());
    }
    if (!f.has(kOfxImageEffectPropColourManagementStyle, kOfxImageEffectColourManagementNone)) {
        out = {};
        status = invoke(kOfxImageEffectActionGetOutputColourspace, &in, &out);
        if (!success(status))
            return status;
        const char *space = out.text(kOfxImageClipPropColourspace);
        if (*space && std::strcmp(space, "OfxColourspace_Source") &&
            std::strcmp(space,
                        s.linear ? kOfxColourspaceOfxSceneLinear : kOfxColourspaceOfxDisplaySdr)) {
            diagnostic = string("Unsupported output colourspace ") + space;
            return kOfxStatErrMissingHostFeature;
        }
    }
    if (!plan)
        return kOfxStatOK;
    out = {};
    status = invoke(kOfxImageEffectActionGetRegionOfDefinition, &in, &out);
    if (!success(status))
        return status;
    if (status == kOfxStatOK)
        setRect(plan->rect, out, kOfxImageEffectPropRegionOfDefinition, s);
    in.put(kOfxImageEffectPropRegionOfInterest, {0., 0., s.width * s.par, double(s.height)});
    out = {};
    status = invoke(kOfxImageEffectActionGetRegionsOfInterest, &in, &out);
    if (!success(status))
        return status;
    if (status == kOfxStatOK)
        setRect(plan->roi, out, "OfxImageClipPropRoI_Source", s);
    out = {};
    status = invoke(kOfxImageEffectActionGetFramesNeeded, &in, &out);
    if (!success(status))
        return status;
    for (auto &c : f.clips) {
        if (c.port == output || !c.number(kOfxImageClipPropConnected))
            continue;
        auto name = "OfxImageClipPropFrameRange_" + c.name;
        for (int i = 0; out.get(name.c_str(), i + 1); i += 2) {
            double lo = out.get(name.c_str(), i)->real, hi = out.get(name.c_str(), i + 1)->real;
            if (!std::isfinite(lo) || !std::isfinite(hi) || hi < lo || hi - lo > 255 ||
                std::abs(lo) > 1e12)
                return kOfxStatErrValue;
            for (double t = lo; t <= hi; t += 1.) {
                if (c.port == 0 && t == s.time)
                    continue;
                if (plan->count >= 256)
                    return kOfxStatErrMemory;
                plan->ports[plan->count] = c.port;
                plan->frames[plan->count++] = t;
            }
        }
    }
    return kOfxStatOK;
}
extern "C" int ofx_output_alpha(Module *m, uint64_t id) {
    for (auto &c : m->instances.at(id).clips)
        if (c.port == output) {
            if (c.has(kOfxImageEffectPropPreMultiplication, kOfxImagePreMultiplied))
                return 1;
            if (c.has(kOfxImageEffectPropPreMultiplication, kOfxImageOpaque))
                return 2;
        }
    return 0;
}
extern "C" int ofx_channels(Module *m, uint64_t id, unsigned port, int *depth) {
    for (auto &c : m->instances.at(id).clips)
        if (c.port == port) {
            for (int i = 0; i < 4; ++i)
                if (c.has(kOfxImageEffectPropPixelDepth, depths[i]))
                    *depth = i;
            auto t = c.text(kOfxImageEffectPropComponents);
            return !std::strcmp(t, kOfxImageComponentAlpha) ? 1
                   : !std::strcmp(t, kOfxImageComponentRGB) ? 3
                                                            : 4;
        }
    return 0;
}
// An identity may refer to a different input or time. Our planes use BAE's top-left
// origins but point to the bottom row. Only copy matching negotiated formats.
static bool copyIdentity(Fx &f, const Plane *planes, unsigned n, const Props &identity) {
    if (!n || planes[n - 1].port != output)
        return false;
    const Plane &dst = planes[n - 1];
    const auto *when = identity.get(kOfxPropTime);
    auto time = when ? when->real : f.sample.time;
    auto clip = [&](const string &name) -> const Clip * {
        for (auto &c : f.clips)
            if (c.name == name)
                return &c;
        return nullptr;
    };
    auto from = clip(identity.text(kOfxPropName)), to = clip("Output");
    if (!from || !to || from == to)
        return false;
    for (auto key : {kOfxImageEffectPropComponents, kOfxImageEffectPropPreMultiplication,
                     kOfxImageEffectPropPixelDepth})
        if (std::strcmp(from->text(key), to->text(key)))
            return false;
    for (unsigned i = 0; i + 1 < n; ++i) {
        const auto &src = planes[i];
        if (src.port != from->port || std::abs(src.time - time) > 1e-6)
            continue;
        int64_t x = int64_t(dst.x) - src.x, y = int64_t(dst.y) - src.y;
        if (x < 0 || y < 0 || x + dst.w > src.w || y + dst.h > src.h)
            return false;
        const auto *start = src.data + (src.h - y - dst.h) * src.stride + x * (-src.stride / src.w);
        for (int64_t row = 0; row < dst.h; ++row)
            std::memcpy(dst.data + row * dst.stride, start + row * src.stride, -dst.stride);
        return true;
    }
    return false;
}
extern "C" int ofx_render(Module *m, uint64_t id, const Plane *planes, unsigned n,
                          const unsigned char *cancel, void *queue) {
    auto &f = m->instances.at(id);
    f.sample.cancel = cancel;
    ResetCancel reset{f};
    auto s = f.sample;
    Props in, seq, identity;
    const int height = int(std::round(s.height * s.scale));
    in.set(kOfxPropTime, s.time);
    in.set(kOfxImageEffectPropFieldToRender, kOfxImageFieldNone);
    in.put(kOfxImageEffectPropRenderScale, {s.scale, s.scale});
    in.set(kOfxImageEffectPropSequentialRenderStatus, 0);
    in.set(kOfxImageEffectPropInteractiveRenderStatus, 0);
    for (auto key : {kOfxImageEffectPropOpenGLEnabled, kOfxImageEffectPropCudaEnabled,
                     kOfxImageEffectPropMetalEnabled, kOfxImageEffectPropOpenCLEnabled})
        in.set(key, 0);
    Surface surface;
    if (queue) {
        switch (m->accelerator) {
        case 1:
            in.set(kOfxImageEffectPropCudaEnabled, 1);
            if (f.has(kOfxImageEffectPropCudaStreamSupported, "true"))
                in.set(kOfxImageEffectPropCudaStream, queue);
            break;
        case 2:
            in.set(kOfxImageEffectPropMetalEnabled, 1);
            in.set(kOfxImageEffectPropMetalCommandQueue, queue);
            break;
        case 4:
            in.set(kOfxImageEffectPropOpenCLEnabled, 1);
            in.set(kOfxImageEffectPropOpenCLCommandQueue, queue);
            break;
        default:
            return kOfxStatErrMissingHostFeature;
        }
    }
    bool useGL = !queue && gl.available() &&
                 (f.has(kOfxImageEffectPropOpenGLRenderSupported, "true") ||
                  f.has(kOfxImageEffectPropOpenGLRenderSupported, "needed"));
    int targetDepth = 0;
    for (auto &clip : f.clips) {
        clip.images.clear();
        for (unsigned i = 0; i < n; ++i) {
            auto &p = planes[i];
            if (p.port != clip.port || p.w <= 0 || p.h <= 0)
                continue;
            auto &im = clip.images.emplace_back();
            im.time = p.time;
            im.set(kOfxPropType, kOfxTypeImage);
            im.set(kOfxImagePropData, static_cast<void *>(p.data));
            im.set(kOfxImagePropRowBytes, p.stride);
            im.set(kOfxImagePropPixelAspectRatio, s.par);
            im.set(kOfxImagePropField, kOfxImageFieldNone);
            im.set(kOfxImagePropUniqueIdentifier,
                   (std::to_string(id) + "-" + std::to_string(i) + "-" + std::to_string(p.time))
                       .c_str());
            im.put(kOfxImageEffectPropRenderScale, {s.scale, s.scale});
            for (auto key : {kOfxImageEffectPropComponents, kOfxImageEffectPropPixelDepth,
                             kOfxImageEffectPropPreMultiplication})
                im.set(key, clip.text(key));
            int y = height - p.y - p.h;
            if (useGL) {
                int depth = 0;
                if (ofx_channels(m, id, p.port, &depth) != 4 ||
                    (f.get(kOfxOpenGLPropPixelDepth) &&
                     !f.has(kOfxOpenGLPropPixelDepth, depths[depth])))
                    return kOfxStatErrMissingHostFeature;
                const auto tex =
                    surface.upload(p.w, p.h, depth, p.port == output ? nullptr : p.data, p.stride);
                if (!tex)
                    return kOfxStatGLOutOfMemory;
                im.set(kOfxImageEffectPropOpenGLTextureIndex, int(tex));
                im.set(kOfxImageEffectPropOpenGLTextureTarget, int(GL::texture));
                if (p.port == output) {
                    const double matrix[] = {1., 0., 0., 0., 1., 0., -double(p.x), -double(y), 1.};
                    if (!surface.target(tex, p.w, p.h, matrix))
                        return kOfxStatGLRenderFailed;
                    targetDepth = depth;
                }
            }
            im.put(kOfxImagePropBounds, {p.x, y, p.x + p.w, y + p.h});
            im.put(kOfxImagePropRegionOfDefinition, {p.x, y, p.x + p.w, y + p.h});
            if (p.port == output)
                in.put(kOfxImageEffectPropRenderWindow, {p.x, y, p.x + p.w, y + p.h});
        }
    }
    if (useGL) {
        in.set(kOfxImageEffectPropOpenGLEnabled, 1);
        int attached = call(m->plugin, kOfxActionOpenGLContextAttached, &f);
        if (!success(attached))
            return attached;
    }
    bool rendered = false;
    seq = in;
    seq.put(kOfxImageEffectPropFrameRange, {s.time, s.time});
    seq.set(kOfxImageEffectPropFrameStep, 1.);
    seq.set(kOfxPropIsInteractive, 0);
    int status = call(m->plugin, kOfxImageEffectActionBeginSequenceRender, &f, &seq);
    if (success(status)) {
        status = call(m->plugin, kOfxImageEffectActionIsIdentity, &f, &in, &identity);
        if ((status == kOfxStatOK &&
             (queue || planes[n - 1].stride > 0 || !copyIdentity(f, planes, n, identity))) ||
            status == kOfxStatReplyDefault || status == kOfxStatFailed) {
            rendered = true;
            status = call(m->plugin, kOfxImageEffectActionRender, &f, &in);
        }
        int end = call(m->plugin, kOfxImageEffectActionEndSequenceRender, &f, &seq);
        if (status == kOfxStatOK && !success(end))
            status = end;
    }
    if (useGL) {
        if (status == kOfxStatOK && rendered && n) {
            auto &dst = planes[n - 1];
            vector<unsigned char> data(size_t(-dst.stride) * dst.h);
            surface.read(dst.w, dst.h, targetDepth, data.data());
            for (int64_t j = 0; j < dst.h; ++j)
                std::memcpy(dst.data + j * dst.stride, data.data() - j * dst.stride, -dst.stride);
        }
        int detached = call(m->plugin, kOfxActionOpenGLContextDetached, &f);
        if (status == kOfxStatOK && !success(detached))
            status = detached;
    }
    for (auto &c : f.clips)
        c.images.clear();
    return status;
}

struct Update {
    const char *label, *kind, *text;
    size_t length;
    double values[4];
    int dirty, disabled, hidden;
};
extern "C" void ofx_update(Module *m, uint64_t id, unsigned i, Update *o) {
    auto &p = m->instances.at(id).controls.params.at(i);
    o->label = p.text(kOfxPropLabel);
    o->kind = p.kind.c_str();
    if (p.dirty && p.kind == "Parametric")
        storeCurves(p);
    o->text = p.value.c_str();
    o->length = p.value.size();
    o->dirty = p.dirty;
    o->disabled = !p.number(kOfxParamPropEnabled, 1);
    o->hidden = p.number(kOfxParamPropSecret, 0);
    std::copy(p.values.begin(), p.values.end(), o->values);
    if (p.has(kOfxParamPropDoubleType, kOfxParamDoubleTypeXYAbsolute)) {
        o->values[0] /= p.par;
        o->values[1] = p.height - o->values[1];
    }
}
