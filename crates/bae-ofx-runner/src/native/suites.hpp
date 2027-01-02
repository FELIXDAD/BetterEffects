#pragma once
#include "parameters.hpp"
#include "curves.hpp"
#include "dialog.hpp"
#include "draw.hpp"

struct Plane {
    unsigned port;
    int x, y, w, h, stride;
    double time;
    unsigned char *data;
};
struct Sample {
    double time, rate, duration, scale, par;
    int width, height, linear, sourceDepth;
    unsigned edited;
    const unsigned char *cancel;
};
extern "C" int ofx_cancelled(const unsigned char *);
struct Image : Props {
    double time = 0;
    unsigned references = 0;
};
struct OfxImageClipStruct : Props {
    string name;
    unsigned port = 0;
    OfxRectD rod{};
    std::deque<Image> images;
};
struct OfxImageEffectStruct : Props {
    OfxParamSetStruct controls;
    std::deque<Clip> clips;
    Sample sample{};
    bool created = false;
    bool progressing = false;
    int depth = 0;
};
struct OfxImageMemoryStruct {
    void *data;
    unsigned locks;
};
static int allocate(void *, size_t len, void **out) {
    if (!out)
        return kOfxStatErrBadHandle;
    *out = std::malloc(len ? len : 1);
    return *out ? kOfxStatOK : kOfxStatErrMemory;
}
static OfxMemorySuiteV1 memory = {allocate, [](void *p) {
                                      std::free(p);
                                      return kOfxStatOK;
                                  }};
static int aborted(Fx *f) { return !f || (f->sample.cancel && ofx_cancelled(f->sample.cancel)); }
static OfxImageEffectSuiteV1 images = {propertiesOf<Fx>,
                                       [](Fx *f, OfxParamSetHandle *out) {
                                           if (!f || !out)
                                               return kOfxStatErrBadHandle;
                                           *out = &f->controls;
                                           return kOfxStatOK;
                                       },
                                       [](Fx *f, const char *name, Props **out) {
                                           if (!f || !name)
                                               return kOfxStatErrBadHandle;
                                           for (auto &c : f->clips)
                                               if (c.name == name)
                                                   return kOfxStatErrExists;
                                           auto &c = f->clips.emplace_back();
                                           c.name = name;
                                           c.set(kOfxPropName, name);
                                           c.set(kOfxPropLabel, name);
                                           c.set(kOfxPropType, kOfxTypeClip);
                                           c.set(kOfxImageClipPropOptional, 0);
                                           c.set(kOfxImageClipPropIsMask, 0);
                                           if (out)
                                               *out = &c;
                                           return kOfxStatOK;
                                       },
                                       [](Fx *f, const char *name, Clip **out, Props **props) {
                                           if (!f || !name || !out)
                                               return kOfxStatErrBadHandle;
                                           for (auto &c : f->clips)
                                               if (c.name == name) {
                                                   *out = &c;
                                                   if (props)
                                                       *props = &c;
                                                   return kOfxStatOK;
                                               }
                                           return kOfxStatErrUnknown;
                                       },
                                       propertiesOf<Clip>,
                                       [](Clip *c, double time, const OfxRectD *, Props **out) {
                                           if (!c || !out)
                                               return kOfxStatErrBadHandle;
                                           *out = nullptr;
                                           for (auto &im : c->images)
                                               if (std::abs(im.time - time) < 1e-6) {
                                                   ++im.references;
                                                   *out = &im;
                                                   return kOfxStatOK;
                                               }
                                           return kOfxStatFailed;
                                       },
                                       [](Props *p) {
                                           if (!p)
                                               return kOfxStatErrBadHandle;
                                           auto &n = static_cast<Image *>(p)->references;
                                           if (!n)
                                               return kOfxStatErrBadHandle;
                                           --n;
                                           return kOfxStatOK;
                                       },
                                       [](Clip *c, double, OfxRectD *out) {
                                           if (!c || !out)
                                               return kOfxStatErrBadHandle;
                                           if (!c->number(kOfxImageClipPropConnected))
                                               return kOfxStatFailed;
                                           *out = c->rod;
                                           return kOfxStatOK;
                                       },
                                       aborted,
                                       [](Fx *, size_t n, OfxImageMemoryHandle *out) {
                                           if (!out)
                                               return kOfxStatErrBadHandle;
                                           void *ptr = nullptr;
                                           if (int e = allocate(nullptr, n, &ptr))
                                               return e;
                                           *out = new OfxImageMemoryStruct{ptr, 0};
                                           return kOfxStatOK;
                                       },
                                       [](OfxImageMemoryHandle m) {
                                           if (!m)
                                               return kOfxStatErrBadHandle;
                                           std::free(m->data);
                                           delete m;
                                           return kOfxStatOK;
                                       },
                                       [](OfxImageMemoryHandle m, void **out) {
                                           if (!m || !out)
                                               return kOfxStatErrBadHandle;
                                           *out = m->data;
                                           ++m->locks;
                                           return kOfxStatOK;
                                       },
                                       [](OfxImageMemoryHandle m) {
                                           if (!m)
                                               return kOfxStatErrBadHandle;
                                           if (m->locks)
                                               --m->locks;
                                           return kOfxStatOK;
                                       }};

// One CPU worker per helper. The host can run other plug-ins concurrently.
struct OfxMutex {
    std::recursive_mutex lock;
};
static thread_local bool in_worker = false;
static OfxMultiThreadSuiteV1 threads = {[](OfxThreadFunctionV1 func, unsigned, void *arg) {
                                            if (!func)
                                                return kOfxStatErrBadHandle;
                                            if (in_worker)
                                                return kOfxStatErrExists;
                                            in_worker = true;
                                            func(0, 1, arg);
                                            in_worker = false;
                                            return kOfxStatOK;
                                        },
                                        [](unsigned *n) {
                                            if (!n)
                                                return kOfxStatErrBadHandle;
                                            *n = 1;
                                            return kOfxStatOK;
                                        },
                                        [](unsigned *i) {
                                            if (!i)
                                                return kOfxStatErrBadHandle;
                                            *i = 0;
                                            return kOfxStatOK;
                                        },
                                        []() { return int(in_worker); },
                                        [](OfxMutexHandle *m, int count) {
                                            if (!m)
                                                return kOfxStatErrBadHandle;
                                            *m = new OfxMutex;
                                            for (int i = 0; i < count; ++i)
                                                (*m)->lock.lock();
                                            return kOfxStatOK;
                                        },
                                        [](OfxMutexHandle m) {
                                            if (!m)
                                                return kOfxStatErrBadHandle;
                                            delete m;
                                            return kOfxStatOK;
                                        },
                                        [](OfxMutexHandle m) {
                                            if (!m)
                                                return kOfxStatErrBadHandle;
                                            m->lock.lock();
                                            return kOfxStatOK;
                                        },
                                        [](OfxMutexHandle m) {
                                            if (!m)
                                                return kOfxStatErrBadHandle;
                                            m->lock.unlock();
                                            return kOfxStatOK;
                                        },
                                        [](OfxMutexHandle m) {
                                            if (!m)
                                                return kOfxStatErrBadHandle;
                                            return m->lock.try_lock() ? kOfxStatOK : kOfxStatFailed;
                                        }};
static string diagnostic;
static int message(void *, const char *type, const char *, const char *fmt, ...) {
    char text[1024] = {};
    va_list args;
    va_start(args, fmt);
    std::vsnprintf(text, sizeof(text), fmt, args);
    va_end(args);
    diagnostic = text;
    std::fprintf(stderr, "OpenFX: %s\n", text);
    if (type && !std::strcmp(type, kOfxMessageQuestion))
        return kOfxStatFailed;
    return kOfxStatOK;
}
static OfxMessageSuiteV1 messages = {message};
static OfxMessageSuiteV2 persistent = {message, message, [](void *) {
                                           diagnostic.clear();
                                           return kOfxStatOK;
                                       }};
static int begin(void *h, const char *) {
    if (!h)
        return kOfxStatErrBadHandle;
    static_cast<Fx *>(h)->progressing = true;
    return kOfxStatOK;
}
static int update(void *h, double) {
    return aborted(static_cast<Fx *>(h)) ? kOfxStatReplyNo : kOfxStatOK;
}
static int finish(void *h) {
    if (!h)
        return kOfxStatErrBadHandle;
    static_cast<Fx *>(h)->progressing = false;
    return kOfxStatOK;
}
static OfxProgressSuiteV1 progress = {begin, update, finish};
static OfxProgressSuiteV2 progress2 = {
    [](void *h, const char *s, const char *) { return begin(h, s); }, update, finish};
static OfxTimeLineSuiteV1 timeline = {[](void *h, double *t) {
                                          if (!h || !t)
                                              return kOfxStatErrBadHandle;
                                          *t = static_cast<Fx *>(h)->sample.time;
                                          return kOfxStatOK;
                                      },
                                      [](void *, double) { return kOfxStatErrMissingHostFeature; },
                                      [](void *h, double *a, double *b) {
                                          if (!h || !a || !b)
                                              return kOfxStatErrBadHandle;
                                          *a = 0;
                                          *b = std::max(0.,
                                                        static_cast<Fx *>(h)->sample.duration - 1);
                                          return kOfxStatOK;
                                      }};
#include "gl.hpp"
static const void *fetch(Props *, const char *name, int v) {
    if (!name)
        return nullptr;
    if (v == 2) {
        if (!std::strcmp(name, kOfxProgressSuite))
            return &progress2;
        if (!std::strcmp(name, kOfxMessageSuite))
            return &persistent;
    }
    if (v != 1)
        return nullptr;
    if (!std::strcmp(name, kOfxPropertySuite))
        return &properties;
    if (!std::strcmp(name, kOfxImageEffectSuite))
        return &images;
    if (!std::strcmp(name, kOfxOpenGLRenderSuite))
        return gl.available() ? &textures : nullptr;
    if (!std::strcmp(name, kOfxDrawSuite))
        return &drawing;
    if (!std::strcmp(name, kOfxInteractSuite))
        return &interaction;
    if (!std::strcmp(name, kOfxParametricParameterSuite))
        return &parametric;
    if (!std::strcmp(name, kOfxDialogSuite))
        return &dialogs;
    if (!std::strcmp(name, kOfxParameterSuite))
        return &parameters;
    if (!std::strcmp(name, kOfxMemorySuite))
        return &memory;
    if (!std::strcmp(name, kOfxMultiThreadSuite))
        return &threads;
    if (!std::strcmp(name, kOfxMessageSuite))
        return &messages;
    if (!std::strcmp(name, kOfxProgressSuite))
        return &progress;
    if (!std::strcmp(name, kOfxTimeLineSuite))
        return &timeline;
    return nullptr;
}
