<div align="center">

# input-overlay

**Input overlay for OBS using RawInputBuffer with analog keyboard support**

[![releases](https://img.shields.io/github/v/release/girlglock/input-overlay?style=flat-square&color=c9a0dc&label=release)](https://github.com/girlglock/input-overlay/releases)
[![nightly](https://img.shields.io/badge/nightly-available-6a9fb5?style=flat-square)](https://nightly.link/girlglock/input-overlay/workflows/nightly/main)
[![license](https://img.shields.io/github/license/girlglock/input-overlay?style=flat-square&color=aaa)](./LICENSE)

</div>

> [!NOTE]
> hello, this project is pretty much just something i made for myself and a few friends. im going to try to fix bugs etc as best as i can but keep in mind that im not that skilled of a dev so expect updates to roll out slowly or eventually to stop due to lack of time
>
> you can read up more on how to create your very own HTML overlay that uses the desktop app [here](https://github.com/girlglock/input-overlay/wiki/Creating-your-own-Overlay)

---

## features

- **websocket connection with authentication** with support to stream your inputs to a secondary PC (e.g. a dedicated streaming PC)
- **hall effect keyboard support** via [Soup](https://github.com/calamity-inc/Soup)
  - if you want to PR/request a new device please do so on [Soup](https://github.com/calamity-inc/Soup) instead of this repo.
- **mouse movement tracking** via the RawInputBuffer windows api to keep track while tabbed into games
- **customizable layouts and labels** (labels support html `img src` tags, not officially though)
- **dual PC support** (e.g. gaming PC to dedicated streaming PC)

<table>
  <tr>
    <td><img src="https://files.catbox.moe/qzqhnc.avif" width="400"/></td>
    <td><img src="https://femboy.beauty/AvwAox.png" width="400"/></td>
    <td><img src="https://femboy.beauty/B2tyyA.png" width="400"/></td>
  </tr>
</table>

---

## setup

- [setup guide](https://overlay.girlglock.com/docs/)
  - [single pc: browser source](https://overlay.girlglock.com/docs/#single-pc/browser-source)
  - [single pc: obs plugin](https://overlay.girlglock.com/docs/#single-pc/obs-plugin)
  - [single pc: on-screen overlay](https://overlay.girlglock.com/docs/#single-pc/onscreen)
  - [dual pc: sending keys to another pc](https://overlay.girlglock.com/docs/#dual-pc/sending-keys)
- [building from source](https://overlay.girlglock.com/docs/#development/building)

---

The lowpoly steamhappy model used to make some of the asset images was made by my friend [addison](https://x.com/addifrags)