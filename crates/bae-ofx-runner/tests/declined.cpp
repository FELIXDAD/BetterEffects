// The file exports three effects. Each has a different reason to decline this host.
#include "ofxImageEffect.h"
#include "ofxGPURender.h"
#include "ofxMessage.h"
#include <cstdio>
#include <cstdlib>
#include <cstring>

static OfxHost *host;
static void attach(OfxHost *h) { host = h; }

template <int Mode>
static OfxStatus enter(const char *action, const void *effect, OfxPropertySetHandle,
                       OfxPropertySetHandle) {
    auto suite = [&](const char *name) { return host->fetchSuite(host->host, name, 1); };
    auto prop = static_cast<const OfxPropertySuiteV1 *>(suite(kOfxPropertySuite));
    auto msg = static_cast<const OfxMessageSuiteV1 *>(suite(kOfxMessageSuite));
    if (!prop || !msg)
        return kOfxStatErrMissingHostFeature;
    if (!std::strcmp(action, kOfxActionLoad)) {
        char *name = nullptr;
        if (prop->propGetString(host->host, kOfxPropName, 0, &name) || !name ||
            std::strcmp(name, "rimfx"))
            return kOfxStatErrValue;
        if (Mode != 2) {
            msg->message(nullptr, kOfxMessageError, "test", "%s",
                         Mode == 0 ? "This host is not supported" : "Separate licence required");
            return kOfxStatFailed;
        }
        return kOfxStatOK;
    }
    if (!std::strcmp(action, kOfxActionDescribe)) {
        auto fx = static_cast<const OfxImageEffectSuiteV1 *>(suite(kOfxImageEffectSuite));
        OfxPropertySetHandle props = nullptr;
        fx->getPropertySet((OfxImageEffectHandle)effect, &props);
        return prop->propSetString(props, kOfxImageEffectPropCPURenderSupported, 0, "false");
    }
    return kOfxStatReplyDefault;
}

OfxExport int OfxGetNumberOfPlugins() {
    if (auto path = std::getenv("OFX_SCAN_MARKER"))
        if (auto file = std::fopen(path, "ab")) {
            std::fputc('x', file);
            std::fclose(file);
        }
    return 3;
}
OfxExport OfxPlugin *OfxGetPlugin(int i) {
    static OfxPlugin plugins[] = {
        {kOfxImageEffectPluginApi, 1, "org.rimfx.tests.host", 1, 0, attach, enter<0>},
        {kOfxImageEffectPluginApi, 1, "org.rimfx.tests.licence", 1, 0, attach, enter<1>},
        {kOfxImageEffectPluginApi, 1, "org.rimfx.tests.gpu", 1, 0, attach, enter<2>},
    };
    return i >= 0 && i < 3 ? &plugins[i] : nullptr;
}
