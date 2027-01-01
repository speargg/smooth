# Third-party notices
## WLMouse battery protocol

WinUtil's WLMouse 2.4 GHz battery provider was adapted from the MIT-licensed
**mouse-battery-tray** project:

- Project: https://github.com/incconutwo/mouse-battery-tray
- Copyright (c) 2026 incconu_two
- License: MIT

## SteelSeries Arctis GameBuds protocol

WinUtil's GameBuds battery provider uses protocol information and an
independent Rust implementation based on the MIT-licensed **goarctis** project:

- Project: https://github.com/jyablonski/goarctis
- Copyright (c) 2025 jyablonski
- License: MIT

Both MIT licenses permit use, modification and redistribution provided their
copyright and permission notices are retained. Their full MIT permission text
is the same standard MIT grant reproduced above for SlimTB.


## Keychron M5 8K battery protocol

WinUtil's Keychron M5 8K provider uses protocol information and an independent
Rust implementation based on the MIT-licensed **InputScout** project:

- Project: https://github.com/SPDG/inputscout
- Copyright (c) 2026 SPDG contributors
- License: MIT

The standard MIT permission text reproduced above applies to InputScout as well.

## ATK / VXE / VGN HID protocol research

WinUtil's ATK/VXE/VGN providers are independent Rust implementations of public
HID protocol facts (report IDs, command bytes, offsets and VID/PID tables)
corroborated by these community projects:

- https://github.com/Fan4Metal/ATK_tray
- https://github.com/Fan4Metal/mouse_tray
- https://github.com/cyberphantom52/libatk-rs

No GPL or unlicensed source code from those projects is incorporated into
WinUtil. They are referenced only as public protocol/research sources.


## Additional Keychron mouse protocol probe

WinUtil's generic Keychron NAPE/B3 battery probe was independently ported from
the MIT-licensed **UMD Battery Tray** subproject:

- Project: https://github.com/skullboypl/universal-mouse-drivers/tree/main/tray-battery
- Copyright (c) 2026 Artur Spychalski
- License: MIT

Only the MIT-licensed tray-battery protocol implementation is referenced here;
the parent repository's separately licensed code is not incorporated.

## LightsOut RAM backend / PawnIO

LightsOut embeds the official signed `SmbusPIIX4.bin` PawnIO module used to
perform the fixed AMD SMBus transactions required by this machine's DDR5
lighting controllers. WinUtil does not bundle MSI Portal X, MSI NTIOLib,
PawnIO's kernel driver, or `PawnIOLib.dll`.

RAM control talks directly to an already-installed official PawnIO driver using
its documented device IO control interface. This keeps WinUtil independent from
`PawnIOLib.dll` and follows PawnIO's licensing exception for independent modules
that communicate with PawnIO solely through the device IO control interface.

- Module project: https://github.com/namazso/PawnIO.Modules
- PawnIO project: https://github.com/namazso/PawnIO
- Module license: LGPL-2.1-or-later
- Embedded binary mirror pinned from OpenRGB commit `0f8f2dccc46576f0a9dac6b70adcbf49901c6b73`
- File `third_party/pawnio/SmbusPIIX4.bin` (SHA-256 `91f9b4b1c39e3d399ce48477a89d8f6bd3e58a2241064a4daec3a1513dff56e5`)

The WinUtil implementation is independent code based on the public PawnIO
IOCTL contract and hardware-protocol observations. No GPL OpenRGB source code
is incorporated.

## Tabler Icons — Screenshot overlay

The Screenshot overlay uses the user-selected outline path data from **Tabler Icons**
(pencil, edit-circle, stroke-straight, circle, arrow-narrow-up, text-recognition,
copy, device-floppy and cloud). The paths are rendered with native Windows
GDI+; no icon font or external SVG runtime is bundled.

- Project: https://github.com/tabler/tabler-icons
- Copyright (c) 2020-2026 Paweł Kuna
- License: MIT

The standard MIT permission grant and warranty disclaimer reproduced above
apply. This notice and the license are included in the installer and ZIP.

## NVIDIA NVAPI SDK headers

WinUtil vendors the official NVIDIA NVAPI C/C++ SDK header files in
`third_party/nvapi/` as ABI references for the Rust Monitor module. They are
reference headers only. WinUtil does not bundle the NVIDIA driver or NVAPI DLL.

- Upstream: https://github.com/NVIDIA/nvapi
- Copyright (c) 2019-2026 NVIDIA CORPORATION & AFFILIATES
- License: MIT (permission and disclaimer text is retained in each upstream header)

The NVIDIA SDK is not modified by the Monitor implementation.

## ZIP archives

WinUtil uses the Rust zip crate (MIT, https://github.com/zip-rs/zip2) with flate2 and miniz_oxide. Cargo.lock records the exact versions.

## Microsoft Fluent UI System Icons

https://github.com/microsoft/fluentui-system-icons

MIT License

Copyright (c) 2020 Microsoft Corporation

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Rust Windows bindings

windows, windows-sys and windows-link from https://github.com/microsoft/windows-rs are distributed under the MIT license.

    MIT License

    Copyright (c) Microsoft Corporation.

    Permission is hereby granted, free of charge, to any person obtaining a copy
    of this software and associated documentation files (the "Software"), to deal
    in the Software without restriction, including without limitation the rights
    to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
    copies of the Software, and to permit persons to whom the Software is
    furnished to do so, subject to the following conditions:

    The above copyright notice and this permission notice shall be included in all
    copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
    IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
    FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
    AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
    LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
    OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
    SOFTWARE


## Quickshort annotation rendering, toolbar and icon sources

Adapted from https://github.com/2tsoftwareapp/quickshort at 7381ccbd643359f8d03d69647b2832f942ac7891.
WinUtil uses the adapted inline annotation renderer, toolbar, theme and icons. WinUtil handles window management, selection and export natively.

MIT License

Copyright (c) 2026 truongdq

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Lucide icons

ISC License

Copyright (c) 2026 Lucide Icons and Contributors

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

---

The following Lucide icons are derived from the Feather project:

airplay, alert-circle, alert-octagon, alert-triangle, aperture, arrow-down-circle, arrow-down-left, arrow-down-right, arrow-down, arrow-left-circle, arrow-left, arrow-right-circle, arrow-right, arrow-up-circle, arrow-up-left, arrow-up-right, arrow-up, at-sign, calendar, cast, check, chevron-down, chevron-left, chevron-right, chevron-up, chevrons-down, chevrons-left, chevrons-right, chevrons-up, circle, clipboard, clock, code, columns, command, compass, corner-down-left, corner-down-right, corner-left-down, corner-left-up, corner-right-down, corner-right-up, corner-up-left, corner-up-right, crosshair, database, divide-circle, divide-square, dollar-sign, download, external-link, feather, frown, hash, headphones, help-circle, info, italic, key, layout, life-buoy, link-2, link, loader, lock, log-in, log-out, maximize, meh, minimize, minimize-2, minus-circle, minus-square, minus, monitor, moon, more-horizontal, more-vertical, move, music, navigation-2, navigation, octagon, pause-circle, percent, plus-circle, plus-square, plus, power, radio, rss, search, server, share, shopping-bag, sidebar, smartphone, smile, square, table-2, tablet, target, terminal, trash-2, trash, triangle, tv, type, upload, x-circle, x-octagon, x-square, x, zoom-in, zoom-out

The MIT License (MIT) (for the icons listed above)

Copyright (c) 2013-present Cole Bemis

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Be Vietnam Pro

Copyright 2021 The Be Vietnam Pro Project Authors (https://github.com/bettergui/BeVietnamPro),

This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
http://scripts.sil.org/OFL


-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION & CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.

## Smooth Compose, Motion and Shapes

https://github.com/fursonek/smooth/tree/v0.5.0/crates

MIT License

Copyright (c) 2026 Smooth contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Video Shrink 1.1.2

https://github.com/KingMrock/video-shrink/tree/bcdc27b291690ace5270cbf6fd3e10a4c6a51823

MIT License

Copyright (c) 2026 KingMrock

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.


THIRD-PARTY SOFTWARE IN VIDEO SHRINK

WinUtil includes the Video Shrink Rust engine under the MIT license above.
See the repository Cargo.lock for dependencies and checksums.

1. FFmpeg and ffprobe

   Video Shrink uses local tools when available. The optional one-time download
   retrieves the following unmodified GPLv3+ builds directly from their publishers.
   The installer does not include these programs. User-installed builds may differ.

   Copyright (c) 2000-2026 the FFmpeg developers. https://ffmpeg.org
   Licence: GNU General Public License, version 3 or later. See https://www.gnu.org/licenses/gpl-3.0.txt and third_party/video-shrink/licenses/GPL-3.0.txt.

   All of these builds are configured with --enable-gpl and --enable-version3, which puts them under
   the GPL, not the LGPL. None uses --enable-nonfree. Video Shrink starts them as separate programs
   and does not link to them.

   The corresponding source is public. For each download, this is the exact program, the FFmpeg source
   it was built from, and the scripts that built it. The scripts name every library inside, with its
   version and where its source is.

   WINDOWS AND LINUX: FFmpeg n9.1-7-gb19b76de55
   Programs (Windows: the "shared" build, whose DLLs are part of FFmpeg)
     https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/ffmpeg-n9.1-7-gb19b76de55-win64-gpl-shared-9.1.zip
       SHA-256 65b78c3dd8e2885e1ac98f8ff39ae04fde4d88e9373fe30f24b87a4644ff3df4
     https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/ffmpeg-n9.1-7-gb19b76de55-linux64-gpl-9.1.tar.xz
       SHA-256 1baa4ab43583a6c9882e7c7e61ed3bf16f8f09254c9a4265d616c30fe1fdf173
   Release page
     https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/tag/autobuild-2026-11-30-12-45
   FFmpeg source, commit b19b76de5528db185d0887a931957afbb16d3194
     https://github.com/FFmpeg/FFmpeg/archive/b19b76de5528db185d0887a931957afbb16d3194.tar.gz
   Build scripts, commit c749f2e6531ef8ff4b83c5babe7af739d5243aa6 (libraries: scripts.d, patches: patches)
     https://github.com/FFmpeg-Builds/FFmpeg-Builds/tree/c749f2e6531ef8ff4b83c5babe7af739d5243aa6
     https://github.com/FFmpeg-Builds/FFmpeg-Builds/archive/c749f2e6531ef8ff4b83c5babe7af739d5243aa6.tar.gz
   Main libraries, at the commits those scripts fetch
     x264    0480cb05fa188d37ae87e8f4fd8f1aea3711f7ee   https://code.videolan.org/videolan/x264.git
     x265    217c4f9b88a06513afb7ea44d55b832d6618f80c   https://github.com/Multicorewareinc/x265.git
     libaom  aac27b8f291ed449fac576bcce0ad0ca189be851   https://aomedia.googlesource.com/aom
     libvpx  7e000a41a7727d5b9477dbbe5727431560d6a16c   https://chromium.googlesource.com/webm/libvpx
     Opus    f1afc4222aff7c5456d27581ec618ae64158fbe1   https://github.com/xiph/opus.git
     zimg    67e0603271c080e22c8429856dd4a8a56587e61e   https://github.com/sekrit-twc/zimg.git
     VMAF    cf677baaa039723876fff8c2677164f25102e684   https://github.com/Netflix/vmaf.git

   MACOS: FFmpeg 9.1, built by Martin Riedl
   Programs for Apple chips
     https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_9.1/ffmpeg.zip
       SHA-256 1f66e9a690a7f1c9e60b012379f8869c11818d1797f45b21dbb2f2564ba61ae1
     https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_9.1/ffprobe.zip
       SHA-256 6ef2df5f575042923a28537ab37adf936f28bf3e7b85de23a1447ed447ec1dbd
   Programs for Intel chips
     https://ffmpeg.martin-riedl.de/download/macos/amd64/1795212433_9.1/ffmpeg.zip
       SHA-256 35b3d82cccc2c1d644d49d15f5e57eb913a08ef68f798042c90eecec62c51f1e
     https://ffmpeg.martin-riedl.de/download/macos/amd64/1795212433_9.1/ffprobe.zip
       SHA-256 41ca7b7cba7992e33f1da3f1bf54db8ec103a4d387b1bfac3162062e8b1074ad
   Configuration and the version of every library
     https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_9.1/versions.txt
     https://ffmpeg.martin-riedl.de/download/macos/amd64/1795212433_9.1/versions.txt
   FFmpeg source
     https://ffmpeg.org/releases/ffmpeg-9.1.tar.bz2
   Build scripts (library versions: version, sources: script)
     https://git.martin-riedl.de/ffmpeg/build-script/commit/78d7b7d9ff77fe8442c727636c0386a8a23b6adf
     https://git.martin-riedl.de/ffmpeg/build-script/archive/78d7b7d9ff77fe8442c727636c0386a8a23b6adf.tar.gz
   Main libraries
     x264 0.165, x265 4.2, libaom 3.15.3, libvpx 1.17.0, Opus 1.6.1, zimg 3.0.6, VMAF 3.2.1
     Those scripts take x264 from its master branch, which was at this commit when the programs were built:
     https://code.videolan.org/videolan/x264/-/archive/0480cb05fa188d37ae87e8f4fd8f1aea3711f7ee/x264-0480cb05fa188d37ae87e8f4fd8f1aea3711f7ee.tar.gz

   Licences of the main libraries
     x264 and x265: GPL-2.0-or-later. libaom: BSD-2-Clause. SVT-AV1: BSD-3-Clause-Clear (see build scripts above for exact pinned revision). libvpx and Opus: BSD-3-Clause.
     zimg: WTFPL. VMAF: BSD-2-Clause-Patent.
   Run "ffmpeg -version" in the selected engine folder for the full configuration.

   If one of these links stops working, please say so at https://github.com/KingMrock/video-shrink/issues


H.264, H.265 and AAC may be covered by patents in some countries.

## Kit applications

Steam VDF parsing and account selection adapted from [Swap](https://github.com/matisseduffield/swap). Panel designs based on [Charge](https://github.com/matisseduffield/charge), [Mixer](https://github.com/matisseduffield/mixer) and Swap.

MIT License

Copyright (c) 2026 Matisse Duffield

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
