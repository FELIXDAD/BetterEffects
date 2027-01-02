// An independent plug-in exercising all seven parametric calls, modal dispatch
// and animated-control feedback through the public host API.
#include "ofxImageEffect.h"
#include "ofxParametricParam.h"
#include "ofxDialog.h"
#include <cmath>
#include <initializer_list>
#include <cstring>

static OfxHost *host;
static void attach(OfxHost *h) { host = h; }
static bool requested;
static OfxParamHandle statusParam;
static OfxStatus enter(const char *action, const void *handle, OfxPropertySetHandle in,
                       OfxPropertySetHandle) {
    auto suite = [&](const char *name) { return host->fetchSuite(host->host, name, 1); };
    auto prop = static_cast<const OfxPropertySuiteV1 *>(suite(kOfxPropertySuite));
    auto fx = static_cast<const OfxImageEffectSuiteV1 *>(suite(kOfxImageEffectSuite));
    auto par = static_cast<const OfxParameterSuiteV1 *>(suite(kOfxParameterSuite));
    auto curves =
        static_cast<const OfxParametricParameterSuiteV1 *>(suite(kOfxParametricParameterSuite));
    auto dialog = static_cast<const OfxDialogSuiteV1 *>(suite(kOfxDialogSuite));
    if (!prop || !fx || !par || !curves || !dialog ||
        host->fetchSuite(host->host, kOfxDialogSuite, 2))
        return kOfxStatErrMissingHostFeature;
    if (!std::strcmp(action, kOfxActionLoad))
        return dialog->RequestDialog(nullptr) == kOfxStatFailed ? kOfxStatOK : kOfxStatFailed;
    if (!std::strcmp(action, kOfxActionDialog)) {
        if (!requested || handle != &statusParam ||
            dialog->NotifyRedrawPending() != kOfxStatReplyDefault ||
            dialog->RequestDialog(nullptr) != kOfxStatFailed)
            return kOfxStatErrValue;
        requested = false;
        return par->paramSetValue(statusParam, 42.);
    }
    auto effect = (OfxImageEffectHandle)handle;
    OfxPropertySetHandle props = nullptr;
    if (!std::strcmp(action, kOfxActionDescribe)) {
        fx->getPropertySet(effect, &props);
        prop->propSetString(props, kOfxImageEffectPropSupportedContexts, 0,
                            kOfxImageEffectContextFilter);
        return prop->propSetString(props, kOfxImageEffectPropSupportedPixelDepths, 0,
                                   kOfxBitDepthByte);
    }
    if (!std::strcmp(action, kOfxImageEffectActionDescribeInContext)) {
        for (auto name : {"Source", "Output"}) {
            fx->clipDefine(effect, name, &props);
            prop->propSetString(props, kOfxImageEffectPropSupportedComponents, 0,
                                kOfxImageComponentRGBA);
        }
        OfxParamSetHandle set;
        fx->getParamSet(effect, &set);
        par->paramDefine(set, kOfxParamTypeParametric, "Lookup", &props);
        prop->propSetInt(props, kOfxParamPropParametricDimension, 0, 2);
        prop->propSetString(props, kOfxPropLabel, 0, "R");
        prop->propSetString(props, kOfxPropLabel, 1, "G");
        par->paramDefine(set, kOfxParamTypePushButton, "Settings", &props);
        par->paramDefine(set, kOfxParamTypeDouble, "Value", &props);
        OfxParamHandle p;
        int n;
        double x, y;
        if (par->paramGetHandle(set, "Lookup", &p, nullptr) ||
            curves->parametricParamGetValue(p, 0, 0, .4, &y) || std::abs(y - .4) > 1e-8 ||
            curves->parametricParamGetNControlPoints(p, 2, 0, &n) != kOfxStatErrBadIndex ||
            curves->parametricParamDeleteAllControlPoints(p, 1) ||
            curves->parametricParamAddControlPoint(p, 1, 0, 0, 0, false) ||
            curves->parametricParamAddControlPoint(p, 1, 0, 1, 1, false) ||
            curves->parametricParamSetNthControlPoint(p, 1, 0, 1, 1, .5, false) ||
            curves->parametricParamAddControlPoint(p, 1, 0, .5, .75, false) ||
            curves->parametricParamGetNthControlPoint(p, 1, 0, 1, &x, &y) || x != .5 || y != .75 ||
            curves->parametricParamDeleteControlPoint(p, 1, 1) ||
            curves->parametricParamGetNControlPoints(p, 1, 0, &n) || n != 2)
            return kOfxStatErrValue;
        return kOfxStatOK;
    }
    if (!std::strcmp(action, kOfxActionCreateInstance) ||
        !std::strcmp(action, kOfxActionInstanceChanged)) {
        OfxParamSetHandle set;
        OfxParamHandle p;
        fx->getParamSet(effect, &set);
        par->paramGetHandle(set, "Value", &statusParam, nullptr);
        par->paramGetHandle(set, "Lookup", &p, nullptr);
        char *name = nullptr;
        if (in && !prop->propGetString(in, kOfxPropName, 0, &name) &&
            !std::strcmp(name, "Settings")) {
            int result = dialog->RequestDialog(&statusParam);
            requested = true;
            return result;
        }
        double x, y;
        if (curves->parametricParamGetValue(p, 0, 0, .5, &x) ||
            curves->parametricParamGetValue(p, 1, 0, .5, &y) || y != .25)
            return kOfxStatErrValue;
        return par->paramSetValue(statusParam, x + y);
    }
    return kOfxStatReplyDefault;
}
OfxExport int OfxGetNumberOfPlugins() { return 1; }
OfxExport OfxPlugin *OfxGetPlugin(int i) {
    static OfxPlugin p = {
        kOfxImageEffectPluginApi, 1, "org.rimfx.tests.interact", 1, 0, attach, enter};
    return i == 0 ? &p : nullptr;
}
