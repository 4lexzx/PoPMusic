#!/usr/bin/env bash
# Compila la app y genera dist/PoPMusic-PC-Setup-X.Y.Z.exe (necesita NSIS 3).
set -e
cd "$(dirname "$0")"
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
nsis=${MAKENSIS:-$(command -v makensis || find "$LOCALAPPDATA/electron-builder/Cache" -name makensis.exe | grep -v Bin | head -1)}
cargo build --release
rm -rf "dist/PoP Music"
mkdir -p "dist/PoP Music"
cp target/release/popmusic.exe "dist/PoP Music/PoP Music.exe"
cp -r yt-dlp "dist/PoP Music/yt-dlp"
"$nsis" -V2 -INPUTCHARSET UTF8 "-DVERSION=$v" instalador.nsi
ls -la dist/*.exe
