A key that starts and stops the always-on reading, a quick way to empty the
audit queue, and fewer settings.

## Download

- **Windows:** `sc-watch-0.6.1-windows-x86_64.zip`. Unpack it anywhere and
  double-click **sc-watch.exe**.
- **Linux** (KDE Plasma and other desktops, Bazzite included):
  `sc-watch-0.6.1-linux-x86_64.tar.gz`. Unpack it in your home folder and
  double-click **sc-watch**, or run `./sc-watch` in a terminal. It needs
  glibc 2.39 or newer.

No Python, no installer, no administrator prompt. Everything it saves stays
in `data` beside the programs; delete `portable.txt` to keep it in your
user profile instead. The build is not code-signed: Windows may warn about
an unrecognised publisher - choose *More info*, then *Run anyway*.

## What is new

- **A key for the always-on reading.** Set **Settings → Capture → Always-on
  key** (it is `off` until you do; a joystick button works too). Each press
  starts or stops the reading while you play: sc-watch says "tracking on" or
  "tracking off", and the page's header shows which it is. **Trigger** says
  which of the two it starts with.
- **The mining overlay's key** (**Settings → Mining overlay**) is caught the
  same way now: a quick tap counts even while sc-watch is busy with a frame.
- **Clearing the audit queue.** In the *to audit* view: **select** on a tile
  and **clear selected**, or **clear all**, which asks for a second click,
  because the saved pictures go with the reads. The players' records stay as
  they were.
- **The OCR reader's settings have a tab of their own**, **Settings → OCR
  reader**, which is there only while **Name reader** is `ocr`. Reading the
  chat uses OCR too, needs none of them, and works with either name reader.
  **OpenCV threads**, which did nothing any more, is gone from the page.
  Settings you saved are kept.

**One thing works differently:** with the IRIS reader, the default, the focused
key (`9`) and the wide + centre key are no longer listened to. With IRIS they
only did a normal read: press the read key (`0`) for that. With the OCR reader
they work as before.

These are all the changes since 0.5.1. For what came before, see
[its notes](https://github.com/SC-Watch/sc-watch-tool/releases/tag/v0.5.1).

## Upgrading

From 0.4.0 or later: close sc-watch and unpack 0.6.1 into a new folder, then
copy the old folder's `data` folder into it (or unpack it over the old
folder: `data` is not in the download, so yours is kept).

From 0.3.0 or earlier: as for 0.4.0 - see
[its notes](https://github.com/SC-Watch/sc-watch-tool/releases/tag/v0.4.0).
