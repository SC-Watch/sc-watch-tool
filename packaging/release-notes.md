"Can I break it" on SC Watch MFD now fills itself in from sc-watch's own mining
overlay, and the rocks of Nyx I have names.

## Download

- **Windows:** `sc-watch-0.7.0-windows-x86_64.zip`. Unpack it anywhere and
  double-click **sc-watch.exe**.
- **Linux** (KDE Plasma and other desktops, Bazzite included):
  `sc-watch-0.7.0-linux-x86_64.tar.gz`. Unpack it in your home folder and
  double-click **sc-watch**, or run `./sc-watch` in a terminal. It needs
  glibc 2.39 or newer.

No Python, no installer, no administrator prompt. Everything it saves stays
in `data` beside the programs; delete `portable.txt` to keep it in your
user profile instead. The build is not code-signed: Windows may warn about
an unrecognised publisher - choose *More info*, then *Run anyway*.

## What is new

- **The rock's values for SC Watch MFD.** With the mining overlay on and
  [SC Watch MFD](https://github.com/SC-Watch/sc-watch-mfd) 0.10.0 or later
  running, sc-watch reads the mining HUD's results panel: the rock's name,
  mass, resistance and instability, and the game's own word for how hard it is.
  In ships with one laser it also reads the laser and its modules. The MFD's
  MINING page then says whether your laser breaks the rock. Nothing to type,
  nothing to set.
  - It is only read while the MFD runs and you sit in a mining ship. Without
    the MFD, the mining overlay does what it always did.
  - It was tried with the HUDs of the Golem and the MOLE, in the pilot's seat
    and in a turret. Other ships may draw theirs differently. If yours isn't
    read, a full-size screenshot of the panel in
    [Issues](https://github.com/SC-Watch/sc-watch-tool/issues) helps.
  - With the always-on reading, a read of a player's name goes first, so in a
    busy place the values can take a little longer.
  - Nothing is sent anywhere: it goes into the same small file on your computer
    as the scan number.
- **The rocks of Nyx I.** They are new in Star Citizen 5.0 and show about half
  the usual signal: gold is 1,782 there and 3,585 anywhere else. All 14 have
  names now. Two of them can show what one rock shows elsewhere; the label then
  says both, as in **Copper 1x / 2x**.
  - `mining.txt` in the data folder gets them by itself, unless you edited it.
    Then the console says so: delete the file to get the new table.

[SC-Watch Mining Overlay](https://github.com/SC-Watch/SC-Watch-Mining-Overlay)
0.4.0 does the same, for whoever wants the mining overlay without the rest of
sc-watch.

These are all the changes since 0.6.2. For what came before, see
[its notes](https://github.com/SC-Watch/sc-watch-tool/releases/tag/v0.6.2).

## Upgrading

From 0.4.0 or later: close sc-watch and unpack 0.7.0 into a new folder, then
copy the old folder's `data` folder into it (or unpack it over the old
folder: `data` is not in the download, so yours is kept).

From 0.3.0 or earlier: as for 0.4.0 - see
[its notes](https://github.com/SC-Watch/sc-watch-tool/releases/tag/v0.4.0).
