"""GitHub desktop smoke check with an original window. Run each real probe on its own."""
from pathlib import Path
import ctypes as C, os, sys, time
from guard import K,U,H,W,D,V,run,ok,api
if __name__=='__main__':
    mode=sys.argv[1]
    if mode=='show':
        title=sys.argv[2]
        hwnd=ok(api(U,'CreateWindowExW',H,D,W.LPCWSTR,W.LPCWSTR,D,C.c_int,C.c_int,C.c_int,C.c_int,H,H,H,V)(0,'STATIC',title,0x10cf0000,40,50,400,200,None,None,None,None))
        msg=W.MSG()
        while U.GetMessageW(C.byref(msg),None,0,0)>0:
            U.TranslateMessage(C.byref(msg))
            U.DispatchMessageW(C.byref(msg))
    elif mode=='ci':
        assert os.getenv('GITHUB_ACTIONS')=='true'
        root=Path('results').absolute()
        test=[sys.executable,str(Path(__file__).absolute()),'show']
        assert run(test+['BAE test editor'],root/'ok','fixture',True,15)
        assert not run(test+['License test fixture'],root/'unknown_case','fixture',True,15)
        assert run([sys.executable,'-c','print(123)'],root/'quiet','clean',True,15)
        print('desktop isolation and early stop OK')
    else:
        folder=Path.cwd()/mode
        runner=Path(sys.argv[2]).resolve(strict=True)
        plugin=Path(sys.argv[3]).resolve(strict=True)
        if mode not in ('try','element','looks','flares') or runner.name!='bae-aex-runner.exe' or plugin.suffix.lower()!='.aex': raise RuntimeError('invalid case')
        cmd=[runner,'try','--frames','320x180x3',plugin] if mode=='try' else [runner,'use','--open',plugin]
        if not run(cmd,folder,mode,seconds=50): raise SystemExit(2)
