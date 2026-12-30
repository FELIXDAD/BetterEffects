#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <wrl/client.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
using Microsoft::WRL::ComPtr;
#define HR(x) do { HRESULT h_=(x); if(FAILED(h_)) {fprintf(stderr,"%s: %08lx at %d\n",#x,h_,__LINE__);return 1;} }while(0)
#define CHECK(x) do { if(!(x)) {fprintf(stderr,"failed: %s at %d\n",#x,__LINE__);return 1;} }while(0)
int check(const wchar_t* path,int count,int num,int den,int ch) {
    ComPtr<IMFSourceReader> source;
    HR(MFCreateSourceReaderFromURL(path,nullptr,&source));
    const DWORD v=MF_SOURCE_READER_FIRST_VIDEO_STREAM, a=MF_SOURCE_READER_FIRST_AUDIO_STREAM;
    ComPtr<IMFMediaType> vt,at;
    HR(source->GetNativeMediaType(v,0,&vt));
    HR(source->GetNativeMediaType(a,0,&at));
    UINT32 width,height,n,d,channels,hz,bits;
    GUID codec={};
    HR(MFGetAttributeSize(vt.Get(),MF_MT_FRAME_SIZE,&width,&height));
    HR(MFGetAttributeRatio(vt.Get(),MF_MT_FRAME_RATE,&n,&d));
    HR(at->GetGUID(MF_MT_SUBTYPE,&codec));
    HR(at->GetUINT32(MF_MT_AUDIO_NUM_CHANNELS,&channels));
    HR(at->GetUINT32(MF_MT_AUDIO_SAMPLES_PER_SECOND,&hz));
    HR(at->GetUINT32(MF_MT_AUDIO_BITS_PER_SAMPLE,&bits));
    PROPVARIANT dur={};
    HR(source->GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE,MF_PD_DURATION,&dur));
    auto tick=[&](int i){return (10000000LL*i*den+num/2)/num;};
    printf("Media Foundation %ls %ux%u %u/%u %u channels %u Hz %u bits duration %lld expected %lld\n",path,width,height,n,d,channels,hz,bits,dur.hVal.QuadPart,tick(count));
    CHECK(codec==MFAudioFormat_PCM && channels==ch && hz==48000 && bits==16);
    CHECK(llabs(dur.hVal.QuadPart-tick(count))<tick(1));
    CHECK(llabs((long long)n*den-(long long)d*num)*1000 < (long long)d*num);
    CHECK(width==(count==790?1280:96) && height==(count==790?720:64));
    HR(source->SetStreamSelection(a,FALSE));
    HR(source->SetStreamSelection(v,TRUE));
    int targets[]={0,count/2,count-1};
    for(int i:targets) {
        PROPVARIANT seek={};
        seek.vt=VT_I8;
        seek.hVal.QuadPart=tick(i>0?i-1:0);
        HR(source->SetCurrentPosition(GUID_NULL,seek));
        bool found=false;
        for(int j=0;j<=count;j++) {
            DWORD flags=0; LONGLONG pts=0;
            ComPtr<IMFSample> sample;
            HR(source->ReadSample(v,0,nullptr,&flags,&pts,&sample));
            CHECK(!(flags & MF_SOURCE_READERF_ENDOFSTREAM));
            if(!sample || pts<tick(i)-tick(1)/2)continue;
            ComPtr<IMFMediaBuffer> buf;
            HR(sample->ConvertToContiguousBuffer(&buf));
            BYTE* bytes=nullptr; DWORD size=0;
            HR(buf->Lock(&bytes,nullptr,&size));
            CHECK(size>=width*height*3);
            int gray=bytes[0];
            bool valid=bytes[1]==gray && bytes[2]==gray && bytes[size/2]==gray;
            HR(buf->Unlock());
            printf("frame %d pts %lld code %d expected %d\n",i,pts,gray,i%251);
            CHECK(valid && gray==i%251 && llabs(pts-tick(i))<tick(1)/2);
            found=true;
            break;
        }
        CHECK(found);
    }
    return 0;
}
int main() {
    HR(CoInitializeEx(nullptr,COINIT_MULTITHREADED));
    HR(MFStartup(MF_VERSION));
    int rc=check(L"long.avi",790,25,1,2);
    rc|=check(L"ntsc.avi",127,30000,1001,2);
    rc|=check(L"mono.avi",61,25,1,1);
    MFShutdown();
    CoUninitialize();
    return rc;
}
