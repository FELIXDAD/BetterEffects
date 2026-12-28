# make.py: opengl32.dll for tests: hands everything on to the system's, says what is asked of it, and fails as GLSTUB says
import os, re, subprocess
real = r'C:\Windows\System32\opengl32.dll'
out = subprocess.run(['dumpbin', '/exports', real], capture_output=True, text=True).stdout
names = [m.group(1) for m in re.finditer(r'^\s+\d+\s+[0-9A-F]+\s+[0-9A-F]{8}\s+(\w+)', out, re.M)]
own = ['wglCreateContext', 'wglMakeCurrent', 'wglGetProcAddress', 'glGetString', 'glTexImage2D', 'glGetError', 'wglDeleteContext', 'glReadPixels', 'glGetIntegerv']
rest = [n for n in names if n not in own]; print(len(names), 'names')
open('t.asm', 'w').write('.data\n' + ''.join(f'EXTERN p_{n}:QWORD\n' for n in rest) + '.code\n' + ''.join(f't_{n} PROC\n jmp QWORD PTR [p_{n}]\nt_{n} ENDP\n' for n in rest) + 'END\n')
open('t.def', 'w').write('LIBRARY opengl32\nEXPORTS\n' + ''.join(f' {n}=t_{n}\n' for n in rest) + ''.join(f' {n}=s_{n}\n' for n in own if n in names))
open('table.h', 'w').write(''.join(f'void *p_{n};\n' for n in names) + 'static void table(HMODULE m) {\n' + ''.join(f' p_{n} = (void*)GetProcAddress(m, "{n}");\n' for n in names) + '}\n')
subprocess.run(['ml64', '/nologo', '/c', 't.asm'], check=True)
subprocess.run(['cl', '/nologo', '/LD', '/O1', '/MT', 'stub.c', 't.obj', '/Fe:opengl32.dll', '/link', '/DEF:t.def', '/NOIMPLIB'], check=True)
