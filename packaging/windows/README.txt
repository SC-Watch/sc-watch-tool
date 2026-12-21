sc-watch @VERSION@ for Windows (commit @COMMIT@)
================================================

Nothing to install: this folder is the whole program. Unpack it anywhere
you like and run it from there - no Python, no installer, no administrator
prompt. The full guide is the README on the project's GitHub page.

WHAT IS HERE

  sc-watch.exe          the watcher AND the page, in one window. Start this one.
  sc-watch-watcher.exe  the watcher alone
  sc-watch-ui.exe       the page alone
  portable.txt          keeps everything it saves in data\ beside the programs
  starter_list.json     the starter watchlist
  licenses\             the licences of the libraries it is built from, and
                        the credits for IRIS and PaddleOCR, whose readers
                        and models it uses

HOW TO RUN

  Start Star Citizen (borderless windowed), then double-click sc-watch.exe.
  It opens a console window of its own: what it says is shown there, and
  closing that window stops it. The page opens in your browser at
  http://127.0.0.1:8731. Press your read key in game.

  Windows may warn about an unrecognised publisher: the build is not
  code-signed. Choose "More info", then "Run anyway".

UPGRADING FROM 0.3.0 OR EARLIER

  0.4.0 is the same tool rewritten in Rust - one sc-watch.exe instead of
  the Python build - and it reads the same data. Close the old sc-watch,
  then copy the data\ folder from your old sc-watch folder into this one:
  your database, reports, lists, settings and audits come with it.

  From 0.1.x your data is in %LOCALAPPDATA%\sc-watch: copy what is in that
  folder into data\ here (make data if it is not there).

THE NAME READER

  Names are read with IRIS 2.2.0's reader: two small networks, one that
  finds each name plate and its rows, one that reads a whole row. The
  start-up lines say which reader is in use.

  - Settings > IRIS reader > IRIS reader version: '2.1' goes back to the
    letter reader 0.3.0 used; '2.2' returns. Saved, the watcher restarts
    with it by itself.
  - Settings > Detection > Name reader: 'ocr' is the legacy OCR reader, for
    when Star Citizen's own HDR option is on and IRIS reads nothing.

  A name read short - the first letters only, now and then at any range -
  becomes the whole name when a read confirmed that name in the last five
  minutes, unless the short name is somebody's own (on your lists, or an
  account RSI confirmed). Settings > Name reads > Complete short reads; 0
  turns it off.

THE MINING OVERLAY (off until you turn it on)

  Settings > Mining overlay > on, and a key to pause it if you like. Scan a
  rock in game and a label under the signal says what it is, e.g.
  "Hephaestanite 4x". It reads the signal with IRIS 2.4.0's networks and
  keeps the label under it as your head turns. The game must be borderless
  windowed, not exclusive fullscreen.

  The label tilts with the HUD by the game's field of view, read from the
  game's own settings file when the game is in the launcher's default
  folder. Elsewhere, give the folder (Settings > Mining overlay > Game
  folder, an advanced setting) or the field of view in degrees. sc-watch
  never looks at the running game itself - it only reads the screen.

KEYS AND JOYSTICKS

  Keyboard keys, joystick buttons and combinations of them, set on the
  page with "detect". Nothing is hooked and nothing is swallowed: the game
  still gets every press.

YOUR DATA, LOGS AND A SUPPORT BUNDLE

  Everything sc-watch saves is in data\ beside the programs; move the
  folder and it all moves with it. To keep the data in your user profile
  instead (%LOCALAPPDATA%\sc-watch), delete portable.txt. sc-watch.exe
  --where says where it is.

  Every session writes a log to data\debug_bursts\. To send logs in one go:
  "make a support bundle" on the page's Settings, or

      sc-watch.exe --support-bundle

  It writes one zip into data\debug_bursts\ and lists what is in it. A
  full frame is your whole screen - "text only, no screenshots" (or
  --support-bundle --no-frames) leaves them out. Your databases and API
  key are never in it.
