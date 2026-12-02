sc-watch - Rust test build for Windows (branch rust-port, commit @COMMIT@)
==========================================================================

Nothing to install: this folder is the whole program. Unpack it anywhere
and run it from there. It is a test build of the Rust version: keep your
Python sc-watch folder as it is, and try this one beside it.

WHAT IS HERE

  sc-watch.exe          the watcher AND the page, in one window. Start this one.
  sc-watch-watcher.exe  the watcher alone
  sc-watch-ui.exe       the page alone
  portable.txt          keeps everything it saves in data\ beside the programs
  starter_list.json     the starter watchlist
  licenses\             the licences of the libraries it is built from, and
                        the credit for IRIS, whose name readers it uses (GPL-3.0)

HOW TO RUN

  Start Star Citizen (borderless windowed), then double-click sc-watch.exe.
  It opens a console window of its own: what it says is shown there, and
  closing that window stops it. The page opens in your browser at
  http://127.0.0.1:8731. Press your read key in game as usual.

  Windows may warn about an unrecognised publisher: the build is not
  code-signed. Choose "More info", then "Run anyway".

THE NAME READER: IRIS 2.2

  This build reads names with IRIS 2.2.0's new reader - two small networks,
  one that finds each name plate and its rows, one that reads a whole row.
  It should read names over bright ground, red names and names wrapped onto
  two or three rows that the old reader missed, and chromatic aberration no
  longer has to be off. The start-up lines say "reading with IRIS 2.2's
  finder and reader (8-bit)".

  To compare with the reader from before: on the page, Settings > IRIS
  reader > IRIS reader version: '2.1', then restart the watcher. '2.2' goes
  back. (Settings > Detection > Name reader 'ocr' is the legacy OCR reader,
  as before.)

  To try both on the same saved frames: with --debug (or Settings > Storage
  & cleanup > Save every frame) each burst's frames are saved in
  data\debug_bursts\; then, from a source checkout,

      cargo run --release -p scw-replay -- --iris 2.2 data\debug_bursts\burst_*.png
      cargo run --release -p scw-replay -- --iris 2.1 data\debug_bursts\burst_*.png

YOUR DATA

  This build starts with empty data in data\. Your Python version's data
  folder can be copied into data\ to have your reports here too (the files
  are the same); close both first.

WHAT TO SEND BACK

  The lines it prints when it starts, whether names are read and announced
  (and which ones 2.1 read that 2.2 did not, or the other way round), and
  any line starting with "!". "make a support bundle" on the page's
  Settings writes one zip with the logs into data\debug_bursts\.
