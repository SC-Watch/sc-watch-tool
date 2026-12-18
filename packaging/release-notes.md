A small update to 0.4.0, mostly for Linux.

## Download

- **Windows:** `sc-watch-0.4.1-windows-x86_64.zip`. Unpack it anywhere and
  double-click **sc-watch.exe**.
- **Linux** (KDE Plasma and other desktops, Bazzite included):
  `sc-watch-0.4.1-linux-x86_64.tar.gz`. Unpack it in your home folder and
  double-click **sc-watch**, or run `./sc-watch` in a terminal.

No Python, no installer, no administrator prompt. Everything it saves stays
in `data` beside the programs; delete `portable.txt` to keep it in your
user profile instead. The build is not code-signed: Windows may warn about
an unrecognised publisher - choose *More info*, then *Run anyway*.

## What is new

- **Linux: runs on more systems.** 0.4.0's Linux programs were built on a
  newer system than intended and needed glibc 2.43 (Ubuntu 26.04, Fedora 44
  and newer); on older ones, such as Ubuntu 24.04 or SteamOS, they did not
  start ("GLIBC_2.43 not found"). 0.4.1 needs glibc 2.39 or newer.
- **A module of SC All-In-One.** [SC All-In-One](https://github.com/SC-Watch/SC-All-In-One-Tool)
  can install, update, start and stop sc-watch from its own window. For
  that, sc-watch now
  - stops cleanly, as on Ctrl+C, when the file named in `SCW_STOP_FILE`
    appears: Windows has no Ctrl+C to send to a program without a console;
  - no longer waits for Enter after an error when there is no terminal to
    press it in.

Nothing else changed: 0.4.1 reads and writes the same data as 0.4.0. What
0.4.0 brought is in [its notes](https://github.com/SC-Watch/sc-watch-tool/releases/tag/v0.4.0).

## Upgrading

From 0.4.0: close sc-watch and unpack 0.4.1 into a new folder, then copy the
old folder's `data` folder into it (or unpack it over the old folder: `data`
is not in the download, so yours is kept).

From 0.3.0 or earlier: as for 0.4.0 - see its notes.
