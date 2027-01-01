"""Show only local, invented text on an isolated Windows desktop. Never resample a capture."""
from pathlib import Path
import ctypes as C, ctypes.wintypes as W, math, os, subprocess as sp, sys, time, winreg, traceback
assert os.environ.get("GITHUB_ACTIONS")=="true" and os.name=="nt"
from PIL import Image, ImageChops, ImageGrab, ImageDraw, ImageFont
from bae_window import Bae,U,until
from extension_pages import where

text="检查更新　爱学习的LLLL　保持热爱　免费　件系查　图层　合成　时间轴　效果控件　关键帧　表达式"
root=Path("ink-windows").resolve()
out=Path("screenshots/native").resolve()
out.mkdir(parents=True,exist_ok=True)
root.mkdir(exist_ok=True)
exe=str(Path("target/debug/bae.exe").resolve())
def px(x):return math.floor(x+.5)
def grab():return ImageGrab.grab().convert("RGB")
def title(w):
    b=C.create_unicode_buffer(512);U.GetWindowTextW(w,b,len(b))
    return b.value
U.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
U.GetWindowThreadProcessId.restype=W.DWORD
U.GetClientRect.argtypes=[W.HWND,C.POINTER(W.RECT)]
U.ClientToScreen.argtypes=[W.HWND,C.POINTER(W.POINT)]
U.FindWindowExW.argtypes=[W.HWND,W.HWND,W.LPCWSTR,W.LPCWSTR]
U.FindWindowExW.restype=W.HWND
U.SetFocus.argtypes=[W.HWND]
U.SendMessageW.argtypes=[W.HWND,W.UINT,W.WPARAM,W.LPARAM]
U.SendMessageW.restype=C.c_ssize_t
def notepad(dpi,bold):
    zoom=px(100*dpi)
    height=px(11.5*dpi)
    label=f'notepad-{zoom}-{bold}'
    file=root/(label+".txt")
    file.write_text(text+"\r\n",encoding="utf-8-sig")
    # Classic Notepad reads these settings when it creates its Edit control.
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER,r"Software\Microsoft\Notepad") as pref:
        winreg.SetValueEx(pref,"lfFaceName",0,winreg.REG_SZ,"Microsoft YaHei UI")
        for key,value in dict(lfWeight=700 if bold else 400,lfItalic=0,lfCharSet=134,
                iPointSize=px(7.5*height),lfHeight=(-height)&0xffffffff,
                lfWidth=0,fWrap=0,iZoom=100,StatusBar=0).items():
            winreg.SetValueEx(pref,key,0,winreg.REG_DWORD,value)
    proc=sp.Popen([str(Path(os.environ["WINDIR"])/"System32"/"notepad.exe"),str(file)])
    def find():
        h=None
        while True:
            h=U.FindWindowExW(None,h,'Notepad',None)
            if not h:return
            if label in title(h):return h
    try:
        hwnd=until(find,14,None)
        assert hwnd,"No classic Notepad window"
        U.ShowWindow(hwnd,3);U.SetForegroundWindow(hwnd)
        time.sleep(0.55)
        field=U.FindWindowExW(hwnd,None,"Edit",None)
        assert field,"No native Notepad Edit"
        pos=lambda i:U.SendMessageW(field,0xd6,i,0)&0xffff
        adv=[pos(i+1)-pos(i) for i in range(4)]
        print("RESULT Notepad",zoom,bold,"nominal",height,"advances",adv,flush=True)
        # Keep the caret away from text.
        U.SendMessageW(field,0xb1,0x7fff,0x7fff)
        U.SetCursorPos(4,4)
        time.sleep(.45)
        r=W.RECT()
        origin=W.POINT()
        U.GetClientRect(field,C.byref(r))
        U.ClientToScreen(field,C.byref(origin))
        im=grab().crop((origin.x,origin.y,origin.x+r.right,origin.y+r.bottom))
        w=px(690*dpi);h=px(36*dpi)
        assert im.width>=w
        im.crop((0,0,w,h*2)).save(out/(label+".png"))
        line=im.crop((0,0,w,h-3))
        ink=ImageChops.invert(line.convert("L")).point(lambda x:255 if x>45 else 0).getbbox()
        assert ink and ink[2]>200,ink
        return line.crop(ink),adv
    finally:
        if proc.poll() is None:proc.kill()
        proc.wait(10)
def bae(dpi,mode):
    zoom=px(100*dpi)
    label=f'{mode}-{zoom}'
    folder=root/label
    folder.mkdir(exist_ok=True)
    os.environ.update(INK_MODE=mode,INK_SCALE=str(dpi),INK_SAMPLE=text,BAE_LANG="zh-CN")
    app=Bae(exe,str(folder),{"startup_repair.enable_home_screen":False,"appearance.language":"zh-CN","appearance.color_theme":"darkest","previews.cache_frames_when_idle":False})
    try:
        app.front()
        U.SetCursorPos(4,4)
        expected=px(690*dpi)
        def ready():
            frame=grab()
            box,n=where(frame,(28,113,139))
            if box and abs(box[2]-box[0]-expected)<=2 and n>expected*10:
                return frame,box
        hit=until(ready,38,None)
        assert hit,"Missing reference strips or incorrect zoom"
        time.sleep(.65)
        frame,(a,b,c,d)=ready()
        whole=frame.crop((a,b,c,d))
        whole.save(out/(label+"-window.png"))
        rows=whole.crop((0,px(8*dpi),expected,px(80*dpi)))
        low=whole.crop((0,px(80*dpi),expected,px(152*dpi)))
        rows.save(out/(label+".png"))
        low.save(out/(label+"-dark.png"))
        assert ImageChops.invert(rows.convert("L")).getbbox()
        return rows
    finally:
        app.process.kill()
        app.process.wait(12)
        lines=Path(app.log.name).read_text(encoding="utf-8",errors="replace").splitlines()
        for line in list(dict.fromkeys(l for l in lines if l.startswith("ADVANCES")))[-2:]:print("RESULT",line[:268])
        if not any(l.startswith("ADVANCES") for l in lines):print(lines[-8:])
def label_font():
    return ImageFont.truetype(str(Path(os.environ["WINDIR"])/"Fonts"/"segoeui.ttf"),16)
def sheet(dpi,old,new,refs,tag):
    w,h=old.size
    picture=Image.new("RGB",(w+158,h*3+4),"white")
    note=ImageDraw.Draw(picture)
    font=label_font()
    for i,desc in enumerate(["BAE 0.2.17","BAE · "+tag,"Notepad"]):
        top=(h+2)*i
        note.text((10,top+h/2),desc,fill="#363636",font=font,anchor='lm')
        if i<2:picture.paste([old,new][i],(158,top))
        else:
            for j,row in enumerate(refs):
                picture.paste(row,(158+px(8*dpi),top+px((18+36*j)*dpi)-row.height//2))
        if i<2:note.line((0,top+h,picture.width,top+h),fill='#cccccc',width=2)
    picture.save(out/(tag+'-'+str(px(100*dpi))+'.png'))
    return picture
errors=[]
results={"pixel":[],"hinted":[]}
for dpi in (1,1.25,1.5):
    refs=[]
    for weight in [0,1]:
        try:
            row,metrics=notepad(dpi,weight)
            refs.append(row)
            if metrics != [px(11.5*dpi)]*4:errors.append(("notepad-width",dpi,weight,metrics))
        except Exception as e:
            traceback.print_exc()
            errors.append(("notepad",dpi,weight,str(e)))
    shots={}
    for mode in ("current","round","fit"):
        try:shots[mode]=bae(dpi,mode)
        except Exception as e:
            traceback.print_exc()
            errors.append(("BAE",dpi,mode,str(e)))
    if len(refs)==2 and len(shots)==3:
        for mode,tag in [("round","pixel"),("fit","hinted")]:
            results[tag].append((dpi,sheet(dpi,shots["current"],shots[mode],refs,tag)))
for tag,group in results.items():
    if len(group)<2:continue
    small=group[:2]
    all_scales=Image.new("RGB",(max(pic.width for _,pic in small),sum(pic.height+34 for _,pic in small)),"white")
    top=0
    for dpi,pic in small:
        ImageDraw.Draw(all_scales).text((10,top+6),f"Windows   {px(100*dpi)}%",fill="black",font=label_font())
        all_scales.paste(pic,(0,top+34))
        top+=pic.height+34
    all_scales.save(out/(tag+"-100-125.png"))
assert not errors,errors
