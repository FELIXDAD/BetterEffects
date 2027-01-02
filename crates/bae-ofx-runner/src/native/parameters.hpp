#pragma once
#include "properties.hpp"

struct OfxParamStruct : Props {
    string name, kind;
    int count = 1;
    bool integral = false, textual = false;
    std::array<double, 4> values{};
    string value;
    int access(va_list &args, bool write) {
        if (!count)
            return kOfxStatErrUnsupported;
        if (textual) {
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
                    *va_arg(args, int *) = int(values[i]);
                else
                    *va_arg(args, double *) = values[i];
            }
        return kOfxStatOK;
    }
};
struct OfxParamSetStruct : Props {
    std::deque<Param> params;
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
             t != "Custom" && t != "StrChoice")
        return kOfxStatErrUnsupported;
    auto &p = h->params.emplace_back();
    p.name = name;
    p.kind = t;
    p.count = n;
    p.integral = t.rfind("Integer", 0) == 0 || t == "Choice" || t == "Boolean";
    p.textual = t == "String" || t == "Custom" || t == "StrChoice";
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
    int r = paramAccess(h, false, args);
    va_end(args);
    return r;
}
static int setAt(OfxParamHandle, double, ...) { return kOfxStatErrMissingHostFeature; }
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
        *n = 0;
        return kOfxStatErrMissingHostFeature;
    },
    [](Param *, unsigned, double *) { return kOfxStatErrMissingHostFeature; },
    [](Param *, double, int, int *) { return kOfxStatErrMissingHostFeature; },
    [](Param *, double) { return kOfxStatErrMissingHostFeature; },
    [](Param *) { return kOfxStatErrMissingHostFeature; },
    [](Param *, Param *, double, const OfxRangeD *) { return kOfxStatErrMissingHostFeature; },
    [](OfxParamSetHandle, const char *) { return kOfxStatErrMissingHostFeature; },
    [](OfxParamSetHandle) { return kOfxStatErrMissingHostFeature; }};
