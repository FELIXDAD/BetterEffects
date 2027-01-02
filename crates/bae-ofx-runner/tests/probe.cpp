// A deliberately demanding OpenFX 1.5.1 plug-in, loaded only by integration tests.
#include "ofxImageEffect.h"
#include <chrono>
#include <cmath>
#include <cstdlib>
#include <fstream>
#include <string>
#include <initializer_list>
#include <cstring>
#include <thread>

using P = OfxPropertySetHandle;
static const OfxPropertySuiteV1 *prop;
static const OfxImageEffectSuiteV1 *image;
static const OfxParameterSuiteV1 *param;

static void attach(OfxHost *host) {
    prop =
        static_cast<const OfxPropertySuiteV1 *>(host->fetchSuite(host->host, kOfxPropertySuite, 1));
    image = static_cast<const OfxImageEffectSuiteV1 *>(
        host->fetchSuite(host->host, kOfxImageEffectSuite, 1));
    param = static_cast<const OfxParameterSuiteV1 *>(
        host->fetchSuite(host->host, kOfxParameterSuite, 1));
}

static int entry(const char *action, const void *handle, P in, P out) {
    auto fx = (OfxImageEffectHandle)handle;
    auto is = [&](const char *name) { return !std::strcmp(action, name); };
    if (is(kOfxActionLoad))
        return prop && image && param ? kOfxStatOK : kOfxStatErrMissingHostFeature;
    if (is(kOfxActionDescribe)) {
        P p;
        image->getPropertySet(fx, &p);
        prop->propSetString(p, kOfxImageEffectPropSupportedContexts, 0,
                            kOfxImageEffectContextGeneral);
        prop->propSetString(p, kOfxImageEffectPropSupportedPixelDepths, 0, kOfxBitDepthShort);
        prop->propSetString(p, kOfxPropLabel, 0, "Probe");
        return kOfxStatOK;
    }
    if (is(kOfxImageEffectActionDescribeInContext)) {
        P p;
        for (auto name : {"Source", "Second", "Output"}) {
            image->clipDefine(fx, name, &p);
            prop->propSetString(p, kOfxImageEffectPropSupportedComponents, 0,
                                kOfxImageComponentRGBA);
        }
        OfxParamSetHandle set;
        image->getParamSet(fx, &set);
        param->paramDefine(set, kOfxParamTypeInteger, "mode", &p);
        param->paramDefine(set, kOfxParamTypeDouble, "level", &p);
        param->paramDefine(set, kOfxParamTypeBytes, "opaque", &p);
        return kOfxStatOK;
    }
    if (is(kOfxImageEffectActionGetFramesNeeded)) {
        double range[] = {3., 3.};
        prop->propSetDoubleN(out, "OfxImageClipPropFrameRange_Source", 2, range);
        return kOfxStatOK;
    }
    if (is(kOfxActionInstanceChanged)) {
        char *name = nullptr;
        if (prop->propGetString(in, kOfxPropName, 0, &name) || std::strcmp(name, "mode"))
            return kOfxStatReplyDefault;
        OfxParamSetHandle set;
        OfxParamHandle mode, level;
        P p;
        image->getParamSet(fx, &set);
        param->paramGetHandle(set, "mode", &mode, nullptr);
        param->paramGetHandle(set, "level", &level, &p);
        int value = 0;
        param->paramGetValue(mode, &value);
        if (value == 4) {
            OfxParamHandle opaque;
            OfxBytes original{};
            if (param->paramGetHandle(set, "opaque", &opaque, nullptr) ||
                param->paramGetValue(opaque, &original) || original.length != 3 ||
                original.data[0] != 255 || original.data[1] != 0 || original.data[2] != 128)
                return kOfxStatErrValue;
            const unsigned char changed[] = {128, 0, 255};
            const OfxBytes bytes{changed, sizeof(changed)};
            if (param->paramSetValue(opaque, &bytes))
                return kOfxStatFailed;
            prop->propSetInt(p, kOfxParamPropEnabled, 0, 0);
            prop->propSetString(p, kOfxPropLabel, 0, "Automatic");
            return param->paramSetValue(level, 0.75);
        }
        prop->propSetInt(p, kOfxParamPropEnabled, 0, 1);
        return kOfxStatOK;
    }
    if (!is(kOfxImageEffectActionRender))
        return kOfxStatReplyDefault;
    OfxParamSetHandle set;
    image->getParamSet(fx, &set);
    OfxParamHandle mode, level;
    param->paramGetHandle(set, "mode", &mode, nullptr);
    param->paramGetHandle(set, "level", &level, nullptr);
    int task = -1;
    param->paramGetValue(mode, &task);
    switch (task) {
    case 1:
        while (!image->abort(fx))
            std::this_thread::sleep_for(std::chrono::milliseconds(2));
        return kOfxStatFailed;
    case 2:
        std::abort();
    case 3:
        std::this_thread::sleep_for(std::chrono::seconds(30));
        return kOfxStatFailed;
    case 5:
    case 6: {
        double before = 0, after = 0;
        param->paramGetValue(level, &before);
        if (task == 5) {
            OfxParamHandle opaque;
            OfxBytes path{};
            param->paramGetHandle(set, "opaque", &opaque, nullptr);
            param->paramGetValue(opaque, &path);
            const std::string prefix(reinterpret_cast<const char *>(path.data), path.length);
            std::ofstream(prefix + ".ready") << before;
            auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(8);
            while (!std::ifstream(prefix + ".edited")) {
                if (std::chrono::steady_clock::now() > deadline || image->abort(fx))
                    return kOfxStatFailed;
                std::this_thread::sleep_for(std::chrono::milliseconds(2));
            }
        }
        param->paramGetValue(level, &after);
        if (before != after)
            return kOfxStatErrValue;
        OfxImageClipHandle outClip;
        P frame = nullptr;
        image->clipGetHandle(fx, "Output", &outClip, nullptr);
        if (image->clipGetImage(outClip, 4., nullptr, &frame))
            return kOfxStatErrBadHandle;
        void *base = nullptr;
        prop->propGetPointer(frame, kOfxImagePropData, 0, &base);
        auto pixel = static_cast<unsigned short *>(base);
        pixel[0] = static_cast<unsigned short>(after * 65535);
        pixel[3] = 65535;
        return image->clipReleaseImage(frame);
    }
    }
    unsigned count = 0;
    int index = -1;
    double time = -1, value = -1;
    if (param->paramGetNumKeys(level, &count) || count != 2 ||
        param->paramGetKeyIndex(level, 4, 1, &index) || index != 1 ||
        param->paramGetKeyTime(level, 1, &time) || std::abs(time - 8) > 1e-6 ||
        param->paramGetValueAtTime(level, 2., &value) || std::abs(value - 0.25) > 1e-6)
        return kOfxStatErrValue;
    auto get = [&](const char *name, double t) {
        OfxImageClipHandle clip;
        P p = nullptr;
        image->clipGetHandle(fx, name, &clip, nullptr);
        image->clipGetImage(clip, t, nullptr, &p);
        return p;
    };
    P src = get("Source", 3), second = get("Second", 4), dst = get("Output", 4);
    if (!src || !second || !dst)
        return kOfxStatErrBadHandle;
    int w[4];
    prop->propGetIntN(in, kOfxImageEffectPropRenderWindow, 4, w);
    if (w[0] != 2 || w[1] != 177 || w[2] != 7 || w[3] != 181)
        return kOfxStatErrBadIndex;
    auto address = [&](P p, int y) {
        int stride = 0;
        void *base = nullptr;
        prop->propGetInt(p, kOfxImagePropRowBytes, 0, &stride);
        prop->propGetPointer(p, kOfxImagePropData, 0, &base);
        return stride < 0
                   ? reinterpret_cast<unsigned short *>(static_cast<char *>(base) + y * stride)
                   : nullptr;
    };
    auto a = address(src, 0), b = address(second, 0);
    if (!a || !b || a[3] != 65535 || b[3] != 65535)
        return kOfxStatErrFormat;
    for (int y = 0; y < 4; y++) {
        auto row = address(dst, y);
        if (!row)
            return kOfxStatErrFormat;
        for (int x = 0; x < 5; x++) {
            *row++ = a[0];
            *row++ = b[1];
            *row++ = static_cast<unsigned short>(value * 65535);
            *row++ = 65535;
        }
    }
    for (auto p : {src, second, dst})
        image->clipReleaseImage(p);
    return kOfxStatOK;
}
static OfxPlugin plugin = {
    kOfxImageEffectPluginApi, 1, "org.rimfx.tests.probe", 1, 2, attach, entry};
OfxExport int OfxGetNumberOfPlugins() { return 1; }
OfxExport OfxPlugin *OfxGetPlugin(int i) { return i ? nullptr : &plugin; }
