#pragma once
// The helper has one render thread. A compatibility context is needed for the
// immediate-mode overlays shipped before 1.5. Never touch the editor's context.
#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX
#endif
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
struct Context {
    HWND window = nullptr;
    HDC dc = nullptr;
    HGLRC gl = nullptr;
    bool open() {
        window = CreateWindowExW(0, L"STATIC", L"", WS_POPUP, 0, 0, 1, 1, nullptr, nullptr,
                                 GetModuleHandleW(nullptr), nullptr);
        if (!window || !(dc = GetDC(window)))
            return false;
        PIXELFORMATDESCRIPTOR fmt{};
        fmt.nSize = sizeof(fmt);
        fmt.nVersion = 1;
        fmt.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL;
        fmt.iPixelType = PFD_TYPE_RGBA;
        fmt.cColorBits = 32;
        fmt.cAlphaBits = 8;
        int n = ChoosePixelFormat(dc, &fmt);
        if (!n || !SetPixelFormat(dc, n, &fmt))
            return false;
        gl = wglCreateContext(dc);
        return gl && current();
    }
    bool current() { return wglMakeCurrent(dc, gl); }
    static void *find(const char *name) {
        auto result = wglGetProcAddress(name);
        if (result && uintptr_t(result) > 3 && uintptr_t(result) != ~uintptr_t(0))
            return reinterpret_cast<void *>(result);
        return reinterpret_cast<void *>(GetProcAddress(GetModuleHandleW(L"opengl32.dll"), name));
    }
    ~Context() {
        if (gl) {
            wglMakeCurrent(nullptr, nullptr);
            wglDeleteContext(gl);
        }
        if (dc)
            ReleaseDC(window, dc);
        if (window)
            DestroyWindow(window);
    }
};
#else
#include <dlfcn.h>
#ifdef __APPLE__
#define GL_SILENCE_DEPRECATION
#include <OpenGL/OpenGL.h>
struct Context {
    CGLContextObj gl = nullptr;
    bool open() {
        CGLPixelFormatObj fmt = nullptr;
        GLint n = 0;
        CGLPixelFormatAttribute attributes[] = {kCGLPFAAllowOfflineRenderers, kCGLPFAColorSize,
                                                CGLPixelFormatAttribute(32),
                                                CGLPixelFormatAttribute(0)};
        if (CGLChoosePixelFormat(attributes, &fmt, &n) != kCGLNoError || !fmt)
            return false;
        auto result = CGLCreateContext(fmt, nullptr, &gl);
        CGLReleasePixelFormat(fmt);
        return result == kCGLNoError && current();
    }
    bool current() { return CGLSetCurrentContext(gl) == kCGLNoError; }
    static void *find(const char *name) { return dlsym(RTLD_DEFAULT, name); }
    ~Context() {
        if (gl) {
            CGLSetCurrentContext(nullptr);
            CGLReleaseContext(gl);
        }
    }
};
#else
// Load EGL at runtime. Machines with no EGL can still run CPU-only plug-ins.
// Prefer Mesa's surfaceless platform in headless sessions.
struct Context {
    using H = void *;
    H egl = nullptr, display = nullptr, surface = nullptr, gl = nullptr;
    unsigned (*makeCurrent)(H, H, H, H) = nullptr;
    using Proc = void (*)();
    Proc (*resolve)(const char *) = nullptr;
    template <class T> T get(const char *name) { return reinterpret_cast<T>(dlsym(egl, name)); }
    bool open() {
        egl = dlopen("libEGL.so.1", RTLD_NOW | RTLD_LOCAL);
        if (!egl)
            return false;
        auto platform = get<H (*)(unsigned, H, const intptr_t *)>("eglGetPlatformDisplay");
        auto def = get<H (*)(H)>("eglGetDisplay");
        auto init = get<unsigned (*)(H, int *, int *)>("eglInitialize");
        auto bind = get<unsigned (*)(unsigned)>("eglBindAPI");
        auto choose = get<unsigned (*)(H, const int *, H *, int, int *)>("eglChooseConfig");
        auto pbuffer = get<H (*)(H, H, const int *)>("eglCreatePbufferSurface");
        auto create = get<H (*)(H, H, H, const int *)>("eglCreateContext");
        makeCurrent = get<decltype(makeCurrent)>("eglMakeCurrent");
        resolve = get<decltype(resolve)>("eglGetProcAddress");
        if (!def || !init || !bind || !choose || !pbuffer || !create || !makeCurrent || !resolve)
            return false;
        if (platform)
            display = platform(0x31dd, nullptr, nullptr);
        if (!display || !init(display, nullptr, nullptr)) {
            display = def(nullptr);
            if (!display || !init(display, nullptr, nullptr))
                return false;
        }
        constexpr int end = 0x3038;
        const int attrs[] = {0x3033, 1, 0x3040, 8, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, end};
        const int size[] = {0x3057, 1, 0x3056, 1, end};
        H config = nullptr;
        int n = 0;
        if (!bind(0x30a2) || !choose(display, attrs, &config, 1, &n) || !n)
            return false;
        surface = pbuffer(display, config, size);
        gl = create(display, config, nullptr, nullptr);
        return surface && gl && current();
    }
    bool current() { return makeCurrent(display, surface, surface, gl); }
    H find(const char *name) { return reinterpret_cast<H>(resolve(name)); }
    ~Context() {
        if (gl) {
            makeCurrent(display, nullptr, nullptr, nullptr);
            if (auto destroy = get<unsigned (*)(H, H)>("eglDestroyContext"))
                destroy(display, gl);
        }
        if (surface)
            if (auto destroy = get<unsigned (*)(H, H)>("eglDestroySurface"))
                destroy(display, surface);
        if (display)
            if (auto term = get<unsigned (*)(H)>("eglTerminate"))
                term(display);
        if (egl)
            dlclose(egl);
    }
};
#endif
#endif
