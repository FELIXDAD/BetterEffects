// Desktop GPU-only fixture. The command queue, memory and context must all
// belong to the same device, and the host must wait after Render returns.
#include "ofxImageEffect.h"
#include "ofxGPURender.h"
#include <cstdint>
#include <cstring>
#include <initializer_list>
#ifdef __APPLE__
#import <Metal/Metal.h>
static constexpr auto support = kOfxImageEffectPropMetalRenderSupported;
static constexpr auto enabled = kOfxImageEffectPropMetalEnabled;
static constexpr auto command = kOfxImageEffectPropMetalCommandQueue;
static bool copy(void *q, void *src, void *dst, size_t bytes) {
    @autoreleasepool {
        id<MTLCommandQueue> queue = (__bridge id<MTLCommandQueue>)q;
        id<MTLBuffer> input = (__bridge id<MTLBuffer>)src;
        id<MTLBuffer> output = (__bridge id<MTLBuffer>)dst;
        if (input.device != queue.device || output.device != queue.device || input.length < bytes ||
            output.length < bytes)
            return false;
        const float rgba[] = {.75f, .5f, .25f, 1.f};
        id<MTLBuffer> pixel = [queue.device newBufferWithBytes:rgba
                                                        length:sizeof(rgba)
                                                       options:MTLResourceStorageModeShared];
        id<MTLCommandBuffer> work = [queue commandBuffer];
        id<MTLBlitCommandEncoder> blit = [work blitCommandEncoder];
        if (!pixel || !blit)
            return false;
        [blit copyFromBuffer:input sourceOffset:0 toBuffer:output destinationOffset:0 size:bytes];
        [blit copyFromBuffer:pixel
                 sourceOffset:0
                     toBuffer:output
            destinationOffset:0
                         size:sizeof(rgba)];
        [blit endEncoding];
        [work commit];
        return true;
    }
}
#else
#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
static auto symbol(const char *name) {
    auto driver = GetModuleHandleW(L"nvcuda.dll");
    return driver ? GetProcAddress(driver, name) : nullptr;
}
#else
#include <dlfcn.h>
static auto symbol(const char *name) {
    static auto driver = dlopen("libcuda.so.1", RTLD_NOLOAD | RTLD_LAZY);
    return driver ? dlsym(driver, name) : nullptr;
}
#endif
static constexpr auto support = kOfxImageEffectPropCudaRenderSupported;
static constexpr auto enabled = kOfxImageEffectPropCudaEnabled;
static constexpr auto command = kOfxImageEffectPropCudaStream;
static bool copy(void *q, void *src, void *dst, size_t bytes) {
    using Move = int (*)(uint64_t, uint64_t, size_t, void *);
    using Fill = int (*)(uint64_t, unsigned, size_t, void *);
    auto move = reinterpret_cast<Move>(symbol("cuMemcpyDtoDAsync_v2"));
    auto fill = reinterpret_cast<Fill>(symbol("cuMemsetD32Async"));
    if (!move || !fill || move(uintptr_t(dst), uintptr_t(src), bytes, q))
        return false;
    const float rgba[] = {.75f, .5f, .25f, 1.f};
    for (unsigned i = 0; i < 4; i++) {
        unsigned bits;
        std::memcpy(&bits, &rgba[i], sizeof(bits));
        if (fill(uintptr_t(dst) + sizeof(float) * i, bits, 1, q))
            return false;
    }
    return true;
}
#endif

static OfxHost *host;
static void attach(OfxHost *h) { host = h; }
static OfxStatus enter(const char *action, const void *handle, OfxPropertySetHandle in,
                       OfxPropertySetHandle) {
    auto suite = [](const char *name) { return host->fetchSuite(host->host, name, 1); };
    auto p = static_cast<const OfxPropertySuiteV1 *>(suite(kOfxPropertySuite));
    auto fx = static_cast<const OfxImageEffectSuiteV1 *>(suite(kOfxImageEffectSuite));
    auto effect = (OfxImageEffectHandle)handle;
    OfxPropertySetHandle props = nullptr;
    if (!std::strcmp(action, kOfxActionDescribe)) {
        char *available = nullptr;
        if (p->propGetString(host->host, support, 0, &available) || std::strcmp(available, "true"))
            return kOfxStatErrMissingHostFeature;
        fx->getPropertySet(effect, &props);
        p->propSetString(props, kOfxImageEffectPropSupportedContexts, 0,
                         kOfxImageEffectContextFilter);
        p->propSetString(props, kOfxImageEffectPropSupportedPixelDepths, 0, kOfxBitDepthFloat);
        p->propSetString(props, kOfxImageEffectPropCPURenderSupported, 0, "false");
#ifndef __APPLE__
        p->propSetString(props, kOfxImageEffectPropCudaStreamSupported, 0, "true");
#endif
        return p->propSetString(props, support, 0, "true");
    }
    if (!std::strcmp(action, kOfxImageEffectActionDescribeInContext)) {
        for (auto name : {"Source", "Output"}) {
            fx->clipDefine(effect, name, &props);
            p->propSetString(props, kOfxImageEffectPropSupportedComponents, 0,
                             kOfxImageComponentRGBA);
        }
        return kOfxStatOK;
    }
    bool render = !std::strcmp(action, kOfxImageEffectActionRender);
    if (!render && std::strcmp(action, kOfxImageEffectActionBeginSequenceRender) &&
        std::strcmp(action, kOfxImageEffectActionEndSequenceRender))
        return kOfxStatReplyDefault;
    int use = 0;
    void *queue = nullptr;
    if (p->propGetInt(in, enabled, 0, &use) || use != 1 ||
        p->propGetPointer(in, command, 0, &queue) || !queue)
        return kOfxStatErrMissingHostFeature;
    if (!render)
        return kOfxStatOK;
    double time = 0;
    int rect[4]{};
    p->propGetDouble(in, kOfxPropTime, 0, &time);
    p->propGetIntN(in, kOfxImageEffectPropRenderWindow, 4, rect);
    void *data[2]{};
    OfxPropertySetHandle image[2]{};
    int stride[2]{};
    for (int i = 0; i < 2; ++i) {
        OfxImageClipHandle clip;
        if (fx->clipGetHandle(effect, i == 0 ? "Source" : "Output", &clip, nullptr) ||
            fx->clipGetImage(clip, time, nullptr, &image[i]) ||
            p->propGetPointer(image[i], kOfxImagePropData, 0, &data[i]) || !data[i] ||
            p->propGetInt(image[i], kOfxImagePropRowBytes, 0, &stride[i]) || stride[i] <= 0)
            return kOfxStatFailed;
    }
    bool ok = stride[0] == stride[1] &&
              copy(queue, data[0], data[1], size_t(stride[0]) * (rect[3] - rect[1]));
    for (auto im : image)
        fx->clipReleaseImage(im);
    return ok ? kOfxStatOK : kOfxStatGPURenderFailed;
}
OfxExport int OfxGetNumberOfPlugins() { return 1; }
OfxExport OfxPlugin *OfxGetPlugin(int i) {
    static OfxPlugin p = {
        kOfxImageEffectPluginApi, 1, "org.rimfx.tests.device", 1, 0, attach, enter};
    return i == 0 ? &p : nullptr;
}
