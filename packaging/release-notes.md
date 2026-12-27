The mining overlay tells SC Watch MFD the number it reads.

## Download

- **Windows:** `sc-watch-0.5.1-windows-x86_64.zip`. Unpack it anywhere and
  double-click **sc-watch.exe**.
- **Linux** (KDE Plasma and other desktops, Bazzite included):
  `sc-watch-0.5.1-linux-x86_64.tar.gz`. Unpack it in your home folder and
  double-click **sc-watch**, or run `./sc-watch` in a terminal. It needs
  glibc 2.39 or newer.

No Python, no installer, no administrator prompt. Everything it saves stays
in `data` beside the programs; delete `portable.txt` to keep it in your
user profile instead. The build is not code-signed: Windows may warn about
an unrecognised publisher - choose *More info*, then *Run anyway*.

## What is new

- **The scan number on another screen.** While the mining overlay runs (off
  until you turn it on, under Settings),
  [SC Watch MFD](https://github.com/SC-Watch/sc-watch-mfd) 0.7.0 or later gets
  the number it reads, and its MINING page shows what is in the rock, where
  such rocks are and whether your laser breaks it. sc-watch writes the number
  to a small file on your computer, `sc-watch/scan.json` in your session's own
  folder (`$XDG_RUNTIME_DIR` on Linux, the temporary folder on Windows).
  Nothing is sent anywhere, and there is nothing to set.

Everything else is as in 0.5.0: see
[its notes](https://github.com/SC-Watch/sc-watch-tool/releases/tag/v0.5.0).

## Upgrading

From 0.4.0 or later: close sc-watch and unpack 0.5.1 into a new folder, then
copy the old folder's `data` folder into it (or unpack it over the old
folder: `data` is not in the download, so yours is kept).

From 0.3.0 or earlier: as for 0.4.0 - see
[its notes](https://github.com/SC-Watch/sc-watch-tool/releases/tag/v0.4.0).
