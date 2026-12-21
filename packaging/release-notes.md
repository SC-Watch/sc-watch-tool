The mining overlay reads with IRIS 2.4's new networks.

## Download

- **Windows:** `sc-watch-0.5.0-windows-x86_64.zip`. Unpack it anywhere and
  double-click **sc-watch.exe**.
- **Linux** (KDE Plasma and other desktops, Bazzite included):
  `sc-watch-0.5.0-linux-x86_64.tar.gz`. Unpack it in your home folder and
  double-click **sc-watch**, or run `./sc-watch` in a terminal. It needs
  glibc 2.39 or newer.

No Python, no installer, no administrator prompt. Everything it saves stays
in `data` beside the programs; delete `portable.txt` to keep it in your
user profile instead. The build is not code-signed: Windows may warn about
an unrecognised publisher - choose *More info*, then *Run anyway*.

## What is new

- **IRIS 2.4's mining reader.** The mining overlay (off until you turn it
  on, under Settings) reads the scanner with the two networks
  [IRIS](https://github.com/Niteb1rd/IRIS) 2.4.0 ships: one finds each
  signal's map pin and where its number ends, one reads the number,
  straightened where the HUD tilts. On recorded frames of the game it reads
  exactly what IRIS's own program reads.
- **A steadier label.** While the number is lost for a moment, the label
  stays where it was instead of chasing a wrong box.
- **Mining CPU use** replaces *Mining reads a second*: `normal` follows a
  signal up to 40 times a second and reads its number up to 20 times, `high`
  60 and 30, `ultra` 90 and 40 - IRIS's own steps.
- **A wider search area**, 440 pixels instead of 300, as IRIS's. If your
  settings still have the old default they get the new one; a width you
  chose yourself is kept.

Reading player names is unchanged, as it is in IRIS 2.4.

## Upgrading

From 0.4.0 or 0.4.1: close sc-watch and unpack 0.5.0 into a new folder, then
copy the old folder's `data` folder into it (or unpack it over the old
folder: `data` is not in the download, so yours is kept).

From 0.3.0 or earlier: as for 0.4.0 - see
[its notes](https://github.com/SC-Watch/sc-watch-tool/releases/tag/v0.4.0).
