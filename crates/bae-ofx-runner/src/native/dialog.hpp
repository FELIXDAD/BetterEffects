#pragma once
#include "ofxDialog.h"

// Only a user edit on the helper's main thread can schedule a modal action.
// Never pop up a dialog from discovery, a frame or a worker callback.
struct PendingDialog {
    bool requested = false;
    void *data = nullptr;
};
static thread_local PendingDialog *pending = nullptr;
static OfxDialogSuiteV1 dialogs = {
    [](void *data) {
        if (!pending || pending->requested)
            return kOfxStatFailed;
        pending->data = data;
        pending->requested = true;
        return kOfxStatOK;
    },
    []() { return kOfxStatReplyDefault; },
};
