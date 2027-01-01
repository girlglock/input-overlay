# installing the standalone app

## windows

1. download the [latest windows build](https://github.com/girlglock/input-overlay/releases/latest/download/input-overlay-ws-windows.zip)
2. unzip and run `input-overlay-ws.exe`
3. right-click the tray icon for settings

> you might need to run the standalone app as admin when tabbed into apps that run with admin elevations themselves
>
> the "start with windows" checkbox will automatically start the standalone app with admin rights on the next boot

## linux

> first set up the [needed perms and rules](#installing/linux-permissions)

download the [latest linux AppImage](https://github.com/girlglock/input-overlay/releases/latest/download/input-overlay-ws.AppImage) and drop it into your package manager 
_(or `chmod +x input-overlay-ws.AppImage` it)_

1. the dependencies are Wayland or X11 and FUSE. the tray icon uses StatusNotifierItem, so with GNOME you will need the AppIndicator extension to see it.. (any other issues on GNOME are because GNOME knows best) on DEs without any tray support, run `./input-overlay-ws.AppImage --notray`
2. run `./input-overlay-ws.AppImage`
3. right-click the tray icon and open settings -> devices to pick your keyboard and mouse evdev devices

   some mice and keyboards might show up duplicate (nkro, wireless dongle, keyboard mouse button emulation for macros, mouse keyboard macros etc etc), you will just kinda have to try and error them

## nightly builds

| platform | download |
|----------|----------|
| windows | [nightly windows build](https://nightly.link/girlglock/input-overlay/workflows/nightly/main/input-overlay-ws-windows.zip) |
| linux | [nightly linux build](https://nightly.link/girlglock/input-overlay/workflows/nightly/main/input-overlay-ws-linux.zip) |

next: [download from releases](https://github.com/girlglock/input-overlay/releases) · [configuring your overlay](#using/configuring)
