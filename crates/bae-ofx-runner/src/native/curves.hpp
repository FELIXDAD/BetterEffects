#pragma once
#include "ofxParametricParam.h"

// A curve maps an arbitrary input to an output. It is not a time track.
// Use a fixed-width, little-endian payload in the normal arbitrary-data slot.
using Curve = std::map<double, double>;
static bool dimensions(Param *p) {
    if (!p || p->kind != "Parametric")
        return false;
    int n = p->number(kOfxParamPropParametricDimension, 1);
    if (n <= 0 || n > 256)
        return false;
    auto lo = p->get(kOfxParamPropParametricRange);
    auto hi = p->get(kOfxParamPropParametricRange, 1);
    if (!lo || !hi || !(lo->real < hi->real) || !std::isfinite(hi->real - lo->real))
        return false;
    if (p->curves.size() != unsigned(n))
        p->curves.resize(n, Curve{{lo->real, lo->real}, {hi->real, hi->real}});
    return true;
}
static void storeCurves(Param &p) {
    string data = "OFC1";
    auto write = [&](uint64_t x, unsigned bytes) {
        for (unsigned j = 0; j < bytes; ++j)
            data += char(x >> (8 * j));
    };
    write(p.curves.size(), 4);
    for (auto &curve : p.curves) {
        write(curve.size(), 4);
        for (auto [x, y] : curve)
            for (double d : {x, y}) {
                uint64_t bits;
                std::memcpy(&bits, &d, 8);
                write(bits, 8);
            }
    }
    p.value.swap(data);
}
static bool loadCurves(Param &p, const string &data) {
    if (data.size() < 8 || data.compare(0, 4, "OFC1") || !dimensions(&p))
        return false;
    size_t pos = 4;
    auto read = [&](unsigned count) {
        uint64_t x = 0;
        for (unsigned j = 0; j < count; ++j)
            x |= uint64_t(static_cast<unsigned char>(data[pos++])) << (8 * j);
        return x;
    };
    if (read(4) != p.curves.size())
        return false;
    vector<Curve> curves(p.curves.size());
    for (auto &curve : curves) {
        if (data.size() - pos < 4)
            return false;
        auto n = read(4);
        if (n > 65536 || n > (data.size() - pos) / 16)
            return false;
        while (n--) {
            double v[2];
            for (double &d : v) {
                auto bits = read(8);
                std::memcpy(&d, &bits, 8);
                if (!std::isfinite(d))
                    return false;
            }
            if (!curve.emplace(v[0], v[1]).second)
                return false;
        }
    }
    if (pos != data.size())
        return false;
    p.curves.swap(curves);
    return true;
}
static int curveStatus(Param *p, int i) {
    if (!dimensions(p))
        return kOfxStatErrBadHandle;
    return unsigned(i) < p->curves.size() ? kOfxStatOK : kOfxStatErrBadIndex;
}
static double evaluate(const Curve &curve, double x) {
    if (curve.empty())
        return x;
    auto high = curve.lower_bound(x);
    if (high == curve.end())
        return curve.rbegin()->second;
    if (high == curve.begin() || high->first == x)
        return high->second;
    auto low = std::prev(high);
    auto t = (x - low->first) / (high->first - low->first);
    return (1 - t) * low->second + t * high->second;
}
static int setPoint(Param *p, int i, int nth, double key, double value) {
    if (int e = curveStatus(p, i))
        return e;
    if (!std::isfinite(key) || !std::isfinite(value))
        return kOfxStatErrValue;
    auto &curve = p->curves[i];
    if (nth != -1) {
        if (unsigned(nth) >= curve.size())
            return kOfxStatErrBadIndex;
        curve.erase(std::next(curve.begin(), nth));
    }
    if (curve.size() >= 65536 && !curve.count(key))
        return kOfxStatErrMemory;
    curve[key] = value;
    p->dirty = true;
    return kOfxStatOK;
}
static OfxParametricParameterSuiteV1 parametric = {
    [](Param *p, int i, double, double x, double *out) {
        if (int e = curveStatus(p, i))
            return e;
        if (!out || !std::isfinite(x))
            return kOfxStatErrValue;
        *out = evaluate(p->curves[i], x);
        return kOfxStatOK;
    },
    [](Param *p, int i, double, int *out) {
        if (int e = curveStatus(p, i))
            return e;
        if (!out)
            return kOfxStatErrValue;
        *out = int(p->curves[i].size());
        return kOfxStatOK;
    },
    [](Param *p, int i, double, int n, double *x, double *y) {
        if (int e = curveStatus(p, i))
            return e;
        auto &c = p->curves[i];
        if (unsigned(n) >= c.size())
            return kOfxStatErrBadIndex;
        if (!x || !y)
            return kOfxStatErrValue;
        auto at = std::next(c.begin(), n);
        *x = at->first;
        *y = at->second;
        return kOfxStatOK;
    },
    [](Param *p, int i, double, int n, double x, double y, bool) {
        return n < 0 ? kOfxStatErrBadIndex : setPoint(p, i, n, x, y);
    },
    [](Param *p, int i, double, double x, double y, bool) { return setPoint(p, i, -1, x, y); },
    [](Param *p, int i, int n) {
        if (int e = curveStatus(p, i))
            return e;
        auto &c = p->curves[i];
        if (unsigned(n) >= c.size())
            return kOfxStatErrBadIndex;
        c.erase(std::next(c.begin(), n));
        p->dirty = true;
        return kOfxStatOK;
    },
    [](Param *p, int i) {
        if (int e = curveStatus(p, i))
            return e;
        p->curves[i].clear();
        p->dirty = true;
        return kOfxStatOK;
    },
};
