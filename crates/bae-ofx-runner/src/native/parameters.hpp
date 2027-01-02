#pragma once
#include "properties.hpp"
#include "ofxParametricParam.h"

extern "C" int ofx_track_value(const void *, double, double *);
struct OfxParamStruct : Props {
    bool dirty = false;
    const void *track = nullptr;
    unsigned nkeys = 0;
    const double *times = nullptr;
    double current = 0, scale = 1, par = 1, height = 0;
    double convert(int j, double v) const {
        if (kind == "Choice")
            v -= 1;
        if (kind == "Double2D" || kind == "Integer2D" || kind == "Double3D" ||
            kind == "Integer3D") {
            v /= scale;
            if (has(kOfxParamPropDoubleType, kOfxParamDoubleTypeXYAbsolute))
                v = j == 1 ? height - v : v * par;
        }
        return integral ? std::clamp(std::round(v), -2147483648., 2147483647.) : v;
    }
    string name, kind;
    int count = 1;
    bool integral = false, textual = false;
    std::array<double, 4> values{};
    string value;
    vector<std::map<double, double>> curves;
    int access(va_list &args, bool write, const double *at = nullptr) {
        auto sampled = values;
        if (!write && at && track && !textual && std::abs(*at - current) > 1e-8) {
            double numbers[4]{};
            if (ofx_track_value(track, *at, numbers)) {
                for (int j = 0; j < count; ++j)
                    sampled[j] = convert(j, numbers[j]);
            }
        }
        if (!count || kind == "Parametric")
            return kOfxStatErrUnsupported;
        if (write)
            dirty = true;
        if (kind == "Bytes") {
            if (write) {
                auto bytes = va_arg(args, const OfxBytes *);
                if (!bytes || (!bytes->data && bytes->length))
                    return kOfxStatErrValue;
                value = bytes->length
                            ? string(reinterpret_cast<const char *>(bytes->data), bytes->length)
                            : string();
            } else {
                auto bytes = va_arg(args, OfxBytes *);
                if (!bytes)
                    return kOfxStatErrValue;
                *bytes = {reinterpret_cast<const unsigned char *>(value.data()), value.size()};
            }
        } else if (textual) {
            if (write) {
                auto p = va_arg(args, const char *);
                if (!p)
                    return kOfxStatErrValue;
                value = p;
            } else
                *va_arg(args, char **) = value.data();
        } else
            for (int i = 0; i < count; ++i) {
                if (write)
                    values[i] = integral ? double(va_arg(args, int)) : va_arg(args, double);
                else if (integral)
                    *va_arg(args, int *) = int(sampled[i]);
                else
                    *va_arg(args, double *) = sampled[i];
            }
        return kOfxStatOK;
    }
};
struct OfxParamSetStruct : Props {
    std::deque<Param> params;

    // Pages list individual controls, even when the controls belong to groups.
    // Keep siblings together and close each group before adding the next clip.
    bool layout() {
        std::map<string, size_t> byName;
        const auto root = params.size();
        for (size_t i = 0; i < root; ++i)
            byName[params[i].name] = i;
        vector<size_t> parent(root, root);
        for (size_t i = 0; i < root; ++i) {
            auto where = byName.find(params[i].text(kOfxParamPropParent));
            if (where != byName.end() && params[where->second].kind == "Group")
                parent[i] = where->second;
        }
        vector<vector<size_t>> children(root + 1);
        for (size_t i = 0; i < root; ++i) {
            if (params[i].kind != "Page")
                continue;
            for (int j = 0; const auto *v = params[i].get(kOfxParamPropPageChild, j); ++j) {
                auto where = byName.find(v->text);
                if (where == byName.end())
                    continue;
                auto child = where->second;
                size_t depth = 0;
                while (parent[child] != root && params[parent[child]].kind == "Group") {
                    if (++depth > 64)
                        return false;
                    child = parent[child];
                }
                if (parent[child] == root && params[child].kind != "Page") {
                    children[i].push_back(child);
                    parent[child] = i;
                }
            }
        }
        for (size_t i = 0; i < root; ++i)
            if (parent[i] == root || params[parent[i]].kind != "Page")
                children[parent[i]].push_back(i);
        std::deque<Param> ordered;
        size_t visited = 0;
        auto append = [&](const auto &self, size_t parentIndex, unsigned depth) -> bool {
            if (depth > 64)
                return false;
            for (auto index : children[parentIndex]) {
                ++visited;
                auto &p = ordered.emplace_back(std::move(params[index]));
                if (p.kind == "Page" || p.kind == "Group") {
                    if (!self(self, index, depth + 1))
                        return false;
                    auto &end = ordered.emplace_back();
                    end.name = p.name + "/__end";
                    end.kind = "GroupEnd";
                    end.count = 0;
                    end.set(kOfxPropLabel, p.name.c_str());
                }
            }
            return true;
        };
        if (!append(append, root, 0) || visited != root)
            return false;
        params.swap(ordered);
        return true;
    }
};

static int defineParam(OfxParamSetHandle h, const char *type, const char *name, Props **out) {
    if (!h || !type || !name)
        return kOfxStatErrBadHandle;
    for (auto &p : h->params)
        if (p.name == name)
            return kOfxStatErrExists;
    string t = type;
    if (t.rfind("OfxParamType", 0) != 0)
        return kOfxStatErrUnsupported;
    t.erase(0, 12);
    int n = 1;
    if (t == "Double2D" || t == "Integer2D")
        n = 2;
    else if (t == "Double3D" || t == "Integer3D" || t == "RGB")
        n = 3;
    else if (t == "RGBA")
        n = 4;
    else if (t == "PushButton" || t == "Group" || t == "Page")
        n = 0;
    else if (t != "Double" && t != "Integer" && t != "Boolean" && t != "Choice" && t != "String" &&
             t != "Custom" && t != "StrChoice" && t != "Bytes" && t != "Parametric")
        return kOfxStatErrUnsupported;
    auto &p = h->params.emplace_back();
    p.name = name;
    p.kind = t;
    p.count = n;
    p.integral = t.rfind("Integer", 0) == 0 || t == "Choice" || t == "Boolean";
    p.textual =
        t == "String" || t == "Custom" || t == "StrChoice" || t == "Bytes" || t == "Parametric";
    if (t == "Parametric") {
        p.set(kOfxParamPropParametricDimension, 1);
        p.put(kOfxParamPropParametricRange, {0., 1.});
    }
    p.set(kOfxPropName, name);
    p.set(kOfxPropLabel, name);
    p.set(kOfxPropType, kOfxTypeParameter);
    p.set(kOfxParamPropType, type);
    p.set(kOfxParamPropEnabled, 1);
    p.set(kOfxParamPropSecret, 0);
    p.set(kOfxParamPropAnimates, int(n && !p.textual));
    p.set(kOfxParamPropPersistant, 1);
    p.set(kOfxParamPropParent, "");
    if (out)
        *out = &p;
    return kOfxStatOK;
}

static int paramAccess(OfxParamHandle h, bool write, va_list &args) {
    return h ? h->access(args, write) : kOfxStatErrBadHandle;
}
static int getValue(OfxParamHandle h, ...) {
    va_list args;
    va_start(args, h);
    int r = paramAccess(h, false, args);
    va_end(args);
    return r;
}
static int setValue(OfxParamHandle h, ...) {
    va_list args;
    va_start(args, h);
    int r = paramAccess(h, true, args);
    va_end(args);
    return r;
}
static int getAt(OfxParamHandle h, double time, ...) {
    va_list args;
    va_start(args, time);
    int r = h ? h->access(args, false, &time) : kOfxStatErrBadHandle;
    va_end(args);
    return r;
}
static int setAt(OfxParamHandle h, double time, ...) {
    if (!h)
        return kOfxStatErrBadHandle;
    if (std::abs(time - h->current) > 1e-8)
        return kOfxStatErrMissingHostFeature;
    va_list args;
    va_start(args, time);
    int status = paramAccess(h, true, args);
    va_end(args);
    return status;
}
static int derivative(OfxParamHandle, double, ...) { return kOfxStatErrMissingHostFeature; }
static int integral(OfxParamHandle, double, double, ...) { return kOfxStatErrMissingHostFeature; }
template <class H> static int propertiesOf(H *h, Props **out) {
    if (!h || !out)
        return kOfxStatErrBadHandle;
    *out = h;
    return kOfxStatOK;
}
static OfxParameterSuiteV1 parameters = {
    defineParam,
    [](OfxParamSetHandle h, const char *name, OfxParamHandle *param, Props **out) {
        if (!h || !name || !param)
            return kOfxStatErrBadHandle;
        for (auto &p : h->params)
            if (p.name == name) {
                *param = &p;
                if (out)
                    *out = &p;
                return kOfxStatOK;
            }
        return kOfxStatErrUnknown;
    },
    propertiesOf<OfxParamSetStruct>,
    propertiesOf<Param>,
    getValue,
    getAt,
    derivative,
    integral,
    setValue,
    setAt,
    [](Param *p, unsigned *n) {
        if (!p || !n)
            return kOfxStatErrBadHandle;
        *n = p->nkeys;
        return kOfxStatOK;
    },
    [](Param *p, unsigned index, double *time) {
        if (!p || !time)
            return kOfxStatErrBadHandle;
        if (index >= p->nkeys)
            return kOfxStatErrBadIndex;
        *time = p->times[index];
        return kOfxStatOK;
    },
    [](Param *p, double time, int direction, int *index) {
        if (!p || !index)
            return kOfxStatErrBadHandle;
        *index = -1;
        for (unsigned i = 0; i < p->nkeys; ++i) {
            double delta = p->times[i] - time;
            if (direction < 0 && delta < -1e-8)
                *index = int(i);
            if ((direction == 0 && std::abs(delta) <= 1e-8) || (direction > 0 && delta > 1e-8)) {
                *index = int(i);
                break;
            }
        }
        return *index < 0 ? kOfxStatFailed : kOfxStatOK;
    },
    [](Param *, double) { return kOfxStatErrMissingHostFeature; },
    [](Param *) { return kOfxStatErrMissingHostFeature; },
    [](Param *, Param *, double, const OfxRangeD *) { return kOfxStatErrMissingHostFeature; },
    [](OfxParamSetHandle, const char *) { return kOfxStatErrMissingHostFeature; },
    [](OfxParamSetHandle) { return kOfxStatErrMissingHostFeature; }};
