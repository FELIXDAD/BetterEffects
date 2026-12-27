// An After Effects effect in C++ that fills its layer with one color, for checking that a plug-in's C++
// runtime and the one inside bae-aex-runner.exe do not disturb each other. Everything that needs the
// runtime is used on the way to the color: what is made before main, exceptions through several calls,
// threads, what every thread has for itself, memory, types known at run time. It says of After Effects'
// structs only what it uses, by where that is. No code of Adobe's.
//
//   cl /nologo /std:c++17 /O2 /EHsc /MD /LD /DPLUG_NAME="BAE Cpp" /DPLUG_R=230 /DPLUG_G=40 /DPLUG_B=200 test_plug_in.cpp /Fe:cpp.aex
//   (/MD: the runtime of the system, VCRUNTIME140.dll and MSVCP140.dll; /MT: one of its own)
//
// TEST_PLUG_IN_LOG names a file that every call writes a line into.
#include <windows.h>

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <map>
#include <memory>
#include <mutex>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>

#define TEXT_OF(x) #x
#define TEXT_(x) TEXT_OF(x)
#ifdef _DLL
#define KIND "shared runtime"
#else
#define KIND "own runtime"
#endif

namespace {
struct Said {
    std::mutex lock;
    std::map<std::string, int> calls;
    std::string started = "made before the first call";
    void line(const std::string &what) {
        std::lock_guard<std::mutex> held(lock);
        int count = ++calls[what];
        if (const char *to = std::getenv("TEST_PLUG_IN_LOG"))
            if (FILE *file = std::fopen(to, "a")) {
                std::fprintf(file, "%s [%s] %s, time %d\n", TEXT_(PLUG_NAME), KIND, what.c_str(), count);
                std::fclose(file);
            }
    }
    ~Said() { line("unloaded, its objects are destroyed"); }
};
Said said;  // (Made while the library is loaded.)

std::atomic<int> threads_ended{0};
struct Ends {
    std::string of = "a thread";
    ~Ends() { threads_ended += of.empty() ? 0 : 1; }
};
thread_local Ends ends;

struct Shape { virtual ~Shape() = default; virtual int part() const = 0; };
struct Red : Shape { int part() const override { return PLUG_R; } };
struct Green : Shape { int part() const override { return PLUG_G; } };
struct Blue : Shape { int part() const override { return PLUG_B; } };

struct Broken : std::runtime_error {
    int value;
    Broken(int value) : std::runtime_error("thrown for " + std::to_string(value)), value(value) {}
};
int deep(int value, int levels) {
    std::vector<std::string> kept(levels + 1, std::string(100, 'x'));  // (Destroyed on the way up.)
    if (levels == 0) throw Broken(value);
    return deep(value, levels - 1) + int(kept.size());
}

// `part` as somebody gets it who trusts nothing: thrown, caught as its base, asked what it is, on a thread.
int through_all(const Shape &shape) {
    int got = -1;
    std::string wrong;
    std::thread work([&] {
        ends.of = "one that threw";
        try {
            deep(shape.part(), 20);
        } catch (const std::exception &error) {
            if (auto *broken = dynamic_cast<const Broken *>(&error)) got = broken->value;
            if (std::string(error.what()) != "thrown for " + std::to_string(shape.part())) wrong = error.what();
        }
    });
    work.join();
    if (!wrong.empty() || got != shape.part()) std::abort();
    return got;
}

std::string runtime() {
    std::string all;
    for (const char *name : {"VCRUNTIME140.dll", "VCRUNTIME140_1.dll", "MSVCP140.dll", "ucrtbase.dll"}) {
        char path[MAX_PATH] = "";
        HMODULE there = GetModuleHandleA(name);
        if (there) GetModuleFileNameA(there, path, MAX_PATH);
        all += std::string(" ") + name + "=" + (there ? path : "not loaded");
    }
    return all;
}

struct Answer { uint32_t version; char name[32]; void *kept; int32_t params; };
struct Picture { void *reserved[2]; int32_t flags; uint8_t *pixels; int32_t row, width, height; };
using HasEffect = int32_t (*)(void *, const char *, const char *, const char *, const char *, int32_t, int32_t, int32_t,
                              int32_t, const char *);
enum { START = 1, END = 3, PARAMS = 4, RENDER = 11 };
}  // namespace

extern "C" __declspec(dllexport) int32_t PluginDataEntryFunction2(void *host, HasEffect has_effect, void *, const char *,
                                                                  const char *) {
    if (!has_effect) return 1;
    return has_effect(host, TEXT_(PLUG_NAME), TEXT_(PLUG_NAME), "BAE Test", "Main", 'eFKT', 13, 28, 0, "");
}

extern "C" __declspec(dllexport) int32_t Main(int32_t command, void *, Answer *answer, void *, Picture *output, void *) {
    switch (command) {
    case START:
        if (said.started.empty()) return 1;
        answer->version = 1 << 19;
        said.line("started," + runtime());
        break;
    case PARAMS: answer->params = 1; break;
    case END: said.line("ended, " + std::to_string(threads_ended.load()) + " threads of its own ended"); break;
    case RENDER: {
        std::vector<std::unique_ptr<Shape>> parts;
        parts.push_back(std::make_unique<Red>());
        parts.push_back(std::make_unique<Green>());
        parts.push_back(std::make_unique<Blue>());
        uint8_t pixel[4] = {255};
        for (size_t i = 0; i < parts.size(); i++) pixel[i + 1] = uint8_t(through_all(*parts[i]));
        for (int32_t y = 0; y < output->height; y++)
            for (int32_t x = 0; x < output->width; x++)
                for (int i = 0; i < 4; i++) output->pixels[ptrdiff_t(y) * output->row + x * 4 + i] = pixel[i];
        said.line("drew a frame");
        break;
    }
    default: break;
    }
    return 0;
}
