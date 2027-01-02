// The public suite layout comes from the pinned upstream headers.
#pragma once
#include "ofxImageEffect.h"
#include "ofxGPURender.h"
#include "ofxProgress.h"
#include "ofxTimeLine.h"
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <type_traits>
#include <vector>

using std::string;
using std::vector;
using Props = OfxPropertySetStruct;
using Fx = OfxImageEffectStruct;
using Param = OfxParamStruct;
using Clip = OfxImageClipStruct;

struct Slot {
    void *ptr = nullptr;
    string text;
    OfxBytes bytes{};
    double real = 0;
    int integer = 0;
    void assign(void *p) { ptr = p; }
    void assign(const char *s) { text = s ? s : ""; }
    void assign(double d) { real = d; }
    void assign(int i) { integer = i; }
    void read(void *&p) { p = ptr; }
    void read(char *&s) { s = text.data(); }
    void read(double &d) { d = real; }
    void read(int &i) { i = integer; }
};

struct OfxPropertySetStruct {
    std::map<string, std::deque<Slot>, std::less<>> props;
    template <typename T> void set(const char *key, T value, int index = 0) {
        auto &v = props[key];
        if (v.size() <= size_t(index))
            v.resize(size_t(index) + 1);
        auto &slot = v[index];
        if constexpr (std::is_same_v<T, void *>) {
            if (!std::strcmp(key, kOfxParamPropDefault) &&
                has(kOfxParamPropType, kOfxParamTypeBytes)) {
                // The caller can release both the wrapper and its payload immediately.
                auto input = static_cast<const OfxBytes *>(value);
                slot.text = input && input->length && input->data
                                ? string(reinterpret_cast<const char *>(input->data), input->length)
                                : string();
                slot.ptr = nullptr;
                return;
            }
        }
        slot.assign(value);
    }
    template <typename T> void put(const char *key, std::initializer_list<T> data) {
        int i = 0;
        props.erase(key);
        for (auto v : data)
            set(key, v, i++);
    }
    const Slot *get(const char *key, int i = 0) const {
        auto it = props.find(key);
        return it != props.end() && size_t(i) < it->second.size() ? &it->second[i] : nullptr;
    }
    const char *text(const char *key, int index = 0, const char *fallback = "") const {
        auto s = get(key, index);
        return s ? s->text.c_str() : fallback;
    }
    bool has(const char *key, const char *value) const {
        for (int i = 0; auto s = get(key, i); ++i)
            if (s->text == value)
                return true;
        return false;
    }
    int number(const char *key, int fallback = 0) const {
        auto s = get(key);
        return s ? s->integer : fallback;
    }
};

template <typename T> static int setOne(Props *p, const char *key, int i, T value) {
    if (!p || !key)
        return kOfxStatErrBadHandle;
    if (unsigned(i) >= 65536)
        return kOfxStatErrBadIndex;
    p->set(key, value, i);
    return kOfxStatOK;
}
template <typename T> static int setMany(Props *p, const char *key, int n, const T *values) {
    if (!p || !key || (!values && n))
        return kOfxStatErrBadHandle;
    if (unsigned(n) > 65536)
        return kOfxStatErrBadIndex;
    p->props[key].resize(n);
    for (int i = 0; i < n; ++i)
        p->set(key, values[i], i);
    return kOfxStatOK;
}
template <typename T> static int getOne(Props *p, const char *key, int i, T *out) {
    if (!p || !key || !out)
        return kOfxStatErrBadHandle;
    auto it = p->props.find(key);
    if (it == p->props.end())
        return kOfxStatErrUnknown;
    if (size_t(i) >= it->second.size())
        return kOfxStatErrBadIndex;
    auto &slot = it->second[i];
    if constexpr (std::is_same_v<T, void *>) {
        if (!std::strcmp(key, kOfxParamPropDefault) &&
            p->has(kOfxParamPropType, kOfxParamTypeBytes)) {
            slot.bytes = {reinterpret_cast<const unsigned char *>(slot.text.data()),
                          slot.text.size()};
            *out = &slot.bytes;
            return kOfxStatOK;
        }
    }
    slot.read(*out);
    return kOfxStatOK;
}
template <typename T> static int getMany(Props *p, const char *key, int n, T *out) {
    if (!p || !key || (!out && n))
        return kOfxStatErrBadHandle;
    if (unsigned(n) > 65536)
        return kOfxStatErrBadIndex;
    for (int i = 0; i < n; ++i)
        if (int e = getOne(p, key, i, out + i))
            return e;
    return kOfxStatOK;
}
static OfxPropertySuiteV1 properties = {setOne<void *>,
                                        setOne<const char *>,
                                        setOne<double>,
                                        setOne<int>,
                                        setMany<void *>,
                                        setMany<const char *>,
                                        setMany<double>,
                                        setMany<int>,
                                        getOne<void *>,
                                        getOne<char *>,
                                        getOne<double>,
                                        getOne<int>,
                                        getMany<void *>,
                                        getMany<char *>,
                                        getMany<double>,
                                        getMany<int>,
                                        [](Props *p, const char *key) {
                                            if (!p || !key)
                                                return kOfxStatErrBadHandle;
                                            return p->props.erase(key) ? kOfxStatOK
                                                                       : kOfxStatErrUnknown;
                                        },
                                        [](Props *p, const char *key, int *n) {
                                            if (!p || !key || !n)
                                                return kOfxStatErrBadHandle;
                                            auto it = p->props.find(key);
                                            if (it == p->props.end())
                                                return kOfxStatErrUnknown;
                                            *n = int(it->second.size());
                                            return kOfxStatOK;
                                        }};
