#pragma once
#include "context.hpp"
// System GL is optional. Only advertise the suite with a complete compatibility
// context and framebuffer API. All supported desktop targets use the 64-bit ABI.
struct GL : Context {
    using U = unsigned;
    static constexpr U texture = 0x0de1, frame = 0x8d40, attachment = 0x8ce0, rgba = 0x1908;
    void (*GenTextures)(int, U *);
    void (*DeleteTextures)(int, const U *);
    void (*BindTexture)(U, U);
    void (*TexParameteri)(U, U, int);
    void (*TexImage2D)(U, int, int, int, int, int, U, U, const void *);
    void (*ReadPixels)(int, int, int, int, U, U, void *);
    void (*GenFramebuffers)(int, U *);
    void (*DeleteFramebuffers)(int, const U *);
    void (*BindFramebuffer)(U, U);
    void (*FramebufferTexture2D)(U, U, U, U, int);
    U (*CheckFramebufferStatus)(U);
    void (*Viewport)(int, int, int, int);
    void (*MatrixMode)(U);
    void (*LoadIdentity)();
    void (*LoadMatrixd)(const double *);
    void (*ClearColor)(float, float, float, float);
    void (*Clear)(U);
    void (*PixelStorei)(U, int);
    void (*Disable)(U);
    template <class T> bool symbol(T &dst, const char *name) {
        dst = reinterpret_cast<T>(find(name));
        if (!dst)
            dst = reinterpret_cast<T>(find((string(name) + "EXT").c_str()));
        return dst != nullptr;
    }
    bool open() {
#define LOOKUP(fn) symbol(fn, "gl" #fn)
        return Context::open() && LOOKUP(GenTextures) && LOOKUP(DeleteTextures) &&
               LOOKUP(BindTexture) && LOOKUP(TexParameteri) && LOOKUP(TexImage2D) &&
               LOOKUP(ReadPixels) && LOOKUP(GenFramebuffers) && LOOKUP(DeleteFramebuffers) &&
               LOOKUP(BindFramebuffer) && LOOKUP(FramebufferTexture2D) &&
               LOOKUP(CheckFramebufferStatus) && LOOKUP(Viewport) && LOOKUP(MatrixMode) &&
               LOOKUP(LoadIdentity) && LOOKUP(LoadMatrixd) && LOOKUP(ClearColor) && LOOKUP(Clear) &&
               LOOKUP(PixelStorei) && LOOKUP(Disable);
#undef LOOKUP
    }
    bool available() {
        static const bool ready = open();
        return ready && current();
    }
};
static GL gl;

struct Surface {
    using U = unsigned;
    U fbo = 0;
    vector<U> textures;
    static constexpr U types[] = {0x1401, 0x1403, 0x140b, 0x1406};
    static constexpr U formats[] = {0x8058, 0x805b, 0x881a, 0x8814};
    U upload(int w, int h, int depth, const unsigned char *data, int stride) {
        U name = 0;
        gl.GenTextures(1, &name);
        if (!name)
            return 0;
        textures.push_back(name);
        gl.BindTexture(GL::texture, name);
        gl.TexParameteri(GL::texture, 0x2801, 0x2601);
        gl.TexParameteri(GL::texture, 0x2800, 0x2601);
        gl.PixelStorei(0x0cf5, 1);
        vector<unsigned char> packed;
        if (data && stride < 0) {
            packed.resize(size_t(-stride) * h);
            for (int64_t y = 0; y < h; ++y)
                std::memcpy(packed.data() - y * stride, data + y * stride, -stride);
            data = packed.data();
        }
        gl.TexImage2D(GL::texture, 0, formats[depth], w, h, 0, GL::rgba, types[depth], data);
        gl.BindTexture(GL::texture, 0);
        return name;
    }
    bool target(U texture, int w, int h, const double *m) {
        if (!texture)
            return false;
        gl.GenFramebuffers(1, &fbo);
        if (!fbo)
            return false;
        gl.BindFramebuffer(GL::frame, fbo);
        gl.FramebufferTexture2D(GL::frame, GL::attachment, GL::texture, texture, 0);
        if (gl.CheckFramebufferStatus(GL::frame) != 0x8cd5)
            return false;
        gl.Viewport(0, 0, w, h);
        gl.Disable(0x0c11);
        gl.Disable(0x0b71);
        gl.Disable(0x0be2);
        gl.Disable(GL::texture);
        gl.ClearColor(0, 0, 0, 0);
        gl.Clear(0x4000);
        // Map canonical positions to homogeneous viewport coordinates.
        double proj[16] = {};
        proj[10] = -1;
        for (int j : {0, 1, 2}) {
            int k = j == 2 ? 12 : j * 4;
            proj[k] = 2. * m[j * 3] / w - m[j * 3 + 2];
            proj[k + 1] = 2. * m[j * 3 + 1] / h - m[j * 3 + 2];
            proj[k + 3] = m[j * 3 + 2];
        }
        gl.MatrixMode(0x1701);
        gl.LoadMatrixd(proj);
        gl.MatrixMode(0x1700);
        gl.LoadIdentity();
        return true;
    }
    void read(int w, int h, int depth, void *data) {
        gl.BindFramebuffer(GL::frame, fbo);
        gl.PixelStorei(0x0d05, 1);
        gl.ReadPixels(0, 0, w, h, GL::rgba, types[depth], data);
    }
    ~Surface() {
        if (fbo) {
            gl.BindFramebuffer(GL::frame, 0);
            gl.DeleteFramebuffers(1, &fbo);
        }
        if (!textures.empty())
            gl.DeleteTextures(int(textures.size()), textures.data());
    }
};
static OfxImageEffectOpenGLRenderSuiteV1 textures = {
    [](Clip *c, double t, const char *format, const OfxRectD *, Props **out) {
        if (!c || !out)
            return kOfxStatErrBadHandle;
        *out = nullptr;
        for (auto &im : c->images) {
            if (std::abs(im.time - t) > 1e-6 || !im.get(kOfxImageEffectPropOpenGLTextureIndex))
                continue;
            if (format && !im.has(kOfxImageEffectPropPixelDepth, format))
                return kOfxStatErrUnsupported;
            ++im.references;
            *out = &im;
            return kOfxStatOK;
        }
        return kOfxStatFailed;
    },
    [](Props *p) { return images.clipReleaseImage(p); },
    []() { return kOfxStatReplyDefault; },
};
extern "C" void ofx_overlay(void *, const unsigned char *, int, int);
static int legacyDraw(OfxInteract &i, const Event &e, Props *in) {
    if (!gl.available())
        return kOfxStatErrMissingHostFeature;
    if (size_t(e.w) * e.h > 16 * 1024 * 1024)
        return kOfxStatErrMemory;
    Surface target;
    if (!target.target(target.upload(e.w, e.h, 0, nullptr, 0), e.w, e.h, e.projection))
        return kOfxStatFailed;
    int status = i.action(kOfxInteractActionDraw, in);
    if (status == kOfxStatOK) {
        vector<unsigned char> rgba(size_t(e.w) * e.h * 4);
        target.read(e.w, e.h, 0, rgba.data());
        ofx_overlay(e.sink, rgba.data(), e.w, e.h);
    }
    return status;
}
