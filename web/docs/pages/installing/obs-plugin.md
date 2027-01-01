# installing the obs plugin

> the obs plugin version does **not** include all features, will **not** receive automatic update checks, and is only intended for **single pc setups** (obs and the game running on the same peesee)

## windows

1. download the [latest windows plugin](https://github.com/girlglock/input-overlay/releases/latest/download/input-overlay-obs-plugin-windows.zip) and unzip it
2. merge the `obs-studio` folder into `C:\ProgramData\` *(the plugin ends up in `C:\ProgramData\obs-studio\plugins\input_overlay_obs_plugin\`)*

   if you installed an older version into `C:\Program Files\obs-studio\`, delete `obs-plugins\64bit\input_overlay_obs_plugin.dll` and `obs-plugins\64bit\input-overlay-fonts` from there, otherwise obs shows it as legacy
3. launch obs with admin
4. open **Tools -> Input Overlay Settings (GG)** to set up your input devices

   keyboard and mouse are picked up automatically on windows. pick your **Analog Keyboard** and **Gamepad** there if you use them
5. add a new source via **Add Source -> Input Overlay (GG)**, then configure it in its properties

## linux

> first set up the [needed perms and rules](#installing/linux-permissions)

1. download the [latest linux plugin](https://github.com/girlglock/input-overlay/releases/latest/download/input-overlay-obs-plugin-linux.zip) and unzip it
2. merge the `obs-studio` folder into `~/.local/share/` *(the plugin ends up in `~/.local/share/obs-studio/plugins/input_overlay_obs_plugin/`)*

   for the flatpak version of obs merge it into `~/.var/app/com.obsproject.Studio/data/` instead

   if you installed an older version into `~/.config/obs-studio/plugins/`, delete it from there, otherwise obs shows it as legacy
3. launch obs and open `Tools -> Input Overlay Settings (GG)` to set up your input devices

   pick your **Keyboard Device** and **Mouse Device** (and **Analog Keyboard** / **Gamepad** if you use them)

   some mice and keyboards might show up duplicate (nkro, wireless dongle, keyboard mouse button emulation for macros, mouse keyboard macros etc etc), you will just kinda have to try and error them
4. add a new source via `Add Source -> Input Overlay (GG)`, then configure it in its properties

next: [download from releases](https://github.com/girlglock/input-overlay/releases) · [configuring your overlay](#using/configuring)
