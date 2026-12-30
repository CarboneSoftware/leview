#!/usr/bin/env bash
#
# Builds libmpv-2.dll without zvbi and LCEVCdec. build.ps1 runs it inside the image that it names. See
# docs/decisions/0016-own-libmpv-build.md.
#
# It is ci/build-mingw64-full.sh of mpv v0.42.0 with these changes: every source is a fixed revision,
# FFmpeg is configured without the two libraries, the result does not have the time of the build, and only the
# library is built. The options of each library are those of mpv: compare them when mpv changes.
set -euo pipefail

: "${FFBUILD_PREFIX:?not running in a FFmpeg-Builds image}"
: "${IMAGE:?run it with build.ps1}"

package=libmpv-0.42.0-leview.1-x86_64.zip

# Name, repository and commit. Those of native/SOURCES.md, and windows-rs, which only makes the headers of cppwinrt.
sources="\
mpv https://github.com/mpv-player/mpv b0841e8c4d156b8403dc1876c4cbd9011eb583f3
ffmpeg https://github.com/FFmpeg/FFmpeg baa68e68b34e2de912eb7e94342cebd2545f05ed
LuaJIT https://github.com/LuaJIT/LuaJIT ea9eb7edb5eac4a9d175d74523db34fac0fa5180
libsixel https://github.com/saitoha/libsixel 3c9fd6a294b2d0338482f9a5d5772827d82cfa9d
libarchive https://github.com/libarchive/libarchive 4dde0f509c25dacb8e3edcac84d80eedb3013ca9
uchardet https://gitlab.freedesktop.org/uchardet/uchardet ae6302a016088ad07177f86d417b20010053632b
subrandr https://github.com/afishhh/subrandr a41311bb5e382abcc47ef141e2ea1098d22a8d58
cppwinrt https://github.com/microsoft/cppwinrt 69c78cfc7920367c4ce9cc024cf8c5b8d217fb1b
windows-rs https://github.com/microsoft/windows-rs 65c0c07b5b88ac031cf56acddd9f892efee1634a"
cppwinrt_ver=2.0.250303.1

fail() { echo "error: $1" >&2; exit 1; }

mkdir /build
cd /build

echo "== Removing zvbi and LCEVCdec from the libraries of the image"
forbidden=(-iname '*zvbi*' -o -iname '*lcevc*')
find "$FFBUILD_PREFIX" \( "${forbidden[@]}" \) -print -prune -exec rm -r {} +
[[ -z $(find "$FFBUILD_PREFIX" \( "${forbidden[@]}" \)) ]] || fail "zvbi or LCEVCdec is still in $FFBUILD_PREFIX"
! grep -rliE 'zvbi|lcevc' "$FFBUILD_PREFIX/lib/pkgconfig" || fail "a library of the image needs zvbi or LCEVCdec"

echo "== Downloading the sources"
while read -r name url commit; do
    git init -q "$name"
    # Only the metadata of Windows is needed of windows-rs, which is large.
    [[ $name != windows-rs ]] || git -C "$name" sparse-checkout set crates/libs/bindgen/default
    git -C "$name" fetch -q --depth=1 "$url" "$commit"
    git -C "$name" checkout -q FETCH_HEAD
    [[ $(git -C "$name" rev-parse HEAD) == "$commit" ]] || fail "$name is not at $commit"
    [[ ! -e $name/.gitmodules ]] || fail "$name has submodules, which are not downloaded"
done <<<"$sources"
git -C mpv tag v0.42.0

SOURCE_DATE_EPOCH=$(git -C mpv show -s --format=%ct)
export SOURCE_DATE_EPOCH TZ=UTC

. mpv/ci/build-common.sh

# The headers of the dependencies are not mpv's to fix: --werror is only for its own code.
CFLAGS="${CFLAGS/-I${FFBUILD_PREFIX}\/include/-isystem${FFBUILD_PREFIX}/include}"
CXXFLAGS="${CXXFLAGS/-I${FFBUILD_PREFIX}\/include/-isystem${FFBUILD_PREFIX}/include}"

build_ffmpeg() {
    cd /build/ffmpeg
    local options=$FF_CONFIGURE library
    for library in libzvbi liblcevc-dec; do
        options="${options//--enable-$library/--disable-$library}"
    done
    # rav1e and librsvg bring their own Rust runtime, which clashes with subrandr's.
    # shellcheck disable=SC2086
    ./configure --prefix="$FFBUILD_PREFIX" --pkg-config-flags="--static" \
        $FFBUILD_TARGET_FLAGS $options \
        --extra-cflags="$FF_CFLAGS" --extra-cxxflags="$FF_CXXFLAGS" \
        --extra-libs="$FF_LIBS" --extra-ldflags="$FF_LDFLAGS" \
        --extra-ldexeflags="$FF_LDEXEFLAGS" \
        --cc="$CC" --cxx="$CXX" --ar="$AR" --ranlib="$RANLIB" --nm="$NM" \
        --enable-static --disable-shared --disable-{doc,programs} \
        --disable-{librav1e,librsvg,openal} || { tail -50 ffbuild/config.log; exit 1; }
    for library in LIBZVBI LIBLCEVC_DEC; do
        grep -qx "#define CONFIG_$library 0" config.h || fail "FFmpeg has $library"
    done
    make -j"$(nproc)"
    make install
}

build_luajit() {
    cd /build/LuaJIT
    # -ldl is not needed on Windows.
    sed -i "/^Libs\.private/d" etc/luajit.pc
    # FILE_T and INSTALL_DEP are only for its install target.
    make TARGET_SYS=Windows PREFIX="$FFBUILD_PREFIX" HOST_CC="$HOST_CC" \
        CFLAGS="$HOST_CFLAGS" CROSS="$FFBUILD_CROSS_PREFIX" TARGET_CFLAGS="$CFLAGS" \
        BUILDMODE=static XCFLAGS=-DLUAJIT_ENABLE_LUA52COMPAT FILE_T=luajit.exe \
        INSTALL_DEP=src/luajit.exe amalg install
}

build_libsixel() {
    cd /build/libsixel
    ./configure --prefix="$FFBUILD_PREFIX" --host="$FFBUILD_TOOLCHAIN" --disable-shared \
        --disable-{img2sixel,sixel2png,python} --without-{jpeg,libcurl,png}
    make -j"$(nproc)"
    make install
}

build_libarchive() {
    cmake -S /build/libarchive -B /build/libarchive/build -GNinja \
        -DCMAKE_TOOLCHAIN_FILE="$FFBUILD_CMAKE_TOOLCHAIN" \
        -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$FFBUILD_PREFIX" \
        -DBUILD_SHARED_LIBS=OFF -DENABLE_{CAT,CPIO,TAR,TEST,UNZIP}=OFF \
        -DENABLE_{LIBXML2,OPENSSL,PCRE2POSIX}=OFF
    cmake --build /build/libarchive/build --target install
}

build_uchardet() {
    cmake -S /build/uchardet -B /build/uchardet/build -GNinja \
        -DCMAKE_TOOLCHAIN_FILE="$FFBUILD_CMAKE_TOOLCHAIN" \
        -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$FFBUILD_PREFIX" \
        -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
        -DBUILD_SHARED_LIBS=OFF -DBUILD_BINARY=OFF
    cmake --build /build/uchardet/build --target install
}

build_subrandr() {
    cd /build/subrandr
    cargo --locked xtask install --prefix "$FFBUILD_PREFIX" --target "$FFBUILD_RUST_TARGET" \
        --static-library true --shared-library false
    # xtask runs cargo again without --locked.
    git diff --exit-code Cargo.lock
}

# mpv's win32-smtc needs the headers of C++/WinRT, made from the metadata of Windows in windows-rs.
build_cppwinrt() {
    CFLAGS="$HOST_CFLAGS" CXXFLAGS="$HOST_CXXFLAGS" LDFLAGS="" \
        cmake -S /build/cppwinrt -B /build/cppwinrt/build -GNinja \
        -DCMAKE_CXX_COMPILER="$HOST_CXX" -DCMAKE_BUILD_TYPE=Release \
        -DCPPWINRT_BUILD_VERSION="$cppwinrt_ver"
    cmake --build /build/cppwinrt/build --target cppwinrt
    /build/cppwinrt/build/cppwinrt -input /build/windows-rs/crates/libs/bindgen/default \
        -output "$FFBUILD_PREFIX/include"
}

echo "== Building FFmpeg, and the small libraries beside it"
declare -A small
for library in luajit libsixel libarchive uchardet subrandr cppwinrt; do
    "build_$library" >"/build/$library.log" 2>&1 &
    small[$library]=$!
done
(build_ffmpeg)
for library in "${!small[@]}"; do
    wait "${small[$library]}" || { tail -50 "/build/$library.log"; fail "$library was not built"; }
done

echo "== Building mpv"
cd /build/mpv
mkdir subprojects
cp /recipe/mujs.wrap subprojects/
meson subprojects download
# With --prefer-static meson looks for libiconv only in the folders of the compiler, so it goes in the link
# arguments: https://github.com/mesonbuild/meson/issues/10172
# The last argument and build-date are not mpv's: they leave the time of the build out of the file.
link_args="$FF_LIBS -L$FFBUILD_PREFIX/lib -liconv -Wl,--no-insert-timestamp"
# shellcheck disable=SC2086
meson setup build --cross-file /cross.meson $common_args \
    --buildtype=release --prefer-static --default-library=shared \
    -Dc_link_args="$link_args" -Dcpp_link_args="$link_args" \
    -Dgpl=true --force-fallback-for=mujs \
    -Dmujs:werror=false -Dmujs:default_library=static -Dlua=luajit \
    -D{amf,d3d11,iconv,javascript,lcms2,libarchive,libbluray,libcurl}=enabled \
    -D{shaderc,sixel,spirv-cross,subrandr,uchardet,vapoursynth,vulkan}=enabled \
    -D{win32-smtc,zimg,dvda,dvdnav,rubberband}=enabled \
    -Dbuild-date=false
ninja -C build libmpv-2.dll

echo "== Packaging"
mkdir /build/package
cd /build/package
cp ../mpv/build/libmpv-2.dll ../mpv/LICENSE.GPL .
"${FFBUILD_CROSS_PREFIX}strip" libmpv-2.dll
! grep -aqE '_vbi_|libzvbi[_:]|LCEVC_' libmpv-2.dll || fail "libmpv-2.dll has zvbi or LCEVCdec"
{
    echo "libmpv-2.dll of mpv 0.42.0 without zvbi and LCEVCdec, built for Leview."
    echo "How: native/libmpv in https://github.com/CarboneSoftware/leview"
    printf '\nImage\n%s\n' "$IMAGE"
    printf '\nSources\n%s\n' "$sources"
    grep '^source_' /recipe/mujs.wrap | sed 's/^/mujs /'
    printf '\nTools\n'
    "$CC" --version | head -1
    rustc --version
    printf 'meson %s\n' "$(meson --version)"
    printf '\nConfiguration of FFmpeg\n'
    sed -n 's/^#define FFMPEG_CONFIGURATION "\(.*\)"$/\1/p' ../ffmpeg/config.h
    printf '\nConfiguration of mpv\n'
    sed -n 's/^#define CONFIGURATION "\(.*\)"$/\1/p' ../mpv/build/config.h
} >BUILD.txt
touch -d "@$SOURCE_DATE_EPOCH" ./*
rm -f "/out/$package"
zip -X -9 "/out/$package" libmpv-2.dll LICENSE.GPL BUILD.txt
cp libmpv-2.dll BUILD.txt /out/
cd /out
stat -c 'target/libmpv/%n, %s bytes' "$package"
sha256sum "$package"
