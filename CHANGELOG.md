# Changelog

## [0.4.0]

Download `LightAndroidEmulator_0.4.0_x64_Setup.exe` (installer) or
`LightAndroidEmulator_0.4.0_x64_Portable.zip`.

- Fixed: "Open Windows Features" failed with "The requested operation requires elevation (os error
  740)". Windows now asks for admin rights for that step only.
- Settings now says exactly why hardware speed-up is off: virtualization off in the BIOS, the
  Windows Hypervisor Platform feature off, the Windows hypervisor not running, or QEMU's own error.
  Task Manager's "Virtualization: Enabled" covers the BIOS setting only.
- New settings icon (sliders), so it no longer looks like a brightness control.
- Dark and light themes, in Settings.

## [0.3.0]

Download `LightAndroidEmulator_0.3.0_x64_Setup.exe` (installer) or
`LightAndroidEmulator_0.3.0_x64_Portable.zip`.

- Fixed: on Windows Android stopped at launch with "failed to find romfile vgabios-virtio.bin".
  The missing file is now included, and every build checks that QEMU starts on Windows with only
  the files in the package.
- New, simpler icon that stands out on the taskbar and the desktop.
- Drag APK files onto the window to install them. Files dropped while Android is still starting
  install as soon as it is ready.
- The screen sits in a phone frame, with Back, Home and Recent apps in a bar under it.
- The side menu is now on the left and hides itself: move the mouse to the left edge and it slides
  out, move away and it folds back. The pin button at its bottom locks it open.

## [0.2.1]

Download `LightAndroidEmulator_0.2.1_x64_Setup.exe` (installer) or
`LightAndroidEmulator_0.2.1_x64_Portable.zip`.

- Fixed: on Windows the window showed "localhost refused to connect" instead of the app. The
  release build now carries its own interface.

## [0.2.0]

Download `LightAndroidEmulator_0.2.0_x64_Setup.exe` (installer) or
`LightAndroidEmulator_0.2.0_x64_Portable.zip` (unzip and run `LightAndroidEmulator.exe`; keeps
its data next to it). The first start unpacks Android, about 1.1 GB.

- The Setup is now a real installer: installs for your user without admin rights, adds desktop and
  Start menu shortcuts, and an uninstaller in Settings > Apps. Uninstalling asks before deleting the
  apps and files inside the emulator.

## [0.1.0]

First version. Download `LightAndroidEmulator_0.1.0_x64_Setup.exe` (single file) or
`LightAndroidEmulator_0.1.0_x64_Portable.zip` (unzip and run `LightAndroidEmulator.exe`; keeps
its data next to it). The first start unpacks Android, about 1.1 GB.

- One .exe with the app, QEMU and Android 9 (Android-x86) inside.
- Android screen in the window, with mouse as touch, keyboard and scroll.
- Side controls: power, back, home, recent apps, volume, rotate, screenshot.
- Install APK files by drag and drop or a file picker; list, open and uninstall apps.
- Phone or tablet screen, memory, cores, hardware speed-up (WHPX) or software only.
- Erase Android.
- Portable version.
