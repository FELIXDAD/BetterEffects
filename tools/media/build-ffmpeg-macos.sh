#!/bin/bash
# Build the optional arm64 decoder from FFmpeg's signed upstream source.
set -euo pipefail
[[ "$(uname -s)" == Darwin && "$(uname -m)" == arm64 ]] || exit 2
version=8.1.3
base="https://ffmpeg.org/releases/ffmpeg-$version.tar.xz"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
out="$PWD/BAE-FFmpeg-arm64"
script="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
export MACOSX_DEPLOYMENT_TARGET=12.0
cd "$work"
export GNUPGHOME="$work/gnupg"
mkdir -m 700 "$GNUPGHOME"
fetch() { curl --proto-redir '=https' --proto '=https' --fail --location --retry 3 "$1" -o "$2"; }
fetch https://ffmpeg.org/ffmpeg-devel.asc key.asc
fetch "$base" source.tar.xz
fetch "$base.asc" source.tar.xz.asc
gpg --batch --import key.asc
gpg --batch --status-fd=1 --verify source.tar.xz.asc source.tar.xz > signature
grep -q '^\[GNUPG:\] VALIDSIG FCF986EA15E6E293A5644F10B4322F04D67658D8 ' signature
# Build the software AV1 decoder into libavcodec, without a Homebrew
# dylib reference. Pin the source archive published by VideoLAN.
dav=dav1d-1.5.5
fetch "https://download.videolan.org/pub/videolan/dav1d/1.5.5/$dav.tar.xz" "$dav.tar.xz"
echo "ca96b1d0ba3f01f55de7231d775892b64994ba061aaeeaaa4f662a390b3abf9e  $dav.tar.xz" | shasum -a 256 -c - >/dev/null
tar -xf "$dav.tar.xz"
meson setup dav-build "$dav" --prefix="$work/dav" --libdir=lib --buildtype=release \
  --default-library=static -Db_staticpic=true -Denable_tools=false \
  -Denable_tests=false -Denable_examples=false -Denable_docs=false
meson install -C dav-build
export PKG_CONFIG_LIBDIR="$work/dav/lib/pkgconfig"
unset PKG_CONFIG_PATH
tar -xf source.tar.xz
cd "ffmpeg-$version"
prefix="$work/ffmpeg"
./configure --prefix=/ffmpeg --arch=arm64 --target-os=darwin \
  --disable-everything --disable-static --enable-shared --disable-programs \
  --disable-doc --disable-debug --disable-autodetect --disable-network \
  --disable-gpl --disable-nonfree --disable-version3 --disable-avfilter \
  --disable-avdevice --disable-swscale --enable-swresample --enable-zlib \
  --enable-libdav1d --pkg-config-flags=--static --enable-decoder=libdav1d \
  --enable-videotoolbox --enable-hwaccel=av1_videotoolbox \
  --install-name-dir=@loader_path --enable-protocol=file \
  --enable-demuxer=mov,matroska,avi,mxf,mpegts,asf,gif,wav,aiff,mp3,aac,flac,ogg \
  --enable-demuxer=mpegps,mpegvideo,flv,dv,ac3,ape,w64,caf,dts,amr,h263 \
  --enable-parsers \
  --enable-decoder=h264,hevc,av1,vp9,vp8,prores,qtrle,png,mjpeg,cfhd,gif,mpeg2video,mpeg4,wmv1,wmv2,wmv3,vc1,rawvideo \
  --enable-decoder=mpeg1video,dvvideo,flv,h263,theora,ffv1,huffyuv,utvideo,hap,magicyuv,prores_raw \
  --enable-decoder=aac,aac_latm,ac3,eac3,alac,flac,vorbis,opus,mp2,mp3,wmav1,wmav2,wmapro,wmalossless \
  --enable-decoder=pcm_s16le,pcm_s16be,pcm_s24le,pcm_s24be,pcm_s32le,pcm_s32be,pcm_f32le,pcm_f32be,pcm_u8 \
  --enable-decoder=pcm_alaw,pcm_mulaw,pcm_f64le,dca,amrnb,amrwb,ape
grep -q '^#define CONFIG_AV1_VIDEOTOOLBOX_HWACCEL 1$' config_components.h
grep -q '^#define CONFIG_GIF_PARSER 1$' config_components.h
if grep -Eq '^#define CONFIG_(DNXHD_DECODER|[A-Z0-9_]+_ENCODER) 1$' config_components.h; then
  echo 'Unexpected decoder or encoder' >&2
  exit 1
fi
grep -q '^#define CONFIG_NETWORK 0$' config.h
grep -E '^#define CONFIG_[A-Z0-9_]+_(DECODER|DEMUXER|PROTOCOL) 1$' config_components.h > "$out-components.txt"
make -j "$(sysctl -n hw.logicalcpu)"
make install-libs DESTDIR="$work"
mkdir -p "$work/package/ffmpeg/lib"
for name in avutil.60 avformat.62 avcodec.62 swresample.6; do
  lib="$work/package/ffmpeg/lib/lib$name.dylib"
  cp -L "$prefix/lib/lib$name.dylib" "$lib"
  codesign -s - --force "$lib"
  codesign --verify --strict "$lib"
  [[ "$(lipo -archs "$lib")" == arm64 ]]
  otool -l "$lib" | awk '$1 == "minos" { ok = ($2 == "12.0") } END { exit !ok }'
  otool -L "$lib" | tee /dev/stderr | awk '
    NR == 1 || $1 ~ /^\/(usr\/lib|System\/Library)\// { next }
    $1 ~ /^@loader_path\/lib(avcodec\.62|avformat\.62|avutil\.60|swresample\.6)\.dylib$/ { next }
    { bad = 1 }
    END { exit bad }'
done
cp "$work/$dav/COPYING" "$work/package/ffmpeg/LICENSE.dav1d.txt"
cp COPYING.LGPLv2.1 "$work/package/ffmpeg/LICENSE.txt"
cd "$work/package"
python3 - <<'PY'
import ctypes
from pathlib import Path
for name, abi in [('avutil',60), ('swresample',6), ('avcodec',62), ('avformat',62)]:
    lib=ctypes.CDLL(str(Path(f'ffmpeg/lib/lib{name}.{abi}.dylib').resolve()))
    assert getattr(lib, name+'_version')() >> 16 == abi
    if name == 'avcodec':
        find=lib.avcodec_find_decoder_by_name
        find.argtypes=[ctypes.c_char_p]
        find.restype=ctypes.c_void_p
        for codec in (b'libdav1d', b'av1', b'gif', b'cfhd', b'h264', b'hevc'):
            assert find(codec), codec
        assert not find(b'dnxhd')
PY
# Zip regular files only, with one top-level directory for the offline installer.
python3 - "$out.zip" <<'PY'
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
import sys
files = sorted(p for p in Path("ffmpeg").rglob("*") if p.is_file())
assert len(files) == 6 and all(not p.is_symlink() for p in files)
with ZipFile(sys.argv[1], "w", ZIP_DEFLATED) as z:
    for path in files:
        z.write(path)
print("Bytes installed:", sum(p.stat().st_size for p in files))
PY
# Corresponding unmodified upstream sources, signatures and build inputs.
cd "$work"
mkdir sources
cp source.tar.xz "sources/ffmpeg-$version.tar.xz"
cp source.tar.xz.asc "sources/ffmpeg-$version.tar.xz.asc"
cp key.asc "$dav.tar.xz" "$script" "$out-components.txt" package/ffmpeg/LICENSE*.txt sources/
cp "ffmpeg-$version/config_components.h" sources/
cp "$(dirname "$script")/ffmpeg-macos-notices.md" sources/
COPYFILE_DISABLE=1 tar -czf "$out-sources.tar.gz" sources
cd "$(dirname "$out")"
shasum -a 256 BAE-FFmpeg-arm64.zip BAE-FFmpeg-arm64-sources.tar.gz > "$out-SHA256SUMS.txt"
cat "$out-SHA256SUMS.txt"
wc -c "$out.zip"
