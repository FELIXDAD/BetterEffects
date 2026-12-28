#define WIN32_LEAN_AND_MEAN
#define NOGDI
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#include "table.h"
typedef unsigned int GLenum; typedef void *HGL; typedef void *DC;
static int mode, many; static FILE *out; static int lines;
/* 1: no context; 2: only the system's old OpenGL; 3: no framebuffer is complete; 4: no memory for textures; 5: no function of an extension */
static void say(const char *f, ...) { va_list a; if (!out || lines++ > 4000) return; va_start(a, f); fprintf(out, "%lu ", GetCurrentThreadId()); vfprintf(out, f, a); fputc('\n', out); fflush(out); va_end(a); }
BOOL WINAPI DllMain(HINSTANCE h, DWORD why, void *r) {
  if (why == DLL_PROCESS_ATTACH) { char *m = getenv("GLSTUB"), *l = getenv("GLSTUB_LOG"); mode = m ? atoi(m) : 0; if (l) out = fopen(l, "a");
    HMODULE sys = LoadLibraryA("C:\\Windows\\System32\\opengl32.dll"); say("== mode %d, real %p, own %p", mode, sys, h); if (!sys || (void*)sys == (void*)h) return FALSE; table(sys); }
  return TRUE; }
HGL WINAPI s_wglCreateContext(DC dc) { HGL c = mode == 1 ? 0 : ((HGL (WINAPI*)(DC))p_wglCreateContext)(dc); say("wglCreateContext -> %p, error %lu", c, GetLastError()); return c; }
BOOL WINAPI s_wglDeleteContext(HGL c) { BOOL ok = ((BOOL (WINAPI*)(HGL))p_wglDeleteContext)(c); say("wglDeleteContext %p -> %d", c, ok); return ok; }
BOOL WINAPI s_wglMakeCurrent(DC dc, HGL c) { BOOL ok = ((BOOL (WINAPI*)(DC, HGL))p_wglMakeCurrent)(dc, c); say("wglMakeCurrent %p -> %d", c, ok); return ok; }
const unsigned char *WINAPI s_glGetString(GLenum n) { const unsigned char *t = ((const unsigned char *(WINAPI*)(GLenum))p_glGetString)(n);
  if (mode == 2) t = (const unsigned char*)(n == 0x1F00 ? "Microsoft Corporation" : n == 0x1F01 ? "GDI Generic" : n == 0x1F02 ? "1.1.0" : "GL_WIN_swap_hint GL_EXT_bgra");
  say("glGetString %x: %.60s", n, t ? (const char*)t : "null"); return t; }
static unsigned (WINAPI *check)(unsigned), (WINAPI *checkext)(unsigned);
static unsigned WINAPI s_check(unsigned t) { unsigned r = check(t); if (mode == 3) r = 0x8CDD; say("glCheckFramebufferStatus -> %x", r); return r; }
static unsigned WINAPI s_checkext(unsigned t) { unsigned r = checkext(t); if (mode == 3) r = 0x8CDD; say("glCheckFramebufferStatusEXT -> %x", r); return r; }
static void (WINAPI *store)(GLenum, int, GLenum, int, int), (WINAPI *storeext)(GLenum, int, GLenum, int, int), (WINAPI *storeb)(GLenum, GLenum, int, int);
static void WINAPI s_store(GLenum a, int s, GLenum f, int w, int h) { say("glRenderbufferStorageMultisample %d samples, format %x, %dx%d", s, f, w, h); store(a, s, f, w, h); }
static void WINAPI s_storeext(GLenum a, int s, GLenum f, int w, int h) { say("glRenderbufferStorageMultisampleEXT %d samples, format %x, %dx%d", s, f, w, h); storeext(a, s, f, w, h); }
static void WINAPI s_storeb(GLenum a, GLenum f, int w, int h) { say("glRenderbufferStorage format %x, %dx%d", f, w, h); storeb(a, f, w, h); }
void *WINAPI s_wglGetProcAddress(const char *n) { void *p = ((void *(WINAPI*)(const char*))p_wglGetProcAddress)(n);
  if (mode == 2 || mode == 5) p = 0; say("wglGetProcAddress %s%s", n, p ? "" : ": none"); if (!p) return 0;
  if (!strcmp(n, "glCheckFramebufferStatus")) { *(void**)&check = p; return s_check; } if (!strcmp(n, "glCheckFramebufferStatusEXT")) { *(void**)&checkext = p; return s_checkext; }
  if (!strcmp(n, "glRenderbufferStorageMultisample")) { *(void**)&store = p; return s_store; } if (!strcmp(n, "glRenderbufferStorageMultisampleEXT")) { *(void**)&storeext = p; return s_storeext; }
  if (!strcmp(n, "glRenderbufferStorage") || !strcmp(n, "glRenderbufferStorageEXT")) { *(void**)&storeb = p; return s_storeb; }
  return p; }
void WINAPI s_glTexImage2D(GLenum t, int l, int f, int w, int h, int b, GLenum fmt, GLenum ty, const void *d) { say("glTexImage2D target %x level %d internal %x %dx%d format %x type %x data %d", t, l, f, w, h, fmt, ty, d != 0); if (mode == 4 && w >= 320) { many++; return; }
  ((void (WINAPI*)(GLenum, int, int, int, int, int, GLenum, GLenum, const void*))p_glTexImage2D)(t, l, f, w, h, b, fmt, ty, d); }
GLenum WINAPI s_glGetError(void) { GLenum e = ((GLenum (WINAPI*)(void))p_glGetError)(); if (mode == 4 && many) { many = 0; e = 0x505; } if (e) say("glGetError -> %x", e); return e; }
void WINAPI s_glReadPixels(int x, int y, int w, int h, GLenum f, GLenum t, void *d) { say("glReadPixels %d,%d %dx%d format %x type %x", x, y, w, h, f, t); ((void (WINAPI*)(int, int, int, int, GLenum, GLenum, void*))p_glReadPixels)(x, y, w, h, f, t, d); }
void WINAPI s_glGetIntegerv(GLenum n, int *v) { ((void (WINAPI*)(GLenum, int*))p_glGetIntegerv)(n, v); if (n == 0x0D33) say("GL_MAX_TEXTURE_SIZE %d", *v); }
