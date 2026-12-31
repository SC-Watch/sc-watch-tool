The name you pick in the audit window stays put, the chat key no longer misses
a quick press, and less junk gets in among the names.

## Download

- **Windows:** `sc-watch-0.6.2-windows-x86_64.zip`. Unpack it anywhere and
  double-click **sc-watch.exe**.
- **Linux** (KDE Plasma and other desktops, Bazzite included):
  `sc-watch-0.6.2-linux-x86_64.tar.gz`. Unpack it in your home folder and
  double-click **sc-watch**, or run `./sc-watch` in a terminal. It needs
  glibc 2.39 or newer.

No Python, no installer, no administrator prompt. Everything it saves stays
in `data` beside the programs; delete `portable.txt` to keep it in your
user profile instead. The build is not code-signed: Windows may warn about
an unrecognised publisher - choose *More info*, then *Run anyway*.

## What is new

- **A picked name stays in the audit box.** The window is drawn again whenever
  new reads come in, and that emptied the box before you could press
  **confirm**. What you picked or typed now stays. A click on **confirm** that
  new reads interrupted was lost as well; it counts now.
- **The chat key no longer misses a quick press.** With the always-on trigger
  it was only looked at between reads, and each new contact's read takes a
  second, so in a busy place a tap was missed more often than not. It is
  listened to all the time now; a press during a read reads the chat right
  after it.
- **A joystick key whose stick is not there is told.** A stick's number
  (`joy3`) can change when one is plugged in or out, or after a restart of the
  computer. The console says when a key's stick is missing, and the session
  log names every stick with its number. **detect** in Settings binds the key
  anew.
- **Less junk among the names.** The rules were tuned on the logs of twelve
  real sessions, 37,731 reads. Run over those logs again, they raise half the
  audits, 176 instead of 352, and every name that was read well is still there:
  - Serials of abandoned ships that lost a letter, or have a strange sign
    before them, are no longer taken for players.
  - Neither is a label that a single frame read in part, like `WRECKA` or
    `ORIGI`. A player really called that is read alike by two frames, and
    stays.
  - `_STARWEAVER` or `TARWEAVER`, read by a single frame, is `STARWEAVER` when
    that name was read well three times this session.
  - A name cut short just before the whole name was read becomes a sighting of
    the whole name, instead of a contact of its own with an audit.
- **Your own lists win.** A handle you reported, or that is on a watchlist or
  a flagged org's roster, counts as a player whatever it looks like.
- **The session log says what was taken for what** (`label`, `completed`,
  `completed_later`), so a mistake can be found and put right.

What is already in your audit queue stays there: **clear selected** and
**clear all** empty it.

These are all the changes since 0.6.1. For what came before, see
[its notes](https://github.com/SC-Watch/sc-watch-tool/releases/tag/v0.6.1).

## Upgrading

From 0.4.0 or later: close sc-watch and unpack 0.6.2 into a new folder, then
copy the old folder's `data` folder into it (or unpack it over the old
folder: `data` is not in the download, so yours is kept).

From 0.3.0 or earlier: as for 0.4.0 - see
[its notes](https://github.com/SC-Watch/sc-watch-tool/releases/tag/v0.4.0).
