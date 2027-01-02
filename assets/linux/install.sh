#!/bin/sh
# Installs BAE for the current user, or for all with PREFIX=/usr/local and sudo:
#   ./install.sh            BAE, its icon, its entry in the list of programs, its file types
#   ./install.sh --remove   takes them away again; plug-ins, scripts and settings stay
# 为当前用户安装 BAE：程序、图标、应用列表里的入口、文件类型。--remove 卸载，插件、脚本和设置都留着。
set -eu
here="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
prefix="${PREFIX:-$HOME/.local}"
name=io.github.felixdad.bae
home="$prefix/lib/bae"
entry="$prefix/share/applications/$name.desktop"
types="$prefix/share/mime/packages/$name.xml"
icon="$prefix/share/icons/hicolor/scalable/apps/bae.svg"

refresh() {
  command -v update-mime-database >/dev/null && update-mime-database "$prefix/share/mime" >/dev/null 2>&1 || true
  command -v update-desktop-database >/dev/null && update-desktop-database "$prefix/share/applications" >/dev/null 2>&1 || true
  command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" >/dev/null 2>&1 || true
}

if [ "${1:-}" = --remove ]; then
  rm -f "$prefix/bin/bae" "$entry" "$types" "$icon" "$home/bae" "$home/bae-ofx-runner" "$home/LICENSE" "$home/README.md"
  rm -f "$home/files.json" "$home/install.sh"
  rm -rf "$home/ThirdPartyNotices" "$home/market"
  rm -f "$home/share/applications/$name.desktop" "$home/share/mime/packages/$name.xml" \
    "$home/share/icons/hicolor/scalable/apps/bae.svg"
  rmdir "$home/share/applications" "$home/share/mime/packages" "$home/share/mime" \
    "$home/share/icons/hicolor/scalable/apps" "$home/share/icons/hicolor/scalable" \
    "$home/share/icons/hicolor" "$home/share/icons" "$home/share" 2>/dev/null || true
  # (Not where plug-ins or scripts were put in.)
  rmdir "$home/Scripts/ScriptUI Panels" "$home/Scripts" "$home/Plug-ins" "$home" 2>/dev/null || true
  refresh
  echo "BAE is removed. / BAE 已卸载。"
  exit
fi

mkdir -p "$home/Plug-ins" "$home/Scripts/ScriptUI Panels" "$prefix/bin" \
  "$(dirname "$entry")" "$(dirname "$types")" "$(dirname "$icon")"
# (Beside and then renamed: a BAE that runs keeps its own file.)
for binary in bae-ofx-runner bae; do
  cp "$here/$binary" "$home/$binary.new"
  chmod 755 "$home/$binary.new"
  mv -f "$home/$binary.new" "$home/$binary"
done
# Keep the signed package layout. User scripts and plug-ins are never mirrored.
cp "$here/LICENSE" "$here/README.md" "$here/install.sh" "$here/files.json" "$home/"
mkdir -p "$home/share"
cp -R "$here/share/." "$home/share/"
for folder in ThirdPartyNotices market; do
  rm -rf "$home/$folder"
  if [ -d "$here/$folder" ]; then
    cp -R "$here/$folder" "$home/"
  fi
done
ln -sf "$home/bae" "$prefix/bin/bae"
cp "$here/share/icons/hicolor/scalable/apps/bae.svg" "$icon"
cp "$here/share/mime/packages/$name.xml" "$types"
# The whole path: ~/.local/bin is not in every desktop's PATH.
exec_path=$(printf '%s' "$home/bae" | sed 's/[%]/%%/g; s/["$'\''`\\]/\\\\&/g')
while IFS= read -r line; do
  case "$line" in
    Exec=*) printf 'Exec="%s" %%F\n' "$exec_path" ;;
    *) printf '%s\n' "$line" ;;
  esac
done < "$here/share/applications/$name.desktop" > "$entry"
refresh
echo "BAE is installed: $home/bae"
echo "BAE 已安装，可以在应用列表里打开。"
