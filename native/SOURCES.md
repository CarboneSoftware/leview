# Source code of the programs inside Leview

Leview is free software under GPL-3.0-or-later. Its source code is at
https://github.com/CarboneSoftware/leview, under the tag of each version (`v<version>`).

It comes with these programs of others. FFmpeg is exactly as its builder publishes it. The library of mpv is our own build
of its source code, without changes in it. Their licences, and those of the libraries inside them, are in the list of
third-party licences that Leview shows in Settings and that is installed beside it.

| Program | Source code | Published as |
| --- | --- | --- |
| mpv 0.42.0 (`libmpv-2.dll`) | https://github.com/mpv-player/mpv, tag `v0.42.0`, commit `b0841e8c4d156b8403dc1876c4cbd9011eb583f3` | https://github.com/CarboneSoftware/leview/releases/download/libmpv-0.42.0-leview.1/libmpv-0.42.0-leview.1-x86_64.zip |
| FFmpeg 9.1 (`ffmpeg.exe`, `ffprobe.exe`) | https://github.com/FFmpeg/FFmpeg, commit `74e4393595cf2b5857f0da925c4e0dd74ea306e5` | https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.7z |

FFmpeg has files of libjpeg: this software is based in part on the work of the Independent JPEG Group.

These libraries are inside `leview.exe`. They are built from their source code without changes other than those of
the recipes of vcpkg in `native/vcpkg/ports` and in https://github.com/microsoft/vcpkg, tag `2026.10.16`. To use
another version of them, change `native/manifest.toml` and build Leview again.

| Library | Source code |
| --- | --- |
| libheif 1.23.7 | https://github.com/strukturag/libheif/tree/v1.23.7 |
| libde265 1.1.3 | https://github.com/strukturag/libde265/tree/v1.1.3 |
| dav1d 1.5.5 | https://github.com/videolan/dav1d/tree/1.5.5 |

libwebp 1.6.0, which is written in C, is inside `leview.exe` too. It is built from the source code that comes in the
crate `libwebp-sys` 0.14.5 (https://crates.io/crates/libwebp-sys/0.14.5), which is that of
https://github.com/webmproject/libwebp, tag `v1.6.0`.

The libraries written in Rust, with the address of each one, are in the list of third-party licences.

Some addresses below are for Git or Subversion and not for a browser: those of `git.code.sf.net`,
`git.savannah.gnu.org`, `svn.code.sf.net` and `svn.xvid.org`. The last one asks for a user, which is `anonymous`,
without a password.

If an address stops working, or you need the source code of something that is not here, ask for it at
https://github.com/CarboneSoftware/leview/issues.

## Libraries inside `libmpv-2.dll`

We build it with the scripts in `native/libmpv` of the source code of Leview: https://github.com/CarboneSoftware/leview,
under the tag of the version of Leview. `build.sh` is `ci/build-mingw64-full.sh` of mpv with fixed revisions and without
two libraries, those for teletext and for the enhancement layer of LCEVC. `docs/decisions/0016-own-libmpv-build.md` says why,
and how to repeat the build. `BUILD.txt`, in the published file, has the image, the revisions, the compilers and the options.

It is built in this image of https://github.com/BtbN/FFmpeg-Builds, which has the compilers and the libraries of the table
below already built:

`ghcr.io/btbn/ffmpeg-builds/win64-gpl@sha256:5bba0b6c56813c2be53dbe5179a58944d6ccb7c12df9b585c985f8088db57734`

Its content is that of commit `162691525a439dbec17f5d01a8d241f134b7516d` of that project, where the recipe of each library is, with
the changes that it makes to its source code. That commit has the revisions of
`c63bb308a1de656b425c132a8102f8fd5389afc5`, of 4 November 2026, and only leaves the library for teletext out.

FFmpeg inside it: https://github.com/FFmpeg/FFmpeg, commit
`baa68e68b34e2de912eb7e94342cebd2545f05ed`.

| Library | Repository | Revision |
| --- | --- | --- |
| amf | https://github.com/GPUOpen-LibrariesAndSDKs/AMF | `57ee0cfb0e1a08d9041f77435653794c1b012be0` |
| aom | https://aomedia.googlesource.com/aom | `9ace39e02a34992b83fc7f7f2bfbbd2e79348c74` |
| avisynth | https://github.com/AviSynth/AviSynthPlus | `523370a39933e2f9c208a5d74c1d35d43d177a76` |
| brotli | https://github.com/google/brotli | `2e2bcf17ae7115d84ef6588d9a3651cc987d73e7` |
| chromaprint | https://github.com/acoustid/chromaprint | `3b38c100022bdfb49be7797c4828a476f1621d55` |
| dav1d | https://code.videolan.org/videolan/dav1d | `b8b2d726b4b78a2fb174cb45baff441b5969672c` |
| davs2 | https://github.com/pkuvcl/davs2 | `b41cf117452e2d73d827f02d3e30aa20f1c721ac` |
| ffnvcodec | https://github.com/FFmpeg/nv-codec-headers | `f2053071ea93137255b6dcf42e9b4c9e0965a44e` |
| fftw3 | https://github.com/FFTW/fftw3 | `a7b679c528330cf6258253d6dcf5ec90552e6c93` |
| fontconfig | https://gitlab.freedesktop.org/fontconfig/fontconfig | `b25ffeabd15b76f86c0c6736f6df2f1b89858010` |
| freetype | https://gitlab.freedesktop.org/freetype/freetype | `4ba7c3d82ab8b3cc80b869337d2c2b1913c5e415` |
| frei0r | https://github.com/dyne/frei0r | `618dde79716fab4e428a05e6476325b9e6f5b063` |
| fribidi | https://github.com/fribidi/fribidi | `d2f3e1f4946e7cef9789e1c3ebdb4a60d4314c7f` |
| gme | https://github.com/libgme/game-music-emu | `f68963b1de0633149b05732113d3c3113c6f63a1` |
| gmp | https://github.com/BtbN/gmplib | `5c3e9a9d52b697cab7b7d26a53972a3bf922d59a` |
| gnulib | https://git.savannah.gnu.org/git/gnulib | `5df606bbd0ef54a8f150c3303c870b9381a661f0` |
| harfbuzz | https://github.com/harfbuzz/harfbuzz | `75d8ac5d2313842550174eaab0cbaf653c8f2f77` |
| kvazaar | https://github.com/ultravideo/kvazaar | `1f11f9ae33ef0cbe48a7d335b7144af1ecfe8092` |
| lcms2 | https://github.com/mm2/Little-CMS | `1112313b3784ced9297d8c0ee076aba17499827a` |
| libaribb24 | https://github.com/nkoriyama/aribb24 | `5e9be272f96e00f15a2f3c5f8ba7e124862aec38` |
| libaribcaption | https://github.com/xqq/libaribcaption | `37dde0f32652c32aa98bf92278944d1cfb2e7354` |
| libass | https://github.com/libass/libass | `f61db567e6593df3470e91594bcd4ad2d0473aff` |
| libbluray | https://code.videolan.org/videolan/libbluray | `f33a738fd7bb8b5e1148b0a5424778db7342450b` |
| libcurl | https://github.com/curl/curl | `bc677a8f16a51e728136eff130509cfac57aad19` |
| libdvdcss | https://code.videolan.org/videolan/libdvdcss | `811ce97a1d4d1c9d936f4b2707f533a9ef768251` |
| libdvdnav | https://code.videolan.org/videolan/libdvdnav | `8147ccd35e5aae4afdd21171cf7b6b4d8f179d28` |
| libdvdread | https://code.videolan.org/videolan/libdvdread | `0f30df53125b564ef45903714403ce0a1e6c5e9e` |
| libffi | https://github.com/libffi/libffi | `bc553867367246d140cd156f060bd0409f57f157` |
| libiconv | https://git.savannah.gnu.org/git/libiconv | `b5a1735e02bf43ee6e490fcf9395e8abc8d32432` |
| libjxl | https://github.com/libjxl/libjxl | `e47d2a2b5bb418f2947ce07f36cb048861db3820` |
| libmp3lame | https://svn.code.sf.net/p/lame/svn/trunk/lame | `7113` |
| libogg | https://github.com/xiph/ogg | `06a5e0262cdc28aa4ae6797627a783b5010440f0` |
| libopus | https://github.com/xiph/opus | `a8b2545eec71e0f53ecead2d583e7b6baa42684d` |
| libplacebo | https://code.videolan.org/videolan/libplacebo | `275f7dea27924cdd34ab2e6c20e448b6bc4fab65` |
| libpng | https://github.com/glennrp/libpng | `0b0876829d77db0827a8cc2c4326f63be22b2aa1` |
| libpsl | https://github.com/rockdaboot/libpsl | `620d51d13351e8f3cb724471032246592c9bbd69` |
| librist | https://code.videolan.org/rist/librist | `47ad5513d1aa0adb692d78f635512e7fa123f06e` |
| libsamplerate | https://github.com/libsndfile/libsamplerate | `0844c208f683527c08ea8a80acc13b398aa9c8bf` |
| libssh | https://gitlab.com/libssh/libssh-mirror | `9de02f3d01ba16d06f46c0c4d27aa08d8deeecee` |
| libtheora | https://github.com/xiph/theora | `28fd5ec77f0ad0e07a371cef1047828116f6bd8a` |
| libudfread | https://code.videolan.org/videolan/libudfread | `b0bc6957e7e07d5f35391f210596d9eb71cffdd9` |
| libunibreak | https://github.com/adah1972/libunibreak | `f8172fe771ef620112247cadfb876aecaa4f769e` |
| libva | https://github.com/intel/libva | `f052e984e0c8bf10784198cc311b23c567b1367f` |
| libvorbis | https://github.com/xiph/vorbis | `1b75110b5a2754ba1931d82dd83cb822b266a21d` |
| libvpx | https://chromium.googlesource.com/webm/libvpx | `900b2a52b69e9d4ab72eb855c365da1100c50eb1` |
| libwebp | https://chromium.googlesource.com/webm/libwebp | `1844042d1ca751e62e61df7617dba19c98588339` |
| libxml2 | https://github.com/GNOME/libxml2 | `c79c9612fcc77b06b0d16f35fd363d938bdbbf5e` |
| libzmq | https://github.com/zeromq/libzmq | `46493370217ac135246617fa2f6ac819d8b61bfc` |
| lilv | https://github.com/lv2/lilv | `4b8f30055fa5cb4134a2eb45fc1555bc04289314` |
| list | https://github.com/publicsuffix/list | `8437e5262f13305f94087abe699b4fe2be1d1de8` |
| lv2 | https://github.com/lv2/lv2 | `3c57dae600a5ad8d05acd53ee3490f7d91cb7be6` |
| mbedtls | https://github.com/ARMmbed/mbedtls | `v4.2.0` |
| mingw | https://git.code.sf.net/p/mingw-w64/mingw-w64 | `7213d719fe344553aa24fef7cc7dedee4940d594` |
| mingw-std-threads | https://github.com/meganz/mingw-std-threads | `c931bac289dd431f1dd30fc4a5d1a7be36668073` |
| nghttp2 | https://github.com/nghttp2/nghttp2 | `3baf9561e09f7ac8b0dce6e84132ce3909309ef0` |
| nghttp3 | https://github.com/ngtcp2/nghttp3 | `ac11a456eb9d76e55fd6c1626727111cd29d5459` |
| ngtcp2 | https://github.com/ngtcp2/ngtcp2 | `20da63db12a3e7fd2a3ae1a9f15be3cadd3f2695` |
| nv-codec-headers | https://github.com/FFmpeg/nv-codec-headers | `ced4f8eba3ba5dd431932cba17928f0dffdaeb2b` |
| nv-codec-headers | https://github.com/FFmpeg/nv-codec-headers | `833faee5f7b8d3f56444347c587f4aed11ee213f` |
| onevpl | https://github.com/intel/libvpl | `674d015bcb294bc39fa276e99a652ea045423e82` |
| openapv | https://github.com/AcademySoftwareFoundation/openapv | `b4ff69856b4c3e8849df431ee3db54fd535f9bf3` |
| opencl | https://github.com/KhronosGroup/OpenCL-Headers | `82f60316cc142e7b21dc1d8983b26de18858fbd9` |
| OpenCL-ICD-Loader | https://github.com/KhronosGroup/OpenCL-ICD-Loader | `5192c84f8059e5f703e5452929b613f9487f6e4c` |
| opencore-amr | https://git.code.sf.net/p/opencore-amr/code | `7dba8c32238418ce0b316a852b2224df586ca896` |
| openh264 | https://github.com/cisco/openh264 | `1bca62311e447fd9c39fc93de2c4b96cd5ce971c` |
| openjpeg | https://github.com/uclouvain/openjpeg | `8314119b067c0fc77834731168daaebd379fdb12` |
| openmpt | https://github.com/OpenMPT/openmpt | `3ee3c8000b45886703816fd027369ab6ad6fc6cb` |
| openssl | https://github.com/openssl/openssl | `openssl-3.6.5` |
| pcre2 | https://github.com/PCRE2Project/pcre2 | `be940c4eaec0bc4117e06e8f14e56bf82089be6b` |
| pixman | https://gitlab.freedesktop.org/pixman/pixman | `e7fd44140fe6edef507d54bdbc25c09543ffc936` |
| rubberband | https://github.com/breakfastquay/rubberband | `e4296ac80b1170018a110bc326fd0d45a0eb27d6` |
| sdl | https://github.com/libsdl-org/SDL | `8acf7cfc0f88717e5c036f60f0314bfcafe39189` |
| serd | https://github.com/drobilla/serd | `b621b0bc790d1e8102d3138ead16b974ddda8432` |
| shaderc | https://github.com/google/shaderc | `2737994b552137a85545f956e303d620e6ff232c` |
| snappy | https://github.com/google/snappy | `946606459314e55d029c85f9a8c46f8809467f0f` |
| sord | https://github.com/drobilla/sord | `4b5232bb91e7f2f1b84df384494d073fabbcd312` |
| soxr | https://git.code.sf.net/p/soxr/code | `945b592b70470e29f917f4de89b4281fbbd540c0` |
| spirv-cross | https://github.com/KhronosGroup/SPIRV-Cross | `300681bbcb8365a8d1eacdacdbdd0249bbf1d6b1` |
| spirv-headers | https://github.com/KhronosGroup/SPIRV-Headers | `fbf86836a9b1966586faf7be7bb8a6440e156d62` |
| sratom | https://github.com/lv2/sratom | `9e8ee84eed502e6030ce8bb49694fd28542b08fc` |
| srt | https://github.com/Haivision/srt | `9f2390232a8256ed4c72a5418c2b2777c49ad737` |
| svtav1 | https://github.com/AOMediaCodec/SVT-AV1 | `ad11d76a6c9cb05ec49d166cf20ec5d286715dc1` |
| twolame | https://github.com/njh/twolame | `6fced852d4d5cfad58cf9dbe3ea619b08e87d398` |
| uavs3d | https://github.com/uavs3/uavs3d | `0e20d2c291853f196c68922a264bcd8471d75b68` |
| vapoursynth | https://github.com/vapoursynth/vapoursynth | `R81` |
| vidstab | https://github.com/georgmartius/vid.stab | `e2445c4081658318223762a696eb1c645c2d7168` |
| vmaf | https://github.com/Netflix/vmaf | `f712fa7564fe49b12991d83920b83573af2ae063` |
| vulkan-headers | https://github.com/KhronosGroup/Vulkan-Headers | `v1.4.366` |
| Vulkan-Headers | https://github.com/KhronosGroup/Vulkan-Headers | `v1.4.366` |
| vulkan-loader | https://github.com/BtbN/Vulkan-Shim-Loader | `65b3936528cd92eb4ea3de485d03f858a3850484` |
| vvenc | https://github.com/fraunhoferhhi/vvenc | `0e7508b811bbea3cd510956ddb3193f3a4c93684` |
| x264 | https://code.videolan.org/videolan/x264 | `0480cb05fa188d37ae87e8f4fd8f1aea3711f7ee` |
| x265 | https://github.com/Multicorewareinc/x265 | `5143a2a00ad0cc600831654a248b96ec7307eb4a` |
| xavs2 | https://github.com/pkuvcl/xavs2 | `eae1e8b9d12468059bdd7dee893508e470fa83d8` |
| xvid | https://svn.xvid.org/trunk/xvidcore | `2204` |
| xxhash | https://github.com/Cyan4973/xxHash | `61fd0fece2ebafc5bd9b573050e0c046c4e48d28` |
| xz | https://github.com/tukaani-project/xz | `299eb5c3f597f107fd6019bf156885ac8bfaa5ea` |
| zimg | https://github.com/sekrit-twc/zimg | `67e0603271c080e22c8429856dd4a8a56587e61e` |
| zix | https://github.com/drobilla/zix | `17d632393f5addb6fa24dda2927b96515407cca7` |
| zlib | https://github.com/madler/zlib | `9d314c341b2ce16e01ae44e27ec3dd2f32aa58fd` |
| zstd | https://github.com/facebook/zstd | `49cf51799ea051457f57243527aa2058f999f005` |

The image has them all. The build may leave some of them out of the library.

`build.sh` adds these, at exactly these revisions:

| Library | Source code | Revision |
| --- | --- | --- |
| C++/WinRT | https://github.com/microsoft/cppwinrt | `2.0.250303.1` |
| libarchive | https://github.com/libarchive/libarchive | `4dde0f509c25dacb8e3edcac84d80eedb3013ca9`, 3.9.0dev |
| libsixel | https://github.com/saitoha/libsixel | `3c9fd6a294b2d0338482f9a5d5772827d82cfa9d` |
| LuaJIT | https://github.com/LuaJIT/LuaJIT | `ea9eb7edb5eac4a9d175d74523db34fac0fa5180`, 2.1.1793383622 |
| MuJS | https://mujs.com/downloads/mujs-1.3.8.tar.gz | `1.3.8` |
| subrandr | https://github.com/afishhh/subrandr | `a41311bb5e382abcc47ef141e2ea1098d22a8d58` |
| uchardet | https://gitlab.freedesktop.org/uchardet/uchardet | `v0.0.8` |

The headers of C++/WinRT are generated from the metadata of Windows that is in https://github.com/microsoft/windows-rs, commit
`65c0c07b5b88ac031cf56acddd9f892efee1634a`. It only describes the interfaces of Windows: no code of windows-rs is in the library.

The compilers add their own libraries. The versions of GCC and Rust are those of the image:

| Library | Source code | Version |
| --- | --- | --- |
| GCC runtime | https://gcc.gnu.org/git/gcc.git | `16.2.0` |
| Rust standard library | https://github.com/rust-lang/rust | `1.99.1` |

subrandr also brings the libraries written in Rust of its `Cargo.lock`, which are at https://crates.io.

## Libraries inside `ffmpeg.exe` and `ffprobe.exe`

They are those that https://www.gyan.dev/ffmpeg/builds lists for this build. In a version such as
`v3.15.3-196-ge0425ecc02`, what follows the last `g` is the commit. Those that end in a hyphen and a number,
such as `1.5.3-1`, are packages of MSYS2: its recipes are at
https://github.com/msys2/MINGW-packages and the source code it used at
https://repo.msys2.org/mingw/sources.

| Library | Repository | Version |
| --- | --- | --- |
| amf-headers | https://github.com/GPUOpen-LibrariesAndSDKs/AMF | `1.5.3-1` |
| aom | https://aomedia.googlesource.com/aom | `v3.15.3-196-ge0425ecc02` |
| avisynth+ | https://github.com/AviSynth/AviSynthPlus | `v3.7.6-82-gb5ec8855` |
| cairo | https://gitlab.freedesktop.org/cairo/cairo | `1.18.6-9-g07adef44b` |
| curl | https://github.com/curl/curl | `curl-8_23_0-379-g9637d6b844` |
| ffnvcodec | https://github.com/FFmpeg/nv-codec-headers | `n13.1.15.0-4-gf205307` |
| freetype | https://gitlab.freedesktop.org/freetype/freetype | `VER-2-15-0-30-gdbb00e52` |
| fribidi | https://github.com/fribidi/fribidi | `v1.0.18` |
| game-music-emu | https://github.com/libgme/game-music-emu | `0.6.3-250-g8238afd` |
| gsm | https://www.quut.com/gsm/ | `1.0.24-1` |
| harfbuzz | https://github.com/harfbuzz/harfbuzz | `15.1.0-143-g7621b1cf` |
| lame | https://svn.code.sf.net/p/lame/svn/trunk/lame | `4.0-1` |
| libass | https://github.com/libass/libass | `0.17.5-25-g21b5a54` |
| libssh | https://gitlab.com/libssh/libssh-mirror | `0.12.2-1` |
| libvo-amrwbenc | https://github.com/mstorsjo/vo-amrwbenc | `v0.1.3-7-g884dd24` |
| libvpl | https://github.com/intel/libvpl | `v2.17.0-2-g412c5cf` |
| libwebp | https://chromium.googlesource.com/webm/libwebp | `v1.6.0-398-g7c382bd` |
| openal-soft | https://github.com/kcat/openal-soft | `255a0e2785` |
| opencore-amr | https://git.code.sf.net/p/opencore-amr/code | `0.1.6-1` |
| openjpeg2 | https://github.com/uclouvain/openjpeg | `2.5.4-2` |
| openmpt | https://github.com/OpenMPT/openmpt | `libopenmpt-0.2.6774-beta20-11233-g8ec17a9c` |
| opus | https://github.com/xiph/opus | `v1.6.1-101-g0145a624` |
| rubberband | https://github.com/breakfastquay/rubberband | `v4.0.0-2-ge4296ac` |
| SDL | https://github.com/libsdl-org/SDL | `release-3.4.0-1837-gfda4ece27` |
| speex | https://github.com/xiph/speex | `Speex-1.2.1-58-g09b569d` |
| srt | https://github.com/Haivision/srt | `v1.5.7-25-g80e0bc4` |
| theora | https://github.com/xiph/theora | `v1.2.0alpha1-224-g28fd5ec` |
| vaapi (libva) | https://github.com/intel/libva | `2.11.0.pre1-281-gf052e984` |
| vapoursynth | https://github.com/vapoursynth/vapoursynth | `R82-2-gdfe97e09` |
| vidstab | https://github.com/georgmartius/vid.stab | `v1.1.0-291-ge2445c4` |
| vmaf | https://github.com/Netflix/vmaf | `v3.2.1-71-ga6ed0f1` |
| vorbis | https://github.com/xiph/vorbis | `v1.3.7-37-g1b75110b` |
| vpx | https://chromium.googlesource.com/webm/libvpx | `v1.17.0-100-ge019cffb8` |
| x264 | https://code.videolan.org/videolan/x264 | `0.165.3223` |
| x265 | https://github.com/Multicorewareinc/x265 | `4.3-107-g0aa41217` |
| xvidcore | https://svn.xvid.org/trunk/xvidcore | `1.3.7-5` |
| zeromq | https://github.com/zeromq/libzmq | `4.3.5-5` |
| zimg | https://github.com/sekrit-twc/zimg | `release-3.0.6-253-g67e0603` |

The list has eight more without their versions. They are packages of MSYS2 too. Five say their version inside
`ffmpeg.exe`. zlib 1.3.2 was replaced on 7 November 2026, so the other three are the last ones before that day:

| Library | Package | How it is known |
| --- | --- | --- |
| bzip2 | `mingw-w64-bzip2-1.0.8-4` | 1.0.8, in the program |
| fontconfig | `mingw-w64-fontconfig-2.18.3-1` | By its date |
| GMP | `mingw-w64-gmp-6.3.0-2` | 6.3.0, in the program |
| GnuTLS | `mingw-w64-gnutls-3.8.13-3` | 3.8.13, in the program |
| libiconv | `mingw-w64-libiconv-1.19-1` or `1.19.1-1`, of 5 November | By its date |
| libxml2 | `mingw-w64-libxml2-2.15.4-3` | By its date |
| xz | `mingw-w64-xz-5.8.4-1` | 5.8.4, in the program |
| zlib | `mingw-w64-zlib-1.3.2-3` | 1.3.2, in the program |

These are inside too, although the list does not name them. They were found by the texts in `ffmpeg.exe`, and the others
need them. They are taken to be packages of MSYS2. Those whose version is not in the program are the last ones before
7 November 2026:

| Library | Source code | Version | How it is known |
| --- | --- | --- | --- |
| brotli | https://github.com/google/brotli | `1.2.1` | By its date |
| expat | https://github.com/libexpat/libexpat | `2.10.0` | In the program |
| GCC runtime | https://gcc.gnu.org/git/gcc.git | `16.2.0` | In the program, with others before it for some of the libraries |
| libidn2 | https://gitlab.com/libidn/libidn2 | `2.3.8` | In the program |
| libpng | https://github.com/pnggroup/libpng | `1.6.59` | By its date |
| libpsl | https://github.com/rockdaboot/libpsl | `0.21.5` | In the program |
| libsodium | https://github.com/jedisct1/libsodium | `1.0.22` | In the program |
| libtasn1 | https://gitlab.com/gnutls/libtasn1 | `4.21.0` | In the program |
| libunibreak | https://github.com/adah1972/libunibreak | `5.1` | In the program |
| mingw-w64 | https://github.com/mingw-w64/mingw-w64 | `14.0.0.r98.g19f5121a2` | By its date |
| mpg123 | https://www.mpg123.de/download.shtml | `1.33.7` | In the program |
| nettle | https://git.lysator.liu.se/nettle/nettle | `4.0` | By its date |
| nghttp2 | https://github.com/nghttp2/nghttp2 | `1.71.0` | In the program |
| OpenSSL | https://github.com/openssl/openssl | `3.6.5` | In the program. One of the libraries also names 3.6.3 |
| pixman | https://gitlab.freedesktop.org/pixman/pixman | `0.44.2` | In the program |
| zlib-ng | https://github.com/zlib-ng/zlib-ng | `2.3.90 devel` | In the program |
| zstd | https://github.com/facebook/zstd | `1.5.7` | In the program |

## Known security notices of FFmpeg

Looked up on 29 December 2026 in https://cveawg.mitre.org and https://nvd.nist.gov. FFmpeg 9.1 was its newest version, so no
version fixes these yet. The FFmpeg inside `libmpv-2.dll` is not a published version, and is taken to have them too.

| Notice | Where | In Leview |
| --- | --- | --- |
| CVE-2026-151018 to 151045, except 151033 | Filters: tremolo, drawgraph, v360, ladspa, flanger, vibrato, stereo3d, mcompand, drawvg, vaguedenoiser, showfreqs, headphone, drawtext, qrencode, aecho, showvolume, removelogo, waveform, smartblur, removegrain, swapuv, dctdnoiz, histogram, movie | Not reached |
| CVE-2026-151033 | The hflip filter, with a Bayer picture 1 pixel wide | Not reached: FFmpeg adds it to turn a video, but Leview also crops those of an odd width, and FFmpeg refused one of 1 pixel before turning it. It was tried with other colours than those of Bayer |
| CVE-2026-150003 | libswscale, when it changes the primary colours of a video | Not reached: Leview does not ask for it. Files with such colours were saved, drawn and copied without a failure, in both |
| CVE-2026-150646 | libswscale, with parameters for its scaler | Not reached: Leview gives none |
| CVE-2026-155675 | The setts bitstream filter | Not reached: Leview does not name it |
| CVE-2026-137076 | Decoders keep pictures of before after a jump | Reached, without the harm that it describes, which needs a decoder that is shared between users. A damaged video could show parts of its own pictures |
| CVE-2026-135733, 156392 to 156418, 161862 to 161866 | Other filters | Not reached |

Not reached means that Leview does not name the filter, and that FFmpeg and mpv do not add it by themselves. Leview only names
crop, atrim and asetpts. FFmpeg adds crop, transpose, hflip, vflip, rotate, scale and those of formats. With the options that
Leview gives it, mpv only adds rotate, for a video that is turned by an angle that is not a multiple of 90. This was read in
their source code. It says nothing of faults that nobody has published.
