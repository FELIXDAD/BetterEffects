// Requires an OpenCL loader. The plug-in accepts only memory objects from
// the supplied queue's context and returns before its copy command completes.
#define CL_TARGET_OPENCL_VERSION 120
#include <CL/cl.h>
#include "ofxImageEffect.h"
#include "ofxGPURender.h"
#include <cstring>
#include <initializer_list>
static OfxHost *host;
static void attach(OfxHost *h) { host = h; }
#ifdef TEST_CPU_FALLBACK
static bool failedOnDevice = false;
// This copy sees ordinary CPU planes even though the editor still uses the
// bottom-up float transport selected at discovery. Tag the top-left pixel.
static OfxStatus onCPU(const OfxPropertySuiteV1 *prop, const OfxImageEffectSuiteV1 *fx,
                       OfxImageEffectHandle effect, OfxPropertySetHandle in) {
    if (!failedOnDevice)
        return kOfxStatFailed;
    double time = 0;
    int rect[4]{};
    prop->propGetDouble(in, kOfxPropTime, 0, &time);
    prop->propGetIntN(in, kOfxImageEffectPropRenderWindow, 4, rect);
    unsigned char *data[2]{};
    OfxPropertySetHandle images[2]{};
    int steps[2]{};
    for (int i = 0; i < 2; ++i) {
        OfxImageClipHandle clip;
        void *base = nullptr;
        if (fx->clipGetHandle(effect, i == 0 ? "Source" : "Output", &clip, nullptr) ||
            fx->clipGetImage(clip, time, nullptr, &images[i]) ||
            prop->propGetPointer(images[i], kOfxImagePropData, 0, &base) ||
            prop->propGetInt(images[i], kOfxImagePropRowBytes, 0, &steps[i]) || steps[i] >= 0)
            return kOfxStatFailed;
        data[i] = static_cast<unsigned char *>(base);
    }
    int height = rect[3] - rect[1];
    for (int y = 0; y < height; ++y)
        std::memcpy(data[1] + steps[1] * y, data[0] + steps[0] * y, size_t(rect[2] - rect[0]) * 16);
    const float top[] = {.625f, .375f, .125f, .5f};
    std::memcpy(data[1] + steps[1] * (height - 1), top, sizeof(top));
    for (auto image : images)
        fx->clipReleaseImage(image);
    return kOfxStatOK;
}
#endif
static OfxStatus enter(const char *action, const void *handle, OfxPropertySetHandle in,
                       OfxPropertySetHandle) {
    auto suite = [&](const char *name) { return host->fetchSuite(host->host, name, 1); };
    auto prop = static_cast<const OfxPropertySuiteV1 *>(suite(kOfxPropertySuite));
    auto fx = static_cast<const OfxImageEffectSuiteV1 *>(suite(kOfxImageEffectSuite));
    auto effect = (OfxImageEffectHandle)handle;
    OfxPropertySetHandle p = nullptr;
    if (!std::strcmp(action, kOfxActionDescribe)) {
        char *support = nullptr;
        if (prop->propGetString(host->host, kOfxImageEffectPropOpenCLRenderSupported, 0,
                                &support) ||
            std::strcmp(support, "true"))
            return kOfxStatErrMissingHostFeature;
        fx->getPropertySet(effect, &p);
        prop->propSetString(p, kOfxImageEffectPropSupportedContexts, 0,
                            kOfxImageEffectContextFilter);
        prop->propSetString(p, kOfxImageEffectPropSupportedPixelDepths, 0, kOfxBitDepthFloat);
#ifndef TEST_CPU_FALLBACK
        prop->propSetString(p, kOfxImageEffectPropCPURenderSupported, 0, "false");
#endif
        return prop->propSetString(p, kOfxImageEffectPropOpenCLRenderSupported, 0, "true");
    }
    if (!std::strcmp(action, kOfxImageEffectActionDescribeInContext)) {
        for (auto name : {"Source", "Output"}) {
            fx->clipDefine(effect, name, &p);
            prop->propSetString(p, kOfxImageEffectPropSupportedComponents, 0,
                                kOfxImageComponentRGBA);
        }
        return kOfxStatOK;
    }
    bool render = !std::strcmp(action, kOfxImageEffectActionRender);
    if (render || !std::strcmp(action, kOfxImageEffectActionBeginSequenceRender) ||
        !std::strcmp(action, kOfxImageEffectActionEndSequenceRender)) {
        int active = 0;
        void *q = nullptr;
#ifdef TEST_CPU_FALLBACK
        if (!prop->propGetInt(in, kOfxImageEffectPropOpenCLEnabled, 0, &active) && !active)
            return render ? onCPU(prop, fx, effect, in) : kOfxStatOK;
#endif
        if (prop->propGetInt(in, kOfxImageEffectPropOpenCLEnabled, 0, &active) || !active ||
            prop->propGetPointer(in, kOfxImageEffectPropOpenCLCommandQueue, 0, &q) || !q)
            return kOfxStatErrMissingHostFeature;
        if (!render)
            return kOfxStatOK;
        auto queue = static_cast<cl_command_queue>(q);
        cl_context context = nullptr;
        if (clGetCommandQueueInfo(queue, CL_QUEUE_CONTEXT, sizeof(context), &context, nullptr))
            return kOfxStatErrValue;
        cl_mem buffers[2]{};
        OfxPropertySetHandle images[2]{};
        int stride = 0;
        double time = 0;
        prop->propGetDouble(in, kOfxPropTime, 0, &time);
        for (int i = 0; i < 2; ++i) {
            OfxImageClipHandle clip;
            void *data = nullptr;
            cl_context owner = nullptr;
            if (fx->clipGetHandle(effect, i == 0 ? "Source" : "Output", &clip, nullptr) ||
                fx->clipGetImage(clip, time, nullptr, &images[i]) ||
                prop->propGetPointer(images[i], kOfxImagePropData, 0, &data) ||
                prop->propGetInt(images[i], kOfxImagePropRowBytes, 0, &stride) || stride <= 0)
                return kOfxStatFailed;
            buffers[i] = static_cast<cl_mem>(data);
            if (clGetMemObjectInfo(buffers[i], CL_MEM_CONTEXT, sizeof(owner), &owner, nullptr) ||
                owner != context)
                return kOfxStatErrValue;
        }
        int rect[4];
        prop->propGetIntN(in, kOfxImageEffectPropRenderWindow, 4, rect);
        size_t bytes = size_t(stride) * (rect[3] - rect[1]);
        const float rgba[] = {.75f, .5f, .25f, 1.f};
        int result =
            clEnqueueCopyBuffer(queue, buffers[0], buffers[1], 0, 0, bytes, 0, nullptr, nullptr);
        if (!result)
            result = clEnqueueFillBuffer(queue, buffers[1], rgba, sizeof(rgba), 0, sizeof(rgba), 0,
                                         nullptr, nullptr);
        for (auto im : images)
            fx->clipReleaseImage(im);
#ifdef TEST_CPU_FALLBACK
        if (!result) {
            failedOnDevice = true;
            return kOfxStatGPURenderFailed;
        }
#endif
        return result ? kOfxStatGPURenderFailed : kOfxStatOK;
    }
    return kOfxStatReplyDefault;
}
OfxExport int OfxGetNumberOfPlugins() { return 1; }
OfxExport OfxPlugin *OfxGetPlugin(int i) {
    static OfxPlugin p = {
        kOfxImageEffectPluginApi, 1, "org.rimfx.tests.opencl", 1, 0, attach, enter};
    return i == 0 ? &p : nullptr;
}
