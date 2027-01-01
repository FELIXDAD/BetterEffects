"""Inspect only the test process on our hidden desktop. Never direct input to the user's desktop."""
import ctypes as C, ctypes.wintypes as W, time, sys, json, os, re, base64, urllib.request, urllib.parse
from pathlib import Path
import subprocess as sp
from PIL import Image
U=C.WinDLL('user32',use_last_error=True)
G=C.WinDLL('gdi32',use_last_error=True)
K=C.WinDLL('kernel32',use_last_error=True)
U.GetThreadDesktop.restype=W.HANDLE
U.GetMenu.restype=U.GetSubMenu.restype=W.HMENU
U.GetMenuItemID.restype=W.UINT
U.PostMessageW.argtypes=[W.HWND,W.UINT,W.WPARAM,W.LPARAM]
U.SendMessageTimeoutW.argtypes=[W.HWND,W.UINT,W.WPARAM,W.LPARAM,W.UINT,W.UINT,C.POINTER(C.c_size_t)]
U.GetWindowDC.restype=G.CreateCompatibleDC.restype=G.CreateCompatibleBitmap.restype=G.SelectObject.restype=W.HANDLE
U.SetProcessDpiAwarenessContext(C.c_void_p(-4))
desk=W.HANDLE(U.GetThreadDesktop(K.GetCurrentThreadId()))
name=C.create_unicode_buffer(256)
required=W.DWORD()
assert U.GetUserObjectInformationW(desk,2,C.byref(name),C.sizeof(name),C.byref(required)) and name.value.startswith('BAE-Trial-')
def wait(f,seconds,what):
    t=time.monotonic()
    while time.monotonic()-t<seconds:
        v=f()
        if v:return v
        time.sleep(.25)
    raise TimeoutError(what)
def pid(h):
    value=W.DWORD()
    U.GetWindowThreadProcessId(W.HWND(h),C.byref(value))
    return value.value
def title(h):
    text=C.create_unicode_buffer(512)
    U.GetWindowTextW(W.HWND(h),text,len(text))
    return text.value
def kind(h):
    text=C.create_unicode_buffer(256)
    U.GetClassNameW(W.HWND(h),text,len(text))
    return text.value
def rect(h):
    r=W.RECT()
    assert U.GetWindowRect(W.HWND(h),C.byref(r))
    return (r.left,r.top,r.right,r.bottom)
def owned(p,h):
    assert p.poll() is None and pid(h)==p.pid and U.IsWindow(W.HWND(h))
def windows(p):
    assert p.poll() is None
    scope=[]
    @C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
    def visit(h,_):
        if pid(h)==p.pid and U.IsWindowVisible(W.HWND(h)):scope.append(h)
        return True
    U.EnumDesktopWindows(desk,visit,0)
    return scope
def main_window(p):
    options=[h for h in windows(p) if U.GetMenu(W.HWND(h)) and rect(h)[2]-rect(h)[0]>500]
    return options[0] if options else None
def post(p,h,msg,w=0,l=0):
    owned(p,h)
    assert U.PostMessageW(h,msg,w,l)
def message(p,h,msg,w=0,l=0):
    owned(p,h)
    result=C.c_size_t()
    assert U.SendMessageTimeoutW(h,msg,w,l,2,900,C.byref(result))
    return result.value
def menu(p,h,m=None):
    owned(p,h)
    pointer=W.HMENU(m if m else U.GetMenu(W.HWND(h)))
    n=U.GetMenuItemCount(pointer)
    assert 0<=n<2048
    for i in range(n):
        buf=C.create_unicode_buffer(1024)
        U.GetMenuStringW(pointer,i,buf,len(buf),0x400)
        yield dict(i=i,label=buf.value,child=U.GetSubMenu(pointer,i),id=U.GetMenuItemID(pointer,i),flags=U.GetMenuState(pointer,i,0x400))
def snapshot(p,h,dest):
    owned(p,h)
    x,y,r,b=rect(h)
    w,t=r-x,b-y
    assert 0<w<=10000 and 0<t<=8000
    dc=W.HANDLE(U.GetWindowDC(W.HWND(h)))
    target=W.HANDLE(G.CreateCompatibleDC(dc))
    bmp=W.HANDLE(G.CreateCompatibleBitmap(dc,w,t))
    assert dc and target and bmp
    old=W.HANDLE(G.SelectObject(target,bmp))
    try:
        ok=U.PrintWindow(W.HWND(h),target,2)
        G.SelectObject(target,old)
        header=(C.c_long*11)(40,w,-t,0x00200001)
        raw=C.create_string_buffer(w*t*4)
        assert G.GetDIBits(target,bmp,0,t,raw,C.byref(header),0)==t
        pic=Image.frombytes("RGB",(w,t),raw.raw,"raw","BGRX")
        pic.save(dest)
        return bool(ok and max(high-lo for lo,high in pic.getextrema())>=20)
    finally:
        G.DeleteObject(bmp)
        G.DeleteDC(target)
        U.ReleaseDC(W.HWND(h),dc)
def accessible(p,h,invoke=""):
    owned(p,h)
    assert invoke in ("","Keep All","OK")
    code="""$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
[Console]::OutputEncoding=[Text.Encoding]::UTF8
$w=[System.Windows.Automation.AutomationElement]::FromHandle([intptr]%d)
if ($w.Current.ProcessId -ne %d) { throw 'pid' }
$all=$w.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
$rows=@()
$matchesFound=@()
foreach ($e in $all) {
    $label=$e.Current.Name
    if(-not $label){continue}
    $r=$e.Current.BoundingRectangle
    if ($r.IsEmpty){continue}
    $rows+=,@($label,$r.Left,$r.Top,$r.Right,$r.Bottom)
    if ($label -ceq '%s' -and $e.Current.IsEnabled -and -not $e.Current.IsOffscreen) {
        $pat=$null
        if($e.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$pat)){$matchesFound+=$pat}
    }
}
if('%s'){
  if($matchesFound.Count -ne 1){throw 'button not unique'}
  $matchesFound[0].Invoke()
}
ConvertTo-Json -Compress -InputObject $rows"""%(h,p.pid,invoke,invoke)
    encoded=base64.b64encode(code.encode("utf-16le")).decode()
    response=sp.check_output(["powershell.exe","-NoProfile","-NonInteractive","-EncodedCommand",encoded],
             stdin=sp.DEVNULL,timeout=12,creationflags=sp.CREATE_NO_WINDOW)
    return json.loads(response.decode("utf-8-sig"))
class Desktop:
    def __init__(self,exe,out,project=None,lang="en"):
        out.mkdir()
        self.session=None
        self.n=0
        self.home=out/'home'
        conf=self.home/'config/preferences.json'
        conf.parent.mkdir(parents=True)
        values={"appearance.language":lang,"appearance.color_theme":"darkest","updates.check_automatically":False,
            "updates.install_automatically":False,"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False}
        conf.write_text(json.dumps({"kind":"bae-preferences","version":1,"data":values}))
        with (out/"trial.log").open("xb") as file:
            self.p=sp.Popen([exe,'--log','info']+([project] if project else []),env=dict(os.environ,BAE_HOME=str(self.home)),
               cwd=out,stdin=sp.DEVNULL,stdout=file,stderr=file)
        self.h=wait(lambda:main_window(self.p),60,"owned BAE window")
        owned(self.p,self.h)
        U.ShowWindow(W.HWND(self.h),3)
        self.at=wait(self.endpoint,50,"isolated automation endpoint")
        self.ask("initialize",{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"release","version":"1"}})
        self.ask("notifications/initialized",{})
        if project:wait(lambda:project.stem in title(self.h),35,"project opened")
    def endpoint(self):
        for f in self.home.rglob('mcp-endpoint.json'):
            try:data=json.loads(f.read_bytes())
            except ValueError:continue
            if data["pid"]==self.p.pid:
                u=urllib.parse.urlparse(data["url"])
                assert u.scheme=="http" and u.hostname in ('localhost','127.0.0.1','::1')
                return data
    def ask(self,method,params):
        owned(self.p,self.h)
        self.n+=1
        data={"jsonrpc":"2.0","method":method,"params":params}
        if not method.startswith("notifications/"):data["id"]=self.n
        headers={"Authorization":"Bearer "+self.at["token"],"Content-Type":"application/json","Accept":"application/json, text/event-stream"}
        if self.session:headers["Mcp-Session-Id"]=self.session
        req=urllib.request.Request(self.at["url"],json.dumps(data).encode(),headers)
        with urllib.request.urlopen(req,timeout=20) as res:
            self.session=res.headers.get("Mcp-Session-Id") or self.session
            raw=res.read()
        return json.loads(raw) if raw.strip() else None
    def js(self,source):
        answer=self.ask("tools/call",{"name":"script_run","arguments":{"source":source}})
        value=json.loads(answer["result"]["content"][0]["text"])["output"]
        assert not value.get('error'),str(value)[:255]
        return value["result"]
    def close(self):
        try:self.js('app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES);app.quit();1;')
        except (OSError,ValueError,KeyError):pass
        assert self.p.wait(15)==0
    def labels(self):
        return [r[0] for r in accessible(self.p,self.h)]
