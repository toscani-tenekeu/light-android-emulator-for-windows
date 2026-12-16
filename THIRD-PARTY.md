# Third-party software in the .exe

The single .exe carries these, unchanged unless noted. Their license texts are inside the unpacked runtime (`runtime\<id>\qemu\licenses`, `runtime\<id>\SOURCES.txt`).

| Part | License | Source |
| --- | --- | --- |
| QEMU 11 for Windows with its DLLs (from the `quicksand-qemu` 0.5.9 wheel on PyPI) | GPL-2.0 (QEMU), various for the DLLs | https://gitlab.com/qemu-project/qemu, https://pypi.org/project/quicksand-qemu/ |
| SeaBIOS VGA BIOS (`vgabios-stdvga.bin`) | LGPL-3.0 | https://www.seabios.org |
| QEMU `kvmvapic.bin` | GPL-2.0 | https://gitlab.com/qemu-project/qemu |
| Android-x86 9.0-r2 x86_64 | Apache-2.0, kernel GPL-2.0 | https://www.android-x86.org/source.html |
| Microsoft WebView2 loader (`WebView2Loader.dll`) | Microsoft WebView2 SDK license | https://www.nuget.org/packages/Microsoft.Web.WebView2 |

Change to Android-x86: `initrd.img` gets one extra script, `tools/initrd/5-lae`, which turns on ADB over TCP for the app. Everything else is as published.

The exact downloads and their SHA-256 are pinned in `tools/runtime.env`. To get the corresponding source for GPL parts, use the links above; ask in the repository's issues if a link stops working.
