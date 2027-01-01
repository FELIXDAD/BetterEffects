"""Build a public, synthetic two-frame fixture. No video or model data in git."""
from pathlib import Path
import numpy as np
import hashlib,sys,io,urllib.request
URL="https://huggingface.co/yunyangx/efficient-track-anything/resolve/main/efficienttam_ti_512x512.pt"
EXPECTED="7d4d652a465f0081391050932f45d8a66768ccc99c8ea393ce8a5927e83f3b9b"
def official():
    import torch
    with urllib.request.urlopen(URL,timeout=90) as s:raw=s.read(71620053)
    if len(raw)!=71620052 or hashlib.sha256(raw).hexdigest()!=EXPECTED:raise ValueError("checkpoint mismatch")
    state=torch.load(io.BytesIO(raw),weights_only=True,map_location="cpu")
    state=state.get("model",state)
    if len(state)!=455 or not all(isinstance(t,torch.Tensor) for t in state.values()):raise ValueError("unexpected checkpoint")
    return {k:v.detach().numpy().astype("<f2").astype("f") for k,v in state.items()}
def sine(d):
    y,x=np.indices((32,32))
    l=np.arange(d//2)
    def f(v):
        a=(v[...,None]+1)/(32+1e-6)*2*np.pi/10000**(2*(l//2)/(d//2))
        return np.where(l%2,np.cos(a),np.sin(a))
    return np.concatenate([f(y),f(x)],-1)
def pack(state):
    def tensor(k):
        if not k.startswith("static."):
            a=state[k]
            return a.T if a.ndim==2 and k.endswith(".weight") else a
        k=k[7:]
        if k=="patch":return state["image_encoder.trunk.patch_embed.proj.weight"].transpose(2,3,1,0)
        if k=="maskbias":return state["mask_downsample.bias"]
        if k=="pos":
            a=state["image_encoder.trunk.pos_embed"][0,1:].reshape(14,14,192)
            t=((np.arange(32)+.5)*14/32-.5).clip(0,13)
            for axis in (0,1):
                frac=(t-t.astype(int)).reshape((32,1,1) if axis==0 else (1,32,1))
                a=np.take(a,t.astype(int),axis=axis)*(1-frac)+np.take(a,np.ceil(t).astype(int),axis=axis)*frac
            return a
        if k=="cis":
            import torch
            freq=1./(10000.**(torch.arange(0,256,4).float()/256))
            i=torch.arange(1024).float()
            a=torch.cat([torch.outer(i%32,freq),torch.outer(i//32,freq)],-1)
            return torch.view_as_real(torch.polar(torch.ones_like(a),a)).numpy()
        if k in ("mempe","imgpe"):return sine(64 if k=="mempe" else 256)
        if k=="tokens":return np.vstack([state["sam_mask_decoder."+t+".weight"] for t in ("obj_score_token","iou_token","mask_tokens")]+[state["sam_prompt_encoder.not_a_point_embed.weight"]]*2)
        if k=="key_pe":
            xy=np.moveaxis(np.indices((32,32))[::-1],0,-1)
            v=np.einsum("ijk,kl->ijl",(xy+.5)/16-1,state["sam_prompt_encoder.pe_layer.positional_encoding_gaussian_matrix"])*2*np.pi
            return np.concatenate([np.sin(v),np.cos(v)],-1)
        if "pred_obj_score_head" in k:
            if k.endswith("b"):return state[k[:-1]+".bias"]
            return np.pad(state[k+".weight"].T,((0,0),(0,3)))
        if "output_upscaling" in k:
            if k.endswith("bias"):return np.tile(state[k[:-4]+".bias"],4)
            return state[k+".weight"].transpose(0,2,3,1)
        if k.endswith(".dw"):return state[k+"conv.weight"].transpose(2,3,1,0)
        a=state[k+".weight"];out=a.shape[0]
        a=a.transpose(2,3,1,0).reshape(-1,out)
        return np.pad(a,((0,-a.shape[0]%4),(0,0)))
    buf=bytearray(37473512)
    for line in Path("graph").read_text().splitlines():
        if not line.startswith("data "):continue
        _,key,size,_,offset,_=line.split()
        a=np.asarray(tensor(key),dtype="<f2").ravel()
        a=np.pad(a,(0,-a.size%4))
        if not np.isfinite(a).all() or a.nbytes*2!=int(size):raise ValueError(key)
        j=int(offset);buf[j:j+a.nbytes]=a.tobytes()
    Path("data/ready.f16").write_bytes(buf)
    print("packed",len(buf),hashlib.sha256(buf).hexdigest())
def inputs():
    Path("data").mkdir(exist_ok=True)
    y,x=np.indices((512,512));plans=[]
    for f in range(9):
        center=202+f*10
        a=((x-center)**2*4+(y-264)**2*2<39000) | ((x-center-65)**2+(y-160)**2<2700)
        im=np.zeros((512,512,4),dtype="u1")
        im[:,:,:3]=np.where(a[:,:,None],np.array([201,83,48]),np.array([40,77,121]))
        im[:,:,:3]+=((x*13+y*3)%17).astype("u1")[:,:,None]
        im[:,:,3]=255
        im.tofile(f"data/f{f}")
        meta=np.zeros(40,dtype="<u4");h=min(7,f)
        meta[:8]=[f,h,f==0,f,1920,1080,0,6]
        for j in range(1,h):meta[6+2*j:8+2*j]=[f-h+j,h-j-1]
        for j in range(1,f):meta[22+j]=f-j
        meta.tofile(f"data/meta{f}")
        if f==0:a.astype("u1").tofile("data/mask")
        job="seed=data/mask cond decoder guided" if f==0 else f"mem{h} decoder free"
        plans.append(f"f{f} rgb=data/f{f} info=data/meta{f} trunk {job} encode hd")
    Path("two").write_text("\n".join(plans[:2])+"\n")
    Path("nine").write_text("\n".join(plans)+"\n")
if __name__=="__main__":
    inputs()
    if "weights" in sys.argv:pack(official())
