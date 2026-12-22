#!/usr/bin/env bash
# Windows 版（x86_64、mingw-w64）の C のライブラリを Linux 上で組み立てて winlibs/ に置く。
# Tsurugi.toml の [native.windows] がここを参照する。
#
#   tools/build-winlibs.sh            # 必要なもの：x86_64-w64-mingw32-gcc、cmake、make、autoconf・automake・libtool、perl、tclsh
#
# msquic（OpenSSL 版。wine の Schannel は QUIC に対応しないため）と WebView2Loader.dll は公式の NuGet パッケージから取る。
# 他は既知の版のソースから静的ライブラリにする（libsodium、OpenSSL の libcrypto、SQLCipher、libcurl（Schannel）、zlib、libpng、libjpeg-turbo）。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/winlibs"
WORK="${WINLIBS_WORK:-$ROOT/target/winlibs-build}"
HOST=x86_64-w64-mingw32
JOBS="$(nproc)"
mkdir -p "$OUT/lib" "$OUT/include" "$OUT/bin" "$WORK"
cd "$WORK"

MSQUIC_VERSION=2.6.5
WEBVIEW2_VERSION=1.0.4402.50
SODIUM_TAG=1.0.20-RELEASE
OPENSSL_TAG=openssl-3.0.15
SQLCIPHER_TAG=v4.6.1
CURL_TAG=curl-8_11_1
ZLIB_TAG=v1.3.1
PNG_TAG=v1.6.44
JPEG_TAG=3.0.4

cat > toolchain.cmake <<EOF
set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_C_COMPILER $HOST-gcc)
set(CMAKE_CXX_COMPILER $HOST-g++)
set(CMAKE_RC_COMPILER $HOST-windres)
set(CMAKE_FIND_ROOT_PATH /usr/$HOST $OUT)
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
EOF

fetch() { # fetch <repo> <tag> <dir>
  [ -d "$3" ] || git clone -q --depth 1 -b "$2" "https://github.com/$1" "$3"
}
done_mark() { [ -f "$WORK/.$1.done" ]; }
mark() { touch "$WORK/.$1.done"; echo "[winlibs] $1 ok"; }

if ! done_mark msquic; then
  curl -sSL -o msquic.nupkg "https://api.nuget.org/v3-flatcontainer/microsoft.native.quic.msquic.openssl/$MSQUIC_VERSION/microsoft.native.quic.msquic.openssl.$MSQUIC_VERSION.nupkg"
  rm -rf msquic && mkdir msquic && (cd msquic && unzip -q ../msquic.nupkg)
  cp msquic/build/native/lib/x64/msquic.lib "$OUT/lib/msquic.lib"
  cp msquic/build/native/bin/x64/msquic.dll "$OUT/bin/"
  mark msquic
fi

if ! done_mark webview2; then
  # 画面の窓（WebView2）の読込み用 DLL。実行ファイルの隣に置く
  curl -sSL -o webview2.nupkg "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/$WEBVIEW2_VERSION/microsoft.web.webview2.$WEBVIEW2_VERSION.nupkg"
  rm -rf webview2 && mkdir webview2 && (cd webview2 && unzip -q ../webview2.nupkg)
  cp webview2/runtimes/win-x64/native/WebView2Loader.dll "$OUT/bin/"
  mark webview2
fi

if ! done_mark zlib; then
  fetch madler/zlib $ZLIB_TAG zlib
  cmake -S zlib -B zlib/b -G Ninja -DCMAKE_TOOLCHAIN_FILE="$WORK/toolchain.cmake" -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$OUT" -DZLIB_BUILD_EXAMPLES=OFF >/dev/null
  cmake --build zlib/b >/dev/null && cmake --install zlib/b >/dev/null
  # 静的ライブラリを -lz で使えるようにする
  cp "$OUT/lib/libzlibstatic.a" "$OUT/lib/libz.a"
  mark zlib
fi

if ! done_mark png; then
  fetch pnggroup/libpng $PNG_TAG libpng
  cmake -S libpng -B libpng/b -G Ninja -DCMAKE_TOOLCHAIN_FILE="$WORK/toolchain.cmake" -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$OUT" \
    -DPNG_SHARED=OFF -DPNG_TESTS=OFF -DPNG_TOOLS=OFF -DZLIB_LIBRARY="$OUT/lib/libz.a" -DZLIB_INCLUDE_DIR="$OUT/include" >/dev/null
  cmake --build libpng/b >/dev/null && cmake --install libpng/b >/dev/null
  [ -f "$OUT/lib/libpng.a" ] || cp "$OUT"/lib/libpng16*.a "$OUT/lib/libpng.a"
  mark png
fi

if ! done_mark jpeg; then
  fetch libjpeg-turbo/libjpeg-turbo $JPEG_TAG libjpeg-turbo
  cmake -S libjpeg-turbo -B libjpeg-turbo/b -G Ninja -DCMAKE_TOOLCHAIN_FILE="$WORK/toolchain.cmake" -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$OUT" \
    -DENABLE_SHARED=OFF -DENABLE_STATIC=ON -DWITH_TURBOJPEG=ON -DCMAKE_SYSTEM_PROCESSOR=AMD64 -DREQUIRE_SIMD=OFF >/dev/null
  cmake --build libjpeg-turbo/b >/dev/null && cmake --install libjpeg-turbo/b >/dev/null
  [ -f "$OUT/lib/libturbojpeg.a" ] || cp "$OUT/lib/turbojpeg-static.lib" "$OUT/lib/libturbojpeg.a"
  mark jpeg
fi

if ! done_mark sodium; then
  fetch jedisct1/libsodium $SODIUM_TAG libsodium
  (cd libsodium && ./configure -q --host=$HOST --prefix="$OUT" --disable-shared --enable-static >/dev/null && make -s -j"$JOBS" >/dev/null && make -s install >/dev/null)
  mark sodium
fi

if ! done_mark openssl; then
  fetch openssl/openssl $OPENSSL_TAG openssl
  (cd openssl && ./Configure mingw64 no-shared no-tests --cross-compile-prefix=$HOST- --prefix="$OUT" --libdir=lib >/dev/null && make -s -j"$JOBS" build_libs >/dev/null && make -s install_dev >/dev/null)
  mark openssl
fi

if ! done_mark sqlcipher; then
  fetch sqlcipher/sqlcipher $SQLCIPHER_TAG sqlcipher
  # 合併ファイル（sqlite3.c）は Linux 側で作り、mingw で翻訳する
  (cd sqlcipher && ./configure -q --with-crypto-lib=none >/dev/null && make -s sqlite3.c >/dev/null)
  $HOST-gcc -O2 -c sqlcipher/sqlite3.c -o sqlcipher/sqlite3.o -I"$OUT/include" \
    -DSQLITE_HAS_CODEC -DSQLCIPHER_CRYPTO_OPENSSL -DSQLITE_TEMP_STORE=2 -DSQLITE_ENABLE_FTS5 -DSQLITE_THREADSAFE=1
  $HOST-ar rcs "$OUT/lib/libsqlcipher.a" sqlcipher/sqlite3.o
  cp sqlcipher/sqlite3.h "$OUT/include/"
  mark sqlcipher
fi

if ! done_mark curl; then
  fetch curl/curl $CURL_TAG curl
  cmake -S curl -B curl/b -G Ninja -DCMAKE_TOOLCHAIN_FILE="$WORK/toolchain.cmake" -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$OUT" \
    -DBUILD_SHARED_LIBS=OFF -DBUILD_CURL_EXE=OFF -DBUILD_TESTING=OFF -DCURL_USE_SCHANNEL=ON -DCURL_USE_OPENSSL=OFF -DCURL_USE_LIBPSL=OFF \
    -DCURL_USE_LIBSSH2=OFF -DUSE_NGHTTP2=OFF -DCURL_ZLIB=OFF -DCURL_BROTLI=OFF -DCURL_ZSTD=OFF -DUSE_LIBIDN2=OFF -DENABLE_UNICODE=ON >/dev/null
  cmake --build curl/b >/dev/null && cmake --install curl/b >/dev/null
  mark curl
fi

echo "[winlibs] done: $OUT"
