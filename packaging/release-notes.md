The same tool, rewritten in Rust: one program, for Windows and - new - Linux.

## Download

- **Windows:** `sc-watch-0.4.0-windows-x86_64.zip`. Unpack it anywhere and
  double-click **sc-watch.exe**.
- **Linux** (KDE Plasma and other desktops, Bazzite included):
  `sc-watch-0.4.0-linux-x86_64.tar.gz`. Unpack it in your home folder and
  double-click **sc-watch**, or run `./sc-watch` in a terminal.

No Python, no installer, no administrator prompt. Everything it saves stays
in `data` beside the programs; delete `portable.txt` to keep it in your
user profile instead. The build is not code-signed: Windows may warn about
an unrecognised publisher - choose *More info*, then *Run anyway*.

## Upgrading from 0.3.0 (or earlier)

0.4.0 reads the same data as 0.3.0. Close the old sc-watch, unpack the new
one, and copy your old folder's `data` folder into it - your database,
reports, lists, settings and audits come with it. From 0.1.x, your data is
in `%LOCALAPPDATA%\sc-watch`: copy what is in there into `data`.

## What is new

- **One program.** `sc-watch` runs the watcher and its page together.
  Saving a setting the watcher reads restarts it by itself.
- **Linux.** Screen capture through the desktop's screen sharing on Wayland
  (KDE asks once which screen; *Settings > Maintenance > Share a different
  screen* asks again) or X11; joysticks as they are, keyboard keys after a
  one-time setup from *Settings > Maintenance*; speech through
  speech-dispatcher; the mining overlay on KDE Plasma, Sway and Hyprland.
  HDR on KDE needs nothing: KDE converts the screen itself.
- **IRIS 2.2.0's name reader** by default - two small networks, one that
  finds each name plate and its rows, one that reads a whole row. The
  0.3.0 reader is a setting away (*Settings > IRIS reader*), and the legacy
  OCR reader remains for Star Citizen's own HDR option.
- **IRIS 2.3.0's mining reader** for the mining overlay: the signal found
  and read by two networks, and the label kept under it as your head turns.
- **Short reads completed.** A name read short - the first letters only -
  becomes the whole name when a read confirmed that name in the last five
  minutes, unless the short name is somebody's own (on your lists, or an
  account RSI confirmed). *Settings > Name reads*; 0 turns it off.
- **The chat key works with the always-on trigger** too.

## Changed or gone

- The `iris+ocr` reader setting reads as `iris`: OCR no longer stands in
  for a plate IRIS refused.
- The Python version's command-line tools (`reputation.py`, `settings.py`,
  `housekeeping.py` and the rest) and `--check-resolution` are gone; the
  page does their jobs.

## Unchanged

sc-watch reads your screen and nothing of the game's: it never opens or
inspects the game's process (the mining overlay only reads the game's
settings file, for its field of view), and nothing is hooked or swallowed -
the game gets every key press. Your database stays on your PC; a lookup
sends only the handle being looked up.

## Credits

Name and mining readers from [IRIS](https://github.com/Niteb1rd/IRIS) by
Niteb1rd (GPL-3.0, as sc-watch is); OCR models from
[PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) (Apache-2.0). Every
component is listed in `licenses/third-party.html` in the download.
