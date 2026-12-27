#!/bin/bash
# 本地生成 Apple 芯片 Mac 测试包。只读挂载复核，不安装、不上传。
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -s)-$(uname -m)" == Darwin-arm64 ]]
version=$(awk -F'"' '/^version = "/ {print $2;exit}' Cargo.toml)
[[ -n "$version" ]]
# 与桌面版一致：正式版本省略为零的补丁位。
if [[ "$version" =~ ^[0-9]+\.[0-9]+\.0$ ]]; then version="${version%.0}"; fi
tag="Ramo-$version-macos-arm64"
out="$PWD/target/release/dist/$version"
[[ ! -e "$out" ]] || { echo "已有同版本产物，请先核对，拒绝覆盖。" >&2; exit 1; }
cargo build --release --locked -p mm-cli -p mm-desktop
cargo xtask bundle
app="$PWD/target/release/macos/Ramo.app"
cli="$PWD/target/release/mm"
[[ "$(plutil -extract CFBundleGetInfoString raw "$app/Contents/Info.plist")" == "Ramo $version" ]]
grep -Fq "$version" docs/release-notes-v1.md
for key in CFBundleDisplayName CFBundleName CFBundleExecutable; do
    [[ "$(plutil -extract "$key" raw "$app/Contents/Info.plist")" == Ramo ]]
done
[[ ! -e "$app/Contents/MacOS/mindmap" ]]
for binary in "$app/Contents/MacOS/Ramo" "$app/Contents/MacOS/mm" "$cli"; do
    [[ "$(lipo -archs "$binary")" == arm64 ]]
    codesign --verify --strict "$binary"
done
codesign --verify --deep --strict "$app"
work=$(mktemp -d "$PWD/target/release/pack.XXXXXX")
stage="$work/stage"
dist="$work/dist"
mount="$work/volume"
mkdir "$stage" "$dist" "$mount"
ditto "$app" "$stage/Ramo.app"
ln -s /Applications "$stage/Applications"
cp LICENSE-MIT LICENSE-APACHE "$stage/"
cp docs/release-notes-v1.md "$stage/发布说明.md"
cp docs/release-notes-v1.md "$dist/CHANGELOG.md"
cp "$cli" "$dist/mm-$version-macos-arm64"
ditto -c -k --sequesterRsrc --keepParent "$app" "$dist/$tag.zip"
ditto -x -k "$dist/$tag.zip" "$work/unpacked"
codesign --verify --deep --strict "$work/unpacked/Ramo.app"
for name in Ramo mm; do
    cmp "$app/Contents/MacOS/$name" "$work/unpacked/Ramo.app/Contents/MacOS/$name"
done
hdiutil create -quiet -volname "Ramo $version" -srcfolder "$stage" -format UDZO "$dist/$tag.dmg"
hdiutil verify "$dist/$tag.dmg"
# 体积上限；解开的应用里 mm 能运行、版本与应用一致。
python3 -B tools/check_package.py --arch arm64 "$dist/$tag.zip" "$dist/$tag.dmg" --app "$work/unpacked/Ramo.app"
hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$mount" "$dist/$tag.dmg"
trap 'hdiutil detach "$mount"' EXIT
codesign --verify --deep --strict "$mount/Ramo.app"
for name in Ramo mm; do
    cmp "$app/Contents/MacOS/$name" "$mount/Ramo.app/Contents/MacOS/$name"
done
[[ "$(readlink "$mount/Applications")" == /Applications ]]
cmp docs/release-notes-v1.md "$mount/发布说明.md"
hdiutil detach "$mount"
trap - EXIT
(
    cd "$dist"
    shasum -a 256 "$tag.dmg" "$tag.zip" "mm-$version-macos-arm64" CHANGELOG.md >SHA256SUMS.txt
    shasum -a 256 -c SHA256SUMS.txt
)
mkdir -p "$(dirname "$out")"
mkdir "$out"
cp "$dist"/* "$out/"
(cd "$out" && shasum -a 256 -c SHA256SUMS.txt)
echo "已完成本地校验 $out"
