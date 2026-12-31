# sc-watch in Rust - the `rust-port` branch

sc-watch, ported to Rust, for Windows and Linux. The port is a workspace of
library crates with no user interface, so the standalone tool and SC
All-In-One can both build on them. The Python program beside this file is the
reference: until the Rust version replaces it, every stage is checked against
it - or against OpenCV and IRIS, which it was itself checked against.

## Status

| Phase | What | State |
|---|---|---|
| 0 | Groundwork on the Windows PC: the corpus, the parity tools, IRIS's reference readings | in progress |
| 1 | `scw-vision`: the image functions, the IRIS letter reader and nameplate finder, a replay tool | **done** - exact on every reference, end to end |
| 1b | IRIS 2.2's reader (`scw_vision::pixel`): its finder and reader networks in 8 bits, the plate read around them | **done** - identical to IRIS 2.2's own C# on every synthetic case, and to IRIS 2.3.0's (the same name reader) on 135 real frames (below); the default `iris` reader, 2.1 a setting away |
| 2 | The watcher on Windows: capture (with HDR), keys, store, RSI client, audio | **capture, keys, the JSON config files, audio, report flags, sc-watch.db, watchlist.db, the RSI client with its cache and HTTPS, sharing, housekeeping and settings done**; **the watcher done** (the `sc-watch-watcher` program, IRIS reader only: whole sessions identical to watch.py on 122 real frames); **the page's server done** (`sc-watch-ui`: every route identical to ui_server.py, and on the real data) |
| 2a | The mining overlay (IRIS's), on the phase 1 and 2 pieces | **under way**: plan below; steps 1-5 **done**: the reading logic, the reader and the tracker identical to IRIS's own C#; the live loop, the settings and the pause key; the overlay window on Windows and on Linux (Wayland layer shell, X11); its state on the page |
| 2b | IRIS 2.3's mining reader (`scw_vision::signal`): two networks, head tracking, the label warped under the box | **done** - identical to IRIS 2.3's own C# on every synthetic case, a whole clip, and 63 real mining frames (below); the watcher's mining overlay; replaced by 2c |
| 2c | IRIS 2.4's mining reader: the map-pin finder and number reader, the straightened number crop, the tracking and reading rates, the label frozen while the number is lost | **done** - identical to IRIS 2.4's own C# on every synthetic case, a whole clip, and on real frames: 126 searches, 66 number crops and five clips of 991 frames (below); the watcher's mining overlay |
| 3 | One process and the page | **done**: `sc-watch` runs the watcher and the page in one process - restarts and settings without files, one lookup client, the page told of every commit; identical to watch.py + ui_server.py on real frames |
| 4 | Linux on Bazzite (KDE): portal capture, evdev, speech-dispatcher, layer-shell overlay | **under way**: keys and joysticks (evdev), speech and tones, the data folder, capture through the screen-cast portal and PipeWire (Wayland, Wine's Wayland driver) and of X11 windows, and a portable Linux build, tested on CI's Ubuntu; HDR and testing on the real PC next |
| 5 | OCR: chat reads, and the legacy OCR reader for in-game HDR | **under way** (below): step 1 **done** - `scw-ocr`, RapidOCR's answers from the same models under rten (pure Rust); step 2 **done** - the legacy reader (`scw_ocr::legacy`), sc_detector's reads; step 3 **done** - chat reads (`scw_ocr::chat`), chat.py's; step 4 **done** - in the watcher: reader `iris` or `ocr`, the chat key with either; step 5 **done** - the detector sized per use, measured: full reads about five times faster |
| 6 | SC All-In-One: a Watch page on the same crates | - |

Each phase ends at a gate. Phase 1's - every stage matches the reference
exactly on every corpus frame - decides whether the rest is worth building.

**`scw-vision::cv`** reimplements the 15 OpenCV functions the IRIS reader
uses: threshold (plain and Otsu), subtract, lookup table, counting, bounding
box, grey, erode/dilate/opening/top-hat, cubic/linear/area resize, box blur
and connected components. On 584 synthetic fixtures made with the pinned
OpenCV 5.0.0 (`crates/scw-vision/tests/fixtures/make_fixtures.py`) every one
gives OpenCV's bytes - including where OpenCV's vector and plain code round
differently, and its label order - except the float cubic resize, which
OpenCV hands to Intel's IPP: that one is held within 1e-4 and its one user,
the O/0 rule, is held exactly at the reader level instead.

**`scw-vision::iris`** is IRIS's text-row reader: the 4x ink mask, the
letter model (in IRIS's own order of operations, so its logits are IRIS's to
the bit), the best-path split of joined letters, the O/0 and `_`/`-` rules
and the distance-line checks. Against IRIS's own readings of real game
frames - 743 text rows in 243 crops, the reference the Python port was held
to - every stage matches on every row: the mask bit for bit, the pieces in
both alphabets, the names with their O/0 evidence, the distances. A name
read takes 0.9 ms and a distance read 0.7 ms, against the Python port's 1.6
and 1.4 ms on the same rows. In CI, 43 synthetic rows (OpenCV's own fonts on
noise, read by the Python port) check the same stages.

**`scw-vision::iris::{detector, ops}`** is IRIS's nameplate finder and its
two app-level operations: scan a frame for distance lines, and read the plate
above one. Against IRIS's own output on 135 real 5120x1440 frames, for both
scan areas the Python port was checked with, every stage matches: the capture
area, the candidate boxes (151 a frame) in order, the strict, crowd and loose
pairs, the distance flags, the lines kept, and all 440 plate reads (406 of
them names) with their class, reason, name and rows. One thread scans the
app's area in about 90 ms a frame - what OpenCV's optimised code takes in the
Python port (91.6 ms on one thread, 89.7 on the app's two) - and reads a
plate in 2 ms against 4. The Python detector kept each frame's masks on
itself between calls; here they belong to the call, so one detector can serve
any number of threads.

One deliberate addition there: IRIS 2.1's line join (`band_join`, on by
default; IRIS 2.0 and so the Python have none). After the join, text-line
pieces whose x ranges overlap and whose tops and bottoms are each within
3 px (at 1440 lines) become one line. It is held to IRIS's own code: 2.1's
BandJoin, taken from the 2.0-to-2.1 changes, was patched into the bench
(IRIS 2.0 with the PR #1 fixes) and run on 304 real frames - the 135 above
plus the cockpit and 16:9 sets - and every stage matches for both scan areas
(767 and 642 plate reads); with the join off the 135 frames still match 2.0
exactly. On those frames it lost no name and added 31 name reads: 24 UNKNOWN
labels, 2 ship serials, 4 players. It does not fix the cockpit misses: all
18 it added there are UNKNOWN labels.

**`scw-vision::names`** sorts a raw read into what it is (player, ship serial,
NPC crew, UNKNOWN, world label, unreadable) and votes a burst of reads into
contacts, exactly as the Python's classify_name and consensus.py - with two
deliberate improvements: IRIS 2.2's longer list of labels that are not
people (phase 1b, below), and a ship serial with the reader's usual damage
is a serial, not a player. The Python takes only `XX-0000-XX` and reads starting
`XX-0`, so a serial with a zero read as O, or its first hyphen lost, was
announced, audited and looked up as a person. On a Linux session (the
user's support bundle, 2026-11-24) 31 reads, 18 bursts and 14 audits were
such serials. `damaged_serial` takes the prefix's 0 as O, the letters a
digit is misread as (O Q D I L Z S G B) as digits in the four-digit block
with at least two real digits left, and the first hyphen as optional,
keeping the `-XX` tail and the length: it catches 26 of the 31, and of
1,596 handles in the user's databases it catches no real player (the 11 it
does catch are cached by RSI as not existing - damaged serials looked up
for nothing). `tests/names.rs` holds the rule's cases, and checks
`classify_name_as_python` (both off) against the Python's answers.
**`scw-vision::pipeline`** joins it all as the watcher does with
`--reader iris`: each frame's distance lines read and classified, a burst's
players tallied and voted. **`scw-replay`** runs saved frames through it.
Against the Python pipeline on the 135 reference frames
(`crates/scw-replay/reference.py`, run with the Python's own reader) the
output is identical, field for field, for two configurations: the default
(whole screen, bursts of 3, 1 vote - 222 contacts, 34 voted) and IRIS's
scan area with bursts of 5 and 2 votes (184 contacts, 14 voted) - with
`--as-python` (`FrameReader::as_python`), which turns the two deliberate
improvements off. With them on, as the watcher runs, 10 of the 135 frames
differ: 6 more UNKNOWN labels and 4 more player reads from the line join,
2 reads that were players now ship serials. Of the voted contacts, the 2
damaged serials are gone from the default configuration and 3 players have
more votes; in the other, one player reaches its 2 votes and is voted, and
one more has more votes.

**`scw-capture`** gives frames from the Windows desktop through Desktop
Duplication, as the Python's dxcam and hdr_capture.py: monitors numbered the
same way, 8-bit frames as they come, and - with Windows HDR on and HDR
capture `auto` - float frames converted to what the game drew at the
display's SDR white level. Every float16 value converts exactly as
hdr_capture.py does (ten white levels, checked in CI), and on this PC's two
HDR monitors a frame from each path matches the Python's own capture of the
same screen on 100.00% of pixels (the rest is the screen changing between
the two grabs). An HDR frame takes 15 ms against the Python's 45. Two things
found on the way: Windows refuses the float capture to a process that is not
per-monitor DPI aware (dxcam sets that quietly; so does this), and the first
frame of a new duplication is a blank float surface whatever was asked for -
the Python passes it over only by luck of its start-up check; here it is
skipped after every (re)open. The replay source for saved frames lives here
too. Linux capture is phase 4.

**`scw-input`** is the bindings - keys, joystick buttons and combinations
(`rctrl+joy0.b24`, `vid231d:0126.b7`) - and when they fire: once, on the
change into all held. The parser gives inputs.parse()'s tokens, labels and
error messages for all 58 specs it is checked on (CI); the press logic runs
against any `InputState`, so it is tested with a fake one. On Windows the
state is read as the Python reads it - GetAsyncKeyState and joyGetPosEx,
nothing hooked, nothing swallowed - and its device list on this PC is
identical to `python inputs.py --list`, every field of four sticks. Linux
(evdev) is phase 4.

**`scw-store::json`** reads and writes the JSON config files as
jsonstore.py does - a BOM or the Windows codepage read, NaN and Infinity as
no value, an unreadable file copied aside before anything overwrites it,
atomic writes with retries - and writes the same bytes: Python's
`json.dumps(indent=2)` (non-ASCII escaped, floats as Python's repr, ties to
even included) with Python's text-mode line endings. Checked on jsonstore's
own answers (CI), and on this PC's real settings.json, audio.json and
flags.json: read and written again, each comes out byte for byte the file
the Python saved.

**`scw-audio`** says what audio.py says: the phrase table the settings page
is drawn from, check_phrase with CPython's own format-string parser and
error messages, render and its clean-ups, distances, speakable handles, flag
and reason words, whole lines and the "hear it" samples, the tone WAVs byte
for byte, and audio.json loaded field by field - 800 cases from audio.py
itself (CI). One deliberate difference: a field with a conversion, a format
spec or an attribute (`{handle!r}`, `{handle:>10}`, `{handle.upper}`) - which
the settings page refuses to save - is silence, where the Python speaks
quotes, cuts the handle short or reads out a memory address.

The alert player (`scw-audio::alerts`) makes audio.Alerts' decisions: for 8
configurations by 12 bursts, the same tones and the same lines in the same
order as the Python's own Alerts with a recording voice (CI) - rationing,
summaries, muted flags and reasons, tone-only contacts, the 20-second
expiry, phrases re-read when audio.json changes. On Windows the voice is
SAPI 5, made on the worker thread, speaking plain text synchronously, and
measured to really speak: a line into a file is 6.2 s of speech, the same
line to the speakers takes 6.5 s to return, and so does the second one (the
pyttsx3 failure returned in 0.1 s); a tone plays to its end.

**`scw-store::db` and `::reputation`** open the SQLite files as dbopen.py
does (WAL, read before set; synchronous=NORMAL; a 5 s busy timeout), so
both versions can use them at once, and create sc-watch.db from
reputation.py's own schema text with its migrations in its order. A fresh
database matches the Python's to the stored SQL of every table and index
(CI). On copies of this PC's databases - September's, before three later
migrations, November's and today's - the Python's migration and the port's
end in identical files, schema and every row (tools/migrate_compare.py),
and the port's sketch() equals the 701 sketches the Python stored.

The **reputation `Database`** is reputation.Database: identity (a merge
needs a verifier saying one side is NOT a real account; with none, nothing
merges), sightings, reports, the ignore list, audits and their images,
flagged orgs and roster history, hand-added members, and the assessment
with its score, spoken reasons and wording - the verifier, the watchlist,
the clock and the report flags (`scw-store::flags`, flags.py exactly)
injected. A script of 107 operations - every identity verdict, every
confirm_audit path, roster pulls with leavers, returns, a source switch and
a partial pull - gives the same return value, the same rows in every table
and the same audit images on disk after every step as reputation.py (CI).
On copies of this PC's three databases every read agrees for every player -
585, 541 and 286 of them: assessments, is_listed, audits, flagged orgs and
members, and 5,604 read-only canonical() checks on misread-style variants
(tools/read_compare.py). The parts that need the lookup client
(find_ghosts, purge_ghosts, fetch_roster) are in `scw-rsi::upkeep`, below.

**`scw-store::watchlist`** is watchlist.py: sources (enable, forget),
entries with their confidence and claims, flagged orgs, exact and
misread-variant lookup (each `Hit` worded by `describe()` as the Python
words it), the bundled starter list seeded and re-seeded by version, and
pasted lists through parse_lines, import_text and safe_url. It implements
the reputation `Database`'s watchlist lookup, so an assessment with a
watchlist attached is the Python's. A script of 40 operations gives the same
results and rows after every step; parse_lines on 7 pasted texts, safe_url
and 6 assessments with hits agree (CI). On a copy of this PC's watchlist,
lookups of all 702 known handles, the sources, orgs, stats and starter
seeding are identical (tools/watchlist_compare.py).

**`scw-rsi`** is rsi.py: SENTRY first and starcitizen-api.com behind it,
each with its own pacing and outage breaker; SENTRY's request log; and
rsi_cache.db - profiles, orgs, roster member lists, failed lookups, partial
profiles, and the pauses every process must see. With it come the client's
rules on what each source is trusted for: "no such account" only from a
source that asked RSI, SENTRY's placeholders and re-reads, its limit on live
lookups, affiliates kept, partial profiles finished later. The network is a
`Transport` and time a `Clock`, both given to the client, and what rsi.py
left on a thread (headers, the lookup state) is returned, so a test runs
hours of pauses instantly. A script of 110 steps on a scripted network
(statuses, headers, timeouts, bad JSON) gives rsi.py's answers. It sends the
same 115 requests at the same moments with the same timeouts, writes the
same 74 log lines, and leaves the same pauses and rows after every step
(CI). Twelve deliberate breakages are each caught. SENTRY's timestamps are
read as CPython 3.13's C `fromisoformat` reads them, corners included (ISO
week dates are not read). On copies of this PC's three caches (876, 824
and 443 profiles), every profile and org reads back and writes back the
same JSON. Every cached handle looked up with the network refused, with and
without a key, gives the same answer and wording (tools/rsi_compare.py).
Deliberately different: a value of the wrong shape inside an answer (a list
where an object belongs) is read as empty, where rsi.py fails with
AttributeError; and stats() measures the cache's own file.

The network is **`Https`**: ureq with rustls, so Linux needs no system
OpenSSL. Like urllib, it follows redirects, keeps the headers of any non-2xx
answer, and reads the body as UTF-8 with bad bytes replaced before parsing
it as JSON. Against a server on 127.0.0.1 (CI) it sends the right
User-Agent and Accept, and reads 2xx, 404 and 429 with their headers, bad
JSON, bad UTF-8, a redirect, a timeout and a refused connection as urllib
does. Once for real (2026-11-22, examples/sentry_probe.rs), it made one
database-only SENTRY lookup of a made-up name. SENTRY answered 404
`not_checked`, read as "nobody", and its rate-limit headers were read; 0.7
s. Deliberately different: the timeout bounds the whole request, where
urllib's bounds each socket operation.

**`scw-rsi::upkeep`** is what sc-watch.db needs the client for:
reputation.py's find_ghosts, purge_ghosts and fetch_roster, and the client
as the database's identity verifier (`Verifier`). They sit here rather than
in scw-store, which knows nothing of the network. A 46-step script, with
reputation.py driving rsi.py on the same scripted network, gives the same
results, requests, and rows in both databases after every step (CI). Seven
deliberate breakages are each caught. Deliberately different: find_ghosts
words a failed lookup with `describe`, where reputation.py printed the
Python exception.

**`scw-store::share`** is share.py: exporting your own reports, the reasons
they use, your flagged orgs and hand-added roster members to an org mate,
and importing theirs. An import keeps who said what, a re-export replaces
it, and one person's imports can all be removed. An export is untrusted
input: only share.json is read, sizes are checked before anything is
decompressed, and every field is checked before anything is written. Three
made-up installs export, preview, import, re-export, collide on a member
and remove a source over 59 steps. Results, rows and flags.json match after
every step, and each side reads the other's zips. 64 crafted documents, 14
crafted zips (encrypted, oversized, duplicated, not UTF-8, nested 5,000
deep) and 15 base64 texts get the same answers (CI). Eleven of twelve
deliberate breakages are caught; the twelfth removes a rule share.py
itself makes redundant. On a copy of this PC's database, the export (8
reports, 3 reasons, 6 orgs) and its import into an empty database are
identical (tools/share_compare.py). Deliberately stricter than share.py:
Python's `$` lets a value ending in a newline pass its checks (a handle, an
install id, a reason key or a colour stored with the newline), and its bool
passes as a version. The port refuses both, and refuses a share holding an
infinite number.

**`scw-store::housekeeping`** is housekeeping.py: retention for captured
frames in the managed directories only, never below the newest few, and the
audit pruning by database row. The settings come in as an argument rather
than being read here. A made-up data folder, rebuilt in the test with the
same names, sizes and times, swept under nine policies, dry and for real,
deletes the same frames and prints the same lines. Policy loading reads 13
legacy-file and settings cases the same way. The audit pruning leaves the
same rows and images (CI). On Windows, frames of equal age and the
case-blind `*.png` match too. Twelve deliberate breakages are each caught.
A dry run over this PC's real data folder is identical: 307 frames due in
debug_bursts, 26 audits and 2 orphan images, nothing deleted
(tools/housekeeping_compare.py).

**`scw-store::settings`** is settings.py. Its schema is data, as settings.py
intends: `settings_schema.json` is settings.py's own `describe()` (every
setting's type, default, range, label and help), generated from it, so the
page's form and every default are the Python's by construction. The code
holds the rules. Each value is clamped to its field's type and range (the
default when it cannot be read); two superseded defaults are upgraded; a
save merges over the file under its lock. On top is a typed `Settings` for
the watcher, with enums for the choices, which must cover exactly the
schema. Clamping 14 fields of every kind against 46 awkward values (CI),
loading 11 crafted files and a sequence of saves all match settings.py.
Eleven deliberate breakages are each caught. On copies of this PC's two
settings files, the load matches and an unchanged save writes the same
bytes (tools/settings_compare.py). Known: a number past 64 bits reaches the
port as a float, so as text it reads "1e+30" where Python prints every
digit; as a number or a switch it clamps the same.

**`scw-watch`** is the watcher, watch.py, being ported in parts. Done so
far:

- **The small pieces.** Contact tracking and repeat suppression (a longer
  reading of the same contact corrects a shorter one). The binding,
  chat-region and focus-size checks with their messages. The "waiting for"
  label. sightings.csv, written as Python's csv module writes it. The
  session log (debuglog.DebugLog). Every step and line matches the Python;
  twelve deliberate breakages are each caught.
- **The lookup worker** (RsiEnricher). It has its retry ladders, service
  pauses, expired copies, SENTRY still checking, misread audits with their
  pictures, and a flag alerted once. It is a core driven a step at a time,
  plus a thread around it. A 51-step script on a scripted client and fake
  clock gives watch.py's lookups at the same moments. The lines, alerts, log
  events, failure notes, retry state, rows and audit pictures all match.
  Thirteen deliberate breakages are each caught.
- **The session** (watch.Session). It covers the key loop with its queue
  and ping delay, the auto loop with its tracker, and bursts read frame by
  frame with announcements as they go. Each burst is settled into
  sightings.csv, the database, weak-read audits and the lookup queue. Then
  come the burst's alert, restart, the shutdown wait for lookups, and the
  summary. Everything it uses is handed to it: frames, reader, keys,
  console, alerts, log, database, lookup queue, clock, restart flag and
  housekeeping. Eleven scenarios run the real watch.Session on a scripted
  reader and keys and a fake clock. They give the same lines, status
  changes, alerts, log events, lookups (with the crops' pixels), reader
  calls, CSV, rows, audit pictures, summary and exit code. The clock ends at
  the same moment to the last bit, so every wait loop turned as often.
  Twenty deliberate breakages are each caught.

The chat key reads the chat window as watch.Session.read_chat does (the
scenarios `chat`, `chat-region` and `chat-no-db`, with chat.read_located
scripted on both sides: handles listed, known ones spoken, ignored ones
dropped, an empty read's helmet hint, a failed read, a region set by hand,
no database).

Deliberately different in the session. With the IRIS reader, `--debug`
saves each frame and logs its size, and then says what IRIS made of it -
the distance lines its scan kept, the plates read as names, and the ones
refused by IRIS's reason (`lowconf`, `short`, ...) - on the console and as
an `iris` event in the session log; the Python reports the OCR pipeline's
stages whatever the reader. With the `ocr` reader those stages are what it
reports, as the Python does (boxes, pairs, the gate, near misses, gate
rejections). With the auto trigger the chat key still reads the chat, on
the frame just grabbed (the user, 2026-11-27: the Python's auto loop
listens to no key, so a chat key there did nothing), looked at every
20 ms while the loop waits for its next frame, so a quick tap of a
combination is not lost between frames; the other keys do nothing with
that trigger, as before. Ctrl+C is noticed at the next key
poll or loop turn (within 30 ms), not at whatever line Python was on.

- **The program** (`sc-watch-watcher`, watch.py's main). The command line has
  the saved settings as its defaults and argparse's rules: abbreviations,
  `--flag=value`, Python's number rules, the same error messages and exit
  codes. Eighty command lines over three settings files match
  watch.parse_args; twelve of thirteen deliberate breakages are caught,
  and the thirteenth changes a default no command line can reach. The
  console's status line matches watch.Console byte for byte, at three
  widths and redirected. The data folder follows the built Python's rules:
  `data\` beside a `portable.txt`, else %LOCALAPPDATA%\sc-watch. Then it
  wires up the screen (8-bit or HDR), keys, the IRIS reader, the alert
  player, the lookup client and worker, the database with its watchlist,
  and the session log.

  Whole sessions were compared on real frames. watch.py and sc-watch ran
  `--replay` over three folders of saved frames (122 frames) and once with
  other options. Each side had its own fresh data folder, with no lookups
  and audio off. The announcements, sightings.csv, the database rows, the
  audit crops' pixels and every session-log event were identical on all
  four runs. sc-watch took about three quarters of the Python's time
  (10.8 s against 14.3 s for 54 frames). The frames name real people, so
  the comparison stays on the machine that has them.

Deliberately different in the program:
- `SCW_DATA_ROOT` names the data folder outright, for development and
  tests.
- A saved `iris+ocr` reader is said once and read as `iris`: OCR never
  stands in for a plate IRIS refused ("OCR (phase 5)" below).
- `--check-resolution` says it is not in this version yet.
- `--support-bundle` (and the page's button) is debuglog.build_bundle
  (`scw_store::bundle`): the same entries in the same order, the same
  manifest, logs, settings and flags, the same budget choices and the same
  old bundles pruned, on a made-up data folder in four scenarios
  (tests/bundle_ops.rs, from make_bundle_ops.py; seven of eight deliberate
  breakages caught - the eighth changes nothing here). Full frames are
  re-encoded by jpeg-encoder, not OpenCV, so those JPEG bytes differ; the
  test holds them to being a JPEG of the frame's size. The manifest names
  this program's command for a text-only bundle, not watch.py's.
- A second Ctrl+C leaves at once.
- A restart starts a new process and leaves, as os.execv does on Windows.
- A capture that fails says so once per reason.
- Lines printed while the status line shows (housekeeping) clear it first;
  the Python printed over it.

Kept as Python does it:
- A burst's alert lists every contact the burst settled, labels on the
  ignore list included; only the console and the records leave them out.
- The housekeeping line reads "freed 0 MB across 0 file(s) | " when its
  folders exist but hold nothing due.

**`scw-ui`** is the page's server, ui_server.py, and the `sc-watch-ui`
program. The page itself - ui/index.html, app.js, app.css - is the Python's,
built in byte for byte. Behind it: the state the page draws, the audit
pictures, every write, the lookups and roster pulls it starts in the
background, the background check, and the live stream. Everything outside -
the clock, the network, threads, the file manager, the voice, the keys - is
a hook, so one script drives it all.

make_ui_ops.py runs the real ui_server.py on a socket, 147 requests across
every route, on a made-up network (profiles, orgs and member lists answered
as SENTRY answers) and a fake clock. sc-watch-ui gives the same status,
content type and body for each, sends the same requests out, opens the same
folders and says the same lines. At each checkpoint all three databases and
the files it writes are the same. Nineteen of twenty deliberate breakages
are caught; the twentieth rewords a message nobody sees while jobs run
inline. A socket test checks the HTTP itself: HTTP/1.0, http.server's error
pages, the stream's headers and first event.

On the real data: both servers ran on copies of the dev data (120 tiles,
both views, six flagged orgs' member lists, the watchlist, shares, phrases
and storage panels) and gave identical answers. The comparison prints paths,
never values, and deletes the copies.

Deliberately different in the page's server:
- The support bundle's full frames are jpeg-encoder's JPEG (see the
  watcher's notes above).
- A ghost check's HTTP failure reads as every other lookup error ("SENTRY
  had an error (HTTP 500)"), not urllib's "HTTP Error 500: <reason>".
- A share export's zip is this compressor's bytes; what is inside is the
  same.

## IRIS 2.2's reader (phase 1b)

IRIS 2.2.0 (2026-12-02, commit 49491d3) replaced the name reader phase 1
ported. Gone: the masks, the line finder and its pairs, the letter model,
the O/0 and `_`/`-` rules and the ink colour. In their place, two small
networks that IRIS runs in 8 bits:

- **The finder** (finder-R9f.bin, 9 layers, 32k weights) looks at the
  picture at half its 1440-line size and, per 4 x 4 cell, gives a heat (a
  distance line here), its box, whether a speed group follows, how many
  name rows sit above (0-3), where the name starts and the distance ends,
  and each row's left, right and cap - each end then looked for again in a
  window around it.
- **The reader** (reader-B2-x1.bin, 9 layers, 1.75M weights) reads one row,
  cut around its letters and sized to 24 rows, into a letter or CTC's blank
  per column, over `A-Z 0-9 _-.kms[]/ ()"`: names and distance lines alike.
- **A plate's read** (PixelReadPath): the finder again on a 27 x 10.5 line
  window round the plate, the distance line read and checked
  (`^\d{1,4}\.\d(k?m)` and every letter 5 nats sure), the name row read (5
  nats), the rows above a wrapped name read and joined while their tint
  matches, the handle's shape checked (NameRules), its colour (white, green,
  red) from the text against the ring of background round it (RowColour).

Its release notes: names read over bright ground, red names and wrapped
names that 2.1 missed, chromatic aberration no longer needs to be off,
about 30% less CPU and memory, and an AVX2 processor required.

Unchanged in 2.2, so nothing to do: the mining reader (Core/Mining is
untouched; MiningWorker only keeps fewer crops) and the scan geometry (the
context padding's constants are the old defaults). IRIS's own app changes
have no counterpart here: its keyboard hook now runs only while the game or
IRIS is in front (sc-watch hooks nothing: GetAsyncKeyState), the diagnostic
view, the developer trace setting, the AVX2 check at start, the panel's
status rows.

**The port** (`scw_vision::pixel`): the model files and calibrations read
and checked as IRIS does; the 8-bit convolutions (Quant8) with an AVX2
kernel that is IRIS's (`vpmaddubsw`/`vpmaddwd`; IRIS refuses weights that
could saturate the int16 pair, so its sums are exact integers) and a plain
one giving the same integers; the epilogues in IRIS's order of operations,
rounding as `vcvtps2dq` does; PlateFinder, PixelReader, RowColour,
NameRules and PixelReadPath. `pixel::frame` reads a frame as sc-watch
needs: the finder over the scan area (ScanWorker.ScanByFinder), the plates
IRIS would start tracking (a name row, a score of 0.5 or more, the centre
in the scan region) in IRIS's order, each read from IRIS's own crop for a
new plate (RegionPlanner.CropAt). Deliberately not IRIS: IRIS starts at most
three plates a pass and then follows and votes on each over time; sc-watch
reads every plate of each burst frame and votes the burst, as it always has.
`pipeline::PixelFrameReader` gives the same `FrameRead` as the 2.1 reader:
a name read is a contact, its range from the distance line's text, sorted
by `classify_name`; a plate not read counts under IRIS's reason (`nodist`,
`nopxdist`, `nothing`, `lowmargin`, `multirow`, `multiword`, `notoneword`,
`badchars`, `short`, `toolong`, `edgehyphen`).

**In the watcher**: `iris_reader` (this port only, Settings > IRIS reader):
`2.2`, the default, or `2.1` - the letter reader, as the Python reads. The
banner says which. `scw-replay --iris 2.2|2.1` (`--as-python` is 2.1).

**Held to IRIS's own C#.** `tests/fixtures/iris22_bench` runs IRIS 2.2's
Core classes, unchanged, under .NET 10, and writes every number so it can be
compared to the bit. No game frames on a CI box, so synthetic ones
(make_pixel_frames.py: name rows over a distance line, Linux fonts, dark,
bright, noisy and patchy grounds, 1080 to 1440 lines, white, green and red):

| | cases | identical |
|---|---|---|
| the finder's network output (all 26 heads, every cell) | 8 frames x 2 taus | to the bit |
| its candidates (boxes, rows, speed group, row ends, the end search) | 500 | yes |
| rows read: the cut and sized row, log-probabilities, letters, margins, O/0 | 935 | to the bit |
| RowColour tints and colours | 647 boxes | yes |
| whole frames read, whole screen and IRIS's area (590 plate reads, 13 names) | 76 frames x 2 | yes |

The AVX2 and plain kernels agree on all of it. In CI, `tests/pixel_golden.rs`
holds the port to IRIS's answers on four of those frames (make_pixel_fixtures.py
ran the bench). One thing is not the port's to fix: exp and log come from
the C runtime, for .NET as for Rust, and Windows' rounds a few results a
last bit differently from glibc (a plate's width, 88.9887846489409 against
88.98878464894088, on the first Windows run). The fixtures are IRIS's C# on
Linux, so on Linux they hold to the bit; elsewhere their numbers may differ
by a few parts in 10^7 and every decision must still be the same. The bench
run on the PC itself compares exactly, either way. What the synthetic frames never reach: a wrapped name read
whole (two or three rows joined, the tint check between them) and the Stop
rules (two words, a letter no handle has) - the logic is IRIS's line for
line, but it waits for real frames: on the PC with the corpus,

```
dotnet build -c Release -p:IrisCore=C:\path\to\IRIS\Core\Iris.Core.csproj crates/scw-vision/tests/fixtures/iris22_bench
dotnet crates/scw-vision/tests/fixtures/iris22_bench/bin/Release/net10.0/IrisBench.dll frames %SCW_PARITY_DATA%\iris-detect\frames.txt %SCW_PARITY_DATA%\iris22\out
cargo test --release -p scw-vision --test pixel_golden -- --nocapture
```

(`frames` reads each listed frame with the whole screen and IRIS's scan
area; `pixel_golden`'s last test compares the port with it.)

**On real frames (2026-12-13): identical.** The bench, built with the
.NET 10 SDK against IRIS v2.3.0's Core - whose name reader is 2.2.0's: the
networks and reader code are unchanged, and its one colour change (no
`Blue` plate colour) gives the same row colours, since 2.2.0's `RowColour`
already made blue white - read the 135 frames of `iris-detect/frames.txt`
with both scan areas: 1,362 plate reads, 601 of them names, and the port
gives every one to the bit (no tolerance: the bench ran on the same PC).
Changing one number in one of IRIS's answers fails the test.
`examples/pixel_bench.rs` has the bench's modes on the Rust side, and
`compare_pixel.py` compares the two's files.

Measured in the cloud box the port was written on (4 virtual cores):
the finder over a 2560x1440 frame takes 38 ms (7 of them the halving),
3440x1440 47 ms; a whole frame with 4-9 plates read, 50-110 ms - about the
2.1 reader's (90 ms a scan, 2 ms a plate). The plain kernels take about 30
times as long: IRIS 2.2 will not start without AVX2; the port runs, slowly.

**IRIS 2.2's exclusion list - this port only** (the user, 2026-12-02: the
Python is to be retired once the port is trusted). IRIS's list grew from 65
entries to 410, and 2.2's reader reads more of the labels they name. Of
the 355 the port did not have, `names::IRIS_22_WORDS` takes the 301 no
player would plausibly choose as a handle: Lagrange stations, orbital
markers, cities and stations (Lorville, Levski, Orison, Area18,
Orbituary), Pyro's and Nyx's planets and moons, outposts, settlements and
derelicts (most of them codes: ARC-L1, HDMS-ANDERSON, PYAM-FARSTAT-1-2,
BRK-127), the coined names IRIS lists beside them, 23 minerals, creatures,
mission and HUD markers (HOSTILE, OBJECTIVE, DELIVER, the bounty tags ERT,
HRT, MRT, LRT) and HUD item labels (DATAPAD, CONTRABAND). The other 54 are
words a player could choose - a match would hide a real player, where a
miss only costs a needless alert - so they are left out: Afterlife, ALT,
Anvil, Ashland, Blade, Boondoggle, Buckets, Burnout, Checkmate, Coven,
Downlow, Drake, Drifters, Dusters, Elsewhere, Endgame, Fetch, Frostbite,
Gaslight, Gilly, Glaive, Gonzo, Hammerhead, Headhunters, HOSPICE, Javelin,
Kota, Lowdown, Ludlow, Mainline, Mauler, Moka, Nevermind, Origin, Oshi,
Outlaw, Oza, Rappel, Scrap, Scuttle, Scythe, Shanks, Slicers, Smokestack,
Stinger, Utopia, VIXEN, Wan, WARLORD, Washout, Waste, Windfall, XenoThreat,
Zephyr. As with the Python's words, a handle on one of the user's lists
counts as a player whatever it matches. `classify_name_as_python` (and so
`--as-python`) leaves the new words out.

Not taken yet:

- **O/0 voting**: IRIS weighs O against 0 over a plate's reads
  (O0EvidenceTable); sc-watch takes each read's letter as the reader gives
  it and votes whole names over the burst. The evidence is in each read
  (`PlateRead::o0`) for when it is wanted.
- IRIS's following of plates between reads - not sc-watch's way.

## Short reads completed (this port only)

The readers stop early in a name now and then: about one read in twenty is
the start of the name and nothing more (STARWE for STARWEAVER_9), at every
range, from one letter short to a dozen. A burst votes it down when the
burst also reads the whole name. When the short read wins a burst, the
Python - and this port before - announces, writes, audits and looks up a
handle nobody has. The lookup is the harm: "no such account" raises an
audit, and a short read that happens to be someone else's handle attaches
the wrong person to the sighting.

`recent::RecentNames` (crates/scw-watch/src/recent.rs) remembers the names
bursts confirmed - two votes or more - and when. A
burst's name that is the start of one of them becomes that name when:

- it is four letters or more (`MIN_PREFIX`, as the vote's own prefix
  merge);
- the name was confirmed within `complete_short_reads` seconds (default
  300; 0 is off, as watch.py);
- only one remembered name fits. "STAR" with STARWEAVER_9 and STARWOOD
  both remembered stays as read.

The range is not asked: a quantum jump moves a contact thousands of km
between two pings, so a range that could not have been flown proves
nothing.

The readings that fit the whole name count as its votes; contacts of the
burst that become the same name are merged. A completed name is
remembered again, so a contact keeps being recognised while it stays
about, and a confirmed name that begins with a remembered one replaces it
(the shorter had won a burst). The completed name is what the burst
announces, writes to sightings.csv and the database and looks up, with
the short read's crops when no reading of the whole name is in the burst.
The log has a `completed` event (read, name, seen_s, seen_range_km) and
the console's closing tally says `final: STARWEAVER_9 1/1 (read STARWE)`.
The setting (Name reads in the settings page) is taken live, with no
restart.

On two of the user's sessions (2026-12-05 and 2026-12-11, about 1,100
burst results between them), it completes 42 short reads - 29 and 13 -
each to a name confirmed 1 to 204 seconds before; none of the 42 reads as
a different player. Eight stay short because their whole name had not yet
been confirmed: a short read with no whole name before it is left as it
is, as nothing can tell it is short. (Since 0.6.2, until the whole name
comes: see below.)

## Junk among the names, by what the logs show (this port only)

The user's wish of 2026-12-31: less junk, but no real name lost for it. Twelve
sessions' logs (0.5.0 to 0.6.1; 37,731 bursts of three frames, 499 names) hold
every frame's reads, so the vote was run again over them. It gave the logged
result for every burst, and then each rule was tried on them.

What no rule may do: count a name out because one frame alone read it. The
names those sessions read well - ten bursts or more by two frames - were read
by a single frame in 27 bursts of a hundred. So a rule needs other evidence:

- **`stray_serial`**: `-dddd-XX` whole, with at most four signs and a hyphen
  before it, or nothing. 32 spellings, 27 of them read by one frame only. RSI
  had been asked about six, and knew none.
- **`turret`** (a code and TURRET run together) and four labels read whole by
  two frames or three (`LOGGED_WORDS`: CONTAINER, MATERIALS, CONSTRUCTION,
  SITE).
- **`cut_label`**, for a read only one frame made: a known label without its
  last letter or two, or between underscores, or the start of one of the
  `DOUBTFUL_WORDS`. ANVIL and ORIGIN were left out of `IRIS_22_WORDS` as names
  a player could choose, and still are; but one frame read them 60 times and
  two frames together once, which is not how a player's name behaves.
- **`Burst::people`**: a read is a label's when as many of the burst's frames,
  or more, read the label itself at that range, and no frame read both. Before,
  a label was dropped frame by frame and forgotten, so the one frame of three
  that read WRECKA made a contact. A read that *begins* with the label is
  never taken for it: the label may be the name, read short.
- **`RecentNames::well_known`**: one frame's read that is a name three bursts
  confirmed, but for a strange sign at an end (underscores, and one letter at
  most) or one or two letters lost at its start, is that name. Not with a
  digit after the name: that is how two handles differ. The vote gives a tie
  to the longer read, because reading loses letters and does not invent them;
  at a name's ends it now and then does.
- **`RecentNames::short_reads_of`** and `Database::fold_short_read`: a name
  one frame read, which a burst then confirms as the start of a longer one
  within `complete_short_reads` seconds, was that name read short. Its contact
  becomes a sighting of the name and its audit goes - only when it was seen
  that once, was never looked up, and nobody reported or tagged it.
- A name three bursts confirmed is whole, and never completed to a longer one.

Together they change 280 bursts of the 37,731. Of the 499 names 334 are left,
and of 352 audits 176. Every name that goes was looked at: serials, labels, and
names with a sign too many or letters too few. Of 1,571 names in the reads of
other recordings (`iris-golden`, `chat`) none is counted out, and two need a
second frame now, each the start of a label. A handle on one of the user's lists counts
whatever it looks like, also as a serial by the port's own rules.
`--as-python` leaves all of it out.

Left alone on purpose: one letter misread inside a name (O for 0, 3 for S),
as two real handles can differ by just that; two plates read as one; NPCs'
names; and a mineral with a number after it.

The log has a `label` event (read, label, votes, range_km), `completed` also
for a well-known name, and `completed_later` (read, name, before_s).

## The chat key with the always-on trigger, heard at any time (this port only)

The user, 2026-12-31: the chat key does not seem to work. The same twelve logs
hold two chat reads, both from sessions before 0.5.1, and a trigger count that
is the bursts and those two: no press was noticed and then lost. The auto loop
looked at the key every 20 ms, but only while it waited for its next frame. A
burst, with the wait before it (`auto_read_delay`), keeps it for 1.0 s by the
logs' frame counts; that is 25 to 41 % of a session, and 52 to 64 % of the
busiest quarter of its minutes - where there are players to chat with. A tap in
that time was never seen.

- The key has a listener now, on the thread that the mining overlay's and the
  always-on key have had since 0.6.0 (`live::Switches`). However often it is
  pressed while a read is under way, it is one chat read, on the next frame.
- `scw_input::linux` opened every device anew each second. Closing an evdev
  device waits for the kernel (RCU), and nothing is polled meanwhile. It now
  compares the event nodes' names, inodes and change times, and opens them
  again only when one differs, or a device stopped answering.
- A key on a stick, or a button of it, that is not there is said at the start,
  with the sticks that are; the log's environment has a `joysticks` row. On
  Linux the numbers follow the event nodes' order, so they can change with
  what is plugged in; `vidXXXX:YYYY` names do not. `Binding::missing` still
  takes a number on trust, as the Python does.

**The audit window** is drawn again with each change of the data, and only a
focused field held that off. Picking a candidate focuses nothing, so its name
was gone with the next read. `auditAnswers` carries the boxes and the "merge
anyway?" question over, and the window is not drawn while something in it is
held down, or the click would be lost with the button.

## The always-on key, the OCR reader's settings, clearing audits (this port only)

The user's three wishes of 2026-12-30.

- **`auto_key`** (Capture, after Trigger; default off; its place comes from
  `into`/`after` in `settings_schema_rust.json`) switches between the two
  loops watch.py chooses from once, at the start: `run_auto` and `run_keys`.
  Each ends with `Next::Switch`, and `Session::run` goes on with the other
  one, says "tracking on" / "tracking off", logs an `always_on` event and
  writes the state to the board (`stats.tracking`, the header's "tracking").
  Nothing is saved: Trigger stays what sc-watch starts with. Started again,
  the tracker is new, so everyone on the screen is read, while the announcer
  is kept and does not repeat itself. A stop during the always-on read delay
  drops that read. With the key off, both loops sleep and poll exactly as
  watch.py's do (`session_ops` compares the clock to the last bit).
- **The switch keys have a thread of their own** (`live::Switches`, every
  10 ms, with an input of its own): this key and the mining overlay's were
  looked at between frames, and a tap shorter than a frame's search or read
  was lost. Two presses before a look undo each other. The read keys stay as
  they were: they queue.
- **A setting that does nothing is not on the page.** `only_with` in
  `settings_wording_rust.json` names what a field needs (the OCR reader's own
  options: `focus_key`, `dual_key`, `dual_on_read`, `focus_size`,
  `focus_mask`, `gate`, `dim_range_retry`, `haze`), `retired` one that
  nothing reads any more (`opencv_threads`), `retired_choices` a choice that
  only old files hold (`iris+ocr`). Those with `only_with` are drawn in a tab
  of their own, "OCR reader", there only while that reader is on. The user's
  decision the same day: the OCR reader stays. Chat reads use the OCR engine
  with a tuning of their own (`live::OcrChat`) and none of these settings. They stay in the schema, in settings.json
  and on the command line. With the IRIS reader the focused and wide + centre
  keys are not bound: they did a full read. `hz` and `radius` got the names of
  what they do; settings.py calls them the key poll rate and the pairing
  radius.
- **`/api/audit/clear`** drops many audits at once, each as "dismiss" does:
  `{"ids": [...]}`, or `{"newest": id}` for all up to that one - what the page
  had counted when it asked, orphans included, and nothing raised since.

## The mining overlay (phase 2a) - the plan

IRIS's mining reader, ported the way its name reader was: its own C# is
the reference, run in the local bench, and the port is held to it. In IRIS
(Core/Mining, about 1,900 lines, unchanged in 2.1 but for a size limit on
the table file):

- **Search** (a few times a second, nothing locked): a band just below the
  screen's centre (row centre at 472 of 1440 lines, 6 line heights left and
  11 right of centre) is cleaned to "ink" - per pixel the darkest and the
  brightest channel, each top-hatted with HUD lines opened away - and the
  strongest rows are cut into digit cells (Otsu threshold, components,
  joined pairs split, the condensed red font recut). A row counts when a
  signal icon sits left of the digits, centred within a line height of where
  the scanner puts it. A fallback finds the icon by template match.
- **Read** each cell against stored digit shapes (14x20; a full set, a
  small one and a mid one), by shifted correlation, a near-tie settled by
  the pixels the two shapes differ in.
- **Locked** (12 reads a second around the locked row): a doubtful read is
  read again from the average of the last 4 frames, then from the per-digit
  scores of the last 5 reads; a single doubtful digit is snapped to a value
  the table holds; a new value needs 2 agreeing reads (1 if clearly
  different), an off-table one 2; the label holds a second after the signal
  goes; geometry and colours follow the HUD slowly.
- **Table** (mining.txt, IRIS's game data): base signal / name / most rocks;
  a signal of base x N reads "name Nx"; above the table, "Multiple" or
  "Ore/Multiple". Edited copy in the data folder, re-read when it changes.
- **Overlay**: the label under the signal in the HUD's own text colour, on
  a half-transparent rounded box of the background's colour (made readable),
  sized from the digit height; a click-through, always-on-top window.

The steps, each checked before the next:

1. **The reading logic** (`scw-vision::mining`): table, digit shapes and
   matching, snapping, fusion, the label's state, geometry, colours - pure
   functions, held to IRIS's own answers to the bit on synthetic cases
   (the bench runs the C#), as committed fixtures so CI checks them.
   **Done**: `tests/fixtures/make_mining_units.py` makes 204 cell patches
   (digit shapes shifted, dimmed and noised, blends of two digits for near
   ties, noise, a digit's negative), 6 tables (one with eight bad lines),
   176 reads to snap, 40 fused sequences, 50 label sequences, 30 each of
   geometry, colours and locks, 122 contrast cases; the bench's
   `--mining-units` mode answers them with IRIS's own classes
   (`mining_units_out.json`) and `tests/mining_units.rs` matches every
   answer, every double to the bit. 13 of 16 deliberate breakages are
   caught; the other three cannot change an answer on any realistic cell
   (the -1 floor of the shift search, the order shapes are tried in, which
   matters only on an exact tie, and the standardising epsilon of the
   near-tie test). The digit shapes (models/iris-mining-digits.txt) and the
   table (models/iris-mining.txt) are IRIS's, copied verbatim.
2. **The reader on images**: the ink, rows, cells, icon and pin search, the
   frame average. Synthetic frames drawn from the digit shapes (committed,
   with IRIS's answers), then real frames of the scanner from the game
   (local only, `SCW_PARITY_DATA/mining`): every read identical, the
   template-match fallback to the same decisions (OpenCV's matchTemplate is
   not reproduced bit for bit).
   **Done on real frames** (`scw-vision::mining::reader`,
   `tests/mining_frames.rs`): 51 frames of the scanner from the Windows
   test build (2026-11-26, 5120x1440: hangar, on foot, flying over snow and
   sand; signals 10,000, 6,000, 59,000, 16,720 and an off-centre 4,000),
   read by IRIS's own reader in the bench (`--mining-frames`: the scan's
   search, then the locked read around the row it found, both crops cut as
   IRIS's capture cuts them). Every state, text, value, box, row, digit
   height, offset and colour is IRIS's - including its one misread (16,720
   as 10,720, which the table snap puts right) and its refusals of an
   off-centre signal - and the digit scores are within 4.3e-8 of IRIS's.
   Not to the bit, and they cannot be: IRIS's OpenCV hands INTER_LINEAR on
   floats (each cell fitted to 14 x 20) to Intel's IPP, whose code, and
   last bit, depends on the processor; the port uses OpenCV's own code -
   exactly, `tests/mining_units.rs` against OpenCV with IPP off, within
   1.1e-6 of IRIS's IPP results - so IRIS's own scores differ between
   machines by as much. (OpenCV also takes the area path for a linear
   resize that halves both ways; the port now does too.) The pin's template
   match runs every template pixel over all positions at once: a search
   takes about 20 ms a frame against IRIS's 17, a locked read 3 against 10.
   Still to do: synthetic frames, so CI covers the reader too; and more
   real frames, which the first set lacks - signals while looking straight
   ahead (free look moves the compass off centre, and the signal with it),
   more rocks and values (several rocks at once), the hand multitool and
   the ROC (where their number sits), a red signal (IRIS's condensed-font
   path has not met a real frame yet), bright ground against dark sky.
3. **The live loop** - **built** (`scw-vision::mining::tracker`,
   `scw-watch::mining`). `MiningTracker` is IRIS's ScanWorker.SearchMining
   and MiningWorker without their threads: it says which band of the screen
   it wants (the search area while nothing is locked, the lock area around
   the row once locked) and reads the crop it is given - lock, the average of
   the last four crops and the fused scores of the last five reads for a
   doubtful read, the table snap, the label's state, colours and geometry.
   It runs inside the watcher's own loop, on its capture (one screen share;
   one duplication per process on Windows): in key mode a turn in each 30 ms
   idle tick - 4 reads a second while looking, 12 once locked - and in
   always-on mode on each frame the loop grabs. Each turn captures only the
   band (`Source::grab_region`: on Windows the GPU copies the whole texture
   but only the band is read back and converted, HDR included; elsewhere a
   whole frame is cut down). Locks, endings, label changes, pauses and table
   reloads go in the session log as "mining" events; the idle line ends
   "mining: <label>" / "looking" / "paused". Over the 51 real frames in
   order the tracker names every signal: 10,000 Salvage 5x, 6,000 FPS
   Mineables 2x / Salvage 3x, 59,000 Multiple (after the two reads IRIS asks
   of a value off the table), 16,720 Hephaestanite 4x (snapped from the
   misread 10,720 as it locks) - `tests/mining_frames.rs`.
   Deliberately not IRIS: frames more than the hold time (1 s) apart end
   the lock first, as the signal going would have - IRIS reads without a
   break, but here a burst or the pause key stops the reads, and the last
   reads say nothing of what is on screen after (fed the 51 frames as they
   were taken, seconds apart, without this rule the 59,000's scores were
   fused into the 16,720's reads).
   **The tracker against IRIS's own** (`the_tracker_follows_iris` in
   `tests/mining_frames.rs`): the bench's `--mining-track` runs IRIS's
   `MiningWorker` itself (and `ScanWorker.SearchMining`'s code, and the
   index's rule that an older update is refused) over scripted runs of the
   real frames, 80 ms a step - each signal steady then gone, one signal
   straight into the next, the number flashing on and off with refused
   frames mixed in, every frame in the order taken, and the HUD moving a
   pixel a step under a lock (frames shifted, then far enough to lose the
   row). After every one of the 1,439 steps the same: search or locked
   read, the read's state, text and source (frame / average / fused,
   +table), whether the lock changed, and the whole lock - value, label,
   box, row, digit height, colours - to the bit. On this HUD no read
   clears IRIS's sureness margin (0.08), so IRIS never moves or recolours
   the label after the lock; two runs with the margin at 0.02 (set the same
   on both sides) make it do both: 38 places and colourings over 3 locks,
   16 over 7. Four mutations of the
   tracker (no frame average, no geometry, no colours, history kept across
   a new sure value) are each caught. Not yet: crops of unclear reads kept
   for debugging.
4. **The overlay window** - **built** (`scw-overlay`). The label
   is drawn in Rust as IRIS lays it out (MiningLayout): letters scale x the
   signal's digit height (cap height 0.7 em), padded half a line and a
   quarter, 0.6 lines under the signal and centred on it, the HUD's text
   colour on a rounded box of the background's colour at half alpha (made
   readable, LabelColours.Readable) - with a font the system has (Segoe UI
   Bold; on Linux fontconfig's bold sans), so nothing is downloaded or
   bundled (`examples/draw_label.rs` draws samples to a PNG). The window is
   a layered, click-through, topmost, no-activate tool window on a thread
   of its own, placed by the captured monitor's desktop origin, and kept
   out of screen captures (`WDA_EXCLUDEFROMCAPTURE`), so neither reader
   ever reads the label it drew - unlike IRIS's default. Borderless
   windowed only, as IRIS.
   Linux (`src/linux/`), on the same channel and thread: on Wayland a
   wlr-layer-shell surface on the overlay layer - KDE Plasma, Sway,
   Hyprland; not GNOME, which has no layer shell, and not under gamescope -
   on the monitor whose current mode is the captured screen's size,
   anchored at its top-left and placed by margins, with an empty input
   region (clicks go through) and no keyboard; the label's pixels go in a
   shared-memory ARGB8888 buffer as drawn (premultiplied BGRA is that
   format's byte order); on a scaled monitor (xdg-output's logical size
   against the mode) it is placed in logical units and the buffer, drawn in
   real pixels, is shown at its logical size through wp_viewporter. Written
   on wayland-client 0.31 (pure Rust, no libwayland) with the protocols'
   own crates - no toolkit. On X11 (or `SCW_OVERLAY=x11`): an
   override-redirect window with a 32-bit visual and an empty input shape.
   Checked on CI: `tests/overlay_sway.rs` on the headless sway, through
   grim's screenshots - an opaque label's pixels where it was put and
   nothing beside it, a half-transparent one blended with the desktop under
   it, moved, hidden; `tests/overlay_x11.rs` under Xvfb - override-redirect,
   mapped where it was put, the input shape empty, the label's pixels in
   it, unmapped when hidden. Where neither opens, the labels are said in
   the console.
5. **Settings and the key** - **built**. `mining` (off | on, default off),
   `mining_key` (default off), `mining_label_hold` and `mining_label_size`
   (IRIS's 150 %) are this
   port's own settings: `settings_schema_rust.json`, after settings.py's
   schema, its own "Mining overlay" category on the page. Every comparison
   with the Python leaves them out (`settings::RUST_ONLY`: settings_ops,
   bundle_ops, ui_ops) and checks them on their own. Off means none of it
   runs: no tracker, no capture for it, no window, no input read for it.
   With a key, each press pauses or resumes it, says "mining on" / "mining
   off" (when audio is on), and is logged; a pause forgets the lock and
   takes the label down. The key is read in always-on mode too. Not on the
   command line: watch.py's arguments are matched word for word.
   The table: IRIS's, written to the data folder as mining.txt the first
   time so it can be edited, read again within a second of a change (as
   IRIS's MiningTableSource; IRIS 2.1's 1 MB limit; an older edited copy
   is named as such).
   The page shows the overlay's state - in `sc-watch`, where the watcher
   and the page are one program: the header's "mining" says looking, the
   label over the game ("(kept)" while the hold keeps it), "no match" (a
   signal locked that the table names nothing for) or paused, with what
   that means and the pause key on hover; a click opens its settings. The
   watcher writes it to a board (`scw_store::board`), the page sends it as
   `stats.mining` and redraws the moment it changes (the board wakes the
   live stream as a commit does); without a board - `sc-watch-ui` alone,
   or the overlay off - `stats.mining` is absent and the page is the
   Python's. The page files' own lines are marked `rust-only`; without
   them the files are the Python's to the byte (`tests/ui_ops.rs` strips
   them and compares). The Python's lines this port leaves out sit in an
   HTML comment marked `python-only`, which the same check puts back: the
   sc-intelligence.net "SCI lookup" button on tiles, the profile window and
   the lookup window (the user, 2026-11-26: SC Intelligence is its own
   thing and sc-watch keeps no link to it). Nor does the port send the
   Python's other two pointers to it: each contact's `lookup_url` (the
   tests drop it from ui_server.py's answers) and the link after "not
   checked" in a lookup's summary (rsi.py's "not checked - <link>" is
   "not checked" here; the console, the lookup window and the background
   lookups show it). Not to be confused with starcitizen-api.com, the
   lookup fallback - Lookup source's `sci` - which stays as it is; only
   its words change. The port has its own words for some of settings.py's
   fields (`settings_wording_rust.json`, `settings::REWORDED`): a help
   text and `choice_labels`, the text the page shows for each stored
   choice - Lookup source reads "SENTRY first" / "starcitizen-api.com
   only" while `settings.json` still holds `sentry` / `sci`, so a
   settings file means the same to both versions. The page tests put
   settings.py's own field back before comparing (`settings::python_field`),
   and `settings_ops` checks that nothing but the words changed.
   JavaScript lines the port replaces sit in a `/* python-only { ... }
   python-only */` comment, which the same check puts back.
   Deliberately not IRIS: the game drops and flashes its own signal number,
   and the label went with it; the last rock's label stays up for
   `mining_label_hold` seconds (10 by default; 0 = IRIS's way) after the
   tracker lost it, unless another rock's label replaces it. Signals that
   are no single rock's multiple (mixed clusters: 23,140 and 24,270 in the
   user's frames have hundreds of rock combinations each) get no label, as
   in IRIS.

Not IRIS either, since 0.7.0 (both from SC-Watch Mining Overlay 0.4.0, which
has the same modules):

- **The rocks of Nyx I** (`models/nyx-mining.txt`), put behind IRIS's table in
  the one built in. IRIS's own (`table::IRIS_TEXT`) stays verbatim, and the
  comparisons with IRIS use that one. A `mining.txt` that is IRIS's to the
  byte is replaced; an edited one stays and is named as older.
- **The rock's values for SC Watch MFD** (`scw-ocr::panel`, `scw-ocr::gear`,
  `scw-watch::rock`): the HUD's results panel, and the laser and modules it
  names, read with the chat's OCR models on a thread of their own, only while
  the MFD asks (`ask.json` beside `scan.json`).

Credit: IRIS's mining reader, digit shapes and table are on the licence
page (`about.hbs`) with its name reader.

## IRIS 2.3's mining reader (phase 2b)

IRIS 2.3.0 (2026-12-07) replaced the mining reader phase 2a ported; the
name finder and reader are unchanged (so 2.3 does nothing for names read
short; see "Short reads completed" above). Gone: the ink band, the digit cells,
the stored digit shapes and the fusion of reads. In their place, two more
networks on 2.2's 8-bit code:

- **The finder** (finder-MF1.bin, 62 KB) looks at the picture at half its
  1440-line size and, per 8 x 8 cell of that, gives a heat, the signal box's four
  corners and whether the box is "off" (greyed, no number to read).
- **The reader** (reader-MB3-mining.bin, 4.2 MB) reads the box,
  straightened by a perspective warp to 12-pixel digits, over
  `0123456789,`; a value needs every letter 3 nats sure and at most 7
  digits.
- **Search** (ScanWorker.SearchMining, 6-8 times a second): the finder over
  the tracking boundary, a new setting (400 to 600 lines down, 300 wide, at
  1440) - the scanner's box only, not the whole screen.
- **Locked** (MiningWorker, at the game's frame rate, at least 12 a
  second): the finder over a 640 x 320 window round where the box is
  expected, the box kept if it is near and the right size, read 30 times a
  second, a new value needing 2 reads (MiningLabelState).
- **The label follows the head**: the box's corners steadied by a One Euro
  filter on its pose (centre, size, the HUD's perspective at the game's
  field of view, from `attributes.xml`), nudged onto the digits' ink
  between reads (BoxInk), led by the place's velocity; the label - the
  value's name on a rounded box, 150% of the HUD's digits by default - is
  drawn as a picture warped under the box (MiningLabelWarp), so it tilts
  with the HUD.

IRIS's own app changes have no counterpart here: the notification sounds,
the panel's rows for the new settings.

**The port** (`scw_vision::signal`): MiningFinder, MiningBoxReader,
MiningSignalReader, MiningState and MiningLabelState, LabelColours,
BoxPoseFilter and its held size, HudFov and HudView, LabelPlace, BoxInk,
MiningLabelWarp, IndexModel.MiningBoxAt, and `MiningTracker`, which feeds
them one capture at a time as ScanWorker and MiningWorker do. OpenCV's
perspective and affine warps (`cv::warp`) to the bit: the block scheme,
the 5-bit interpolation table, the replicated border. The table and the
label's words are phase 2a's.

**Held to IRIS's own C#.** `tests/fixtures/iris23_bench` ran IRIS 2.3's
Core classes, unchanged, under .NET 10 (the bench, its fixtures and the
2.3 models are in the history up to commit 8d796e7; 2.4 replaced them). Synthetic scanner frames
(make_signal_frames.py: the box with its icon and a value, tilted and
tilted, over varied ground, 1080 and 1440 lines), cut to track windows by
make_signal_fixtures.py:

| | cases | identical |
|---|---|---|
| finder candidates (score, cell, four corners, off) at tau 0.05 | 2,432 of 2,520 in 205 looks | to the bit |
| searches and tracked looks (expected, a little off, far, unread), at IRIS's tau and at 0.1 | 205 x 2 (90 boxes, 35 read) | to the bit, with the straightened box's SHA-1 |
| boxes read from given corners | 123 | to the bit |
| BoxInk runs (learning, refining, a value change, a look off) | 1,148 looks, 393 refined | to the bit |
| pose, place, HUD perspective, MiningBoxAt | 4 runs x 90 steps | to the bit |
| HudView.Box | 60 | to the bit |
| LabelColours, MiningLabelState | 3 x 40, 4 x 60 steps | yes |
| MiningLabelWarp's quad and drawn pixels | 12 | to the bit (SHA-1) |
| a clip through ScanWorker's search and MiningWorker against `MiningTracker`: found, followed at 60 frames a second, its value changed, gone past the hold, found again (make_signal_sequence.py) | 40 frames: the area captured, the look, the lock | to the bit |

In CI, `tests/signal_golden.rs`. MF1 takes few of the synthetic boxes at
IRIS's own tau of 0.5 (none here); the 0.1 run is there so the read path
runs at all.

**On real frames (2026-12-13): identical.** The bench's looks mode, built
against IRIS v2.3.0, searched the 63 frames of `mining/frames` (the
2026-11-26 sessions) in IRIS's default tracking boundary - 300 x 200 at the
screen's middle, 400 down, scaled from 1440 lines - listed in
`iris23/looks.txt`: at IRIS's tau 21 boxes found and 21 read, at 0.1 46
found and 28 read. `real_frames_searched_as_iris_searches` gives every
look to the bit - the finder's candidates, the read, the straightened
box's pixels (SHA-1) - and fails when one box's SHA-1 in IRIS's answers is
changed. To make the answers again, with B as below:

```
$B looks %SCW_PARITY_DATA%\iris23\looks.txt %SCW_PARITY_DATA%\iris23\looks.jsonl
$B looks %SCW_PARITY_DATA%\iris23\looks.txt %SCW_PARITY_DATA%\iris23\looks_low.jsonl 0.1
```

To make the fixtures again (F = crates/scw-vision/tests/fixtures):

```
python3 $F/make_signal_frames.py FRAMES 8 3 2560 1440    # and 8 4, 8 5; 6 7 1920 1080
python3 $F/make_signal_fixtures.py FRAMES $F/signal 11
dotnet build -c Release -p:IrisCore=/path/to/IRIS/Core/Iris.Core.csproj $F/iris23_bench
B="dotnet $F/iris23_bench/bin/Release/net10.0/IrisBench.dll"
$B looks $F/signal/looks.txt $F/signal/out/looks.jsonl
$B looks $F/signal/looks.txt $F/signal/out/looks_low.jsonl 0.1
$B boxes $F/signal/boxes.txt $F/signal/out/boxes.jsonl
$B ink $F/signal/ink.txt $F/signal/out/ink.jsonl
$B units $F/signal/out/units.json
python3 $F/make_signal_sequence.py CLIP 1
$B track CLIP/sequence.txt $F/signal/out/track.jsonl $F/signal/track 0.1
cp CLIP/sequence.txt $F/signal/track/
```

`examples/profile_signal.rs` times the clip (on a 2.1 GHz cloud core at
1920x1080: a search 1.9 ms, a tracked look 2.6 ms, a look and a read
4.5 ms).

### In the watcher

The mining overlay (`scw-watch/src/mining.rs`) runs on `MiningTracker`
now; phase 2a's digit reader (`scw_vision::mining`'s reader and tracker)
stays only for its own parity tests, and its table is shared.

- **Pacing.** While nothing is locked, the tracking boundary is grabbed 8
  times a second; once locked, MiningWorker.Prepare's window round where
  the box is led on to, at IRIS 2.4's TrackMaxHz a second (`mining_cpu`:
  40, 60 or 90; at least LockHz, 12), read at most ReadHz times (20, 30,
  40) - IRIS's mining worker ticks at the same rate. A grab that finds no
  new frame (Desktop Duplication between
  the game's frames) is tried again 3 ms later, for an interval; a still
  screen then goes back to the usual rate. The idle loop sleeps only until
  the next grab is due.
- **The label** is IRIS's: OverlayPainter.MiningSprite drawn flat
  (`scw_overlay::Painter::sprite`), placed and warped under
  `MiningBoxAt(now)` as BracketRenderer.PresentLabel does, on its
  half-pixel grid (LabelSnapHoldPx), the surface a pixel round the quad.
  The window is sent a picture only when its pixels change, and its thread
  shows only the newest it was sent; on Windows it re-asserts topmost once
  a second, not on every picture.
- **The field of view** (`gamefov.rs`): IRIS's StarCitizenDisplaySettings -
  `FOV` in `user/client/0/Profiles/default/attributes.xml`, else the newest
  profile's, 20 to 150 degrees - in `mining_game_folder`, else the
  launcher's default folders (and on Linux ~/Games/star-citizen and
  ~/.wine); read again when it changes. Until it is known, IRIS's 70.
  `mining_fov` set to degrees overrides it. Deliberately unlike IRIS, the
  game's folder is never found from its running process (IRIS opens
  StarCitizen.exe's process to read its path): sc-watch only reads the
  screen and never opens or inspects the game (user, 2026-12-13).
- **New settings**: `mining_cpu` (IRIS 2.4's cpu_usage: normal, high,
  ultra; it replaced 2.3's `mining_rate`, the grabs a second while
  locked), `mining_boundary_top`, `_bottom` and `_width` (IRIS's
  mining_boundary_*_px, fitted as AppSettingsToml does; 400, 600 and 440,
  IRIS 2.4's settings.txt),
  `mining_fov`, `mining_game_folder`; `mining_label_size` is IRIS's label
  zoom, 100 to 200 %. A file last saved by 0.4 (`mining_rate`, no
  `mining_cpu`) with 2.3's default width, 300, is read as 440: 0.4 saved
  every setting, chosen or not.
- **Not IRIS, on purpose**: the label stays `mining_label_hold` seconds
  after the game drops its number - under the box while it is still
  followed, where it was once it has gone. Where the screen capture sees
  the overlay window (Linux; Windows leaves it out, WDA_EXCLUDEFROMCAPTURE,
  as IRIS does), the label's pixels in a crop are filled from the row above
  them before it is read.

SC-Watch/sc-watch-mining-overlay is the same overlay on its own, its
`scw-*` crates copied from these.

## IRIS 2.4's mining reader (phase 2c)

IRIS 2.4.0 (2026-12-20) replaced 2.3's mining networks and much of the
logic round them; the name finder and reader are unchanged. Nameplate
bracket timing changed too (how long a lost plate's bracket is kept), but
sc-watch draws no brackets, so there is nothing to port there; nor for its
Windows capture-method changes, its training-crop collection (MiningCropRule,
KeepCrop, LossCapture: diagnostics builds only) or its app panels.

- **The finder** (finder-MS1.bin, 107 KB, on 2.2's 8-bit code) gives, per
  8 x 8 cell of the capture (halved only in windows 4320 lines tall or
  more), a heat for each
  of four symbols - the map pin in front of a signal's number and the EM,
  IR and CS badges - the symbol's size and place, how likely a number
  follows it, the number's start, end, cap height and angle, and a heat of
  its own for where numbers end.
- **The number's end** (NumberEnd): the strongest end keypoint along the
  symbol's row before the next symbol on it, at EndTau, then at
  EndSecondTau; else the finder's own guess.
- **The crop** (NumberCrop): the number's band from the pin to its end,
  scaled to 16-pixel digits (at most 3 times), and straightened by the
  HUD's perspective (HudView.Rectify) when it turns or slants 5 degrees or
  more; two position channels (row and column) go in beside B, G and R.
- **The reader** (reader-MN1.bin, 4.4 MB, its own 8-bit code: a CNN with
  pooling, an attention row, dilated convolutions along the row) reads 16
  tokens - the digits, the comma, PIN, IR, EM, CS - greedily; the number is
  the digits and commas after the first PIN, a value needing every digit
  1.5 nats sure and at most 7 of them.
- **The box** (PinBox) is drawn from the pin, and the label's colours are
  taken from the ink between the pin and the number's end.
- **Search** (ScanWorker.SearchMining): the pins likely to hold a number
  and big enough, read strongest first - one of them, two once the area is
  a fifth of the window, three from half - until one's number is in the
  table (MiningLabelState.IsNumber); the lock needs that.
- **Locked** (MiningWorker): looked at at most TrackMaxHz times a second
  and read at most ReadHz times (TrackingSchedule: a tick may be 15 % of a
  period early, and a gap is not caught up), by IRIS's CPU usage - normal
  40 and 20, high 60 and 30, ultra 90 and 40.
- **The label** freezes (LabelFreeze) where it is once no number has been
  read for 200 ms, or the box not seen for 100 ms, until a number is read
  again; its place (LabelPlace) is held inside a 3-pixel dead band, eased
  over 100 ms to the median of the last looks when it moves slowly, and
  followed with a lead when it moves fast; its size is held at the median
  of the last 9 looks, not their mean.

**The port** (`scw_vision::signal`): `finder.rs` (MiningFinder),
`net.rs` (MiningReaderFile and MiningReaderQuant), `crop.rs` (NumberCrop,
NumberEnd, PinBox), `boxread.rs` (MiningBoxReader's tokens, number,
value and colours), `reader.rs` (MiningSignalReader's Search, Track,
Choose and Pick), `tracker.rs` (ScanWorker.SearchMining, MiningWorker and
TrackingSchedule), `place.rs`, `state.rs` (LabelFreeze),
`pose.rs` (HudView.RowDirection, TurnSlant, Rectify; the size median) and
`corners.rs`. BoxInk, MiningLabelWarp, LabelColours, HudFov and the
field of view are unchanged from 2.3. `MiningTracker::look` holds what
MiningWorker writes to its trace beside the read.

**Held to IRIS's own C#.** `tests/fixtures/iris24_bench` runs IRIS 2.4's
Core classes, unchanged, under .NET 10. The synthetic frames
(make_signal_frames.py) now draw a map pin before the value; the crops and
looks are cut by make_signal_fixtures.py:

| | cases | identical |
|---|---|---|
| finder symbols (score, cell, pin, kind, has-number, end) and number-end peaks at tau 0.05 | 1,460 symbols and 764 ends in 228 looks | to the bit |
| searches (as many reads as the area allows, the lock rule), tracked looks (expected, a little off, far, found but not read), at IRIS's tau 0.15 and at 0.05 | 228 x 2 (183 boxes, 146 read, 31 locked) | to the bit, with the last number crop's SHA-1 |
| number crops from a given pin and end: the plan, the cut, MN1's logits (SHA-1), the tokens, number and value, the colours | 152 (110 straightened, 103 values) | to the bit |
| BoxInk runs | 1,102 looks, 370 refined | to the bit |
| pose, place (stopped now and then), HUD perspective, MiningBoxAt and MiningPlaceAt | 4 runs x 100 steps | to the bit |
| HudView: box, row direction, turn and slant, Rectify | 80 | to the bit |
| NumberCrop.Plan; NumberEnd | 120; 100 | to the bit |
| PinBox, Choose and Pick | 80 | to the bit |
| the token rules | 150 | yes |
| LabelColours; MiningLabelState with LabelFreeze; TrackingSchedule | 3 x 40; 6 x 80; 200 | yes |
| MiningLabelWarp's quad and drawn pixels | 12 | to the bit (SHA-1) |
| a clip through ScanWorker's search and MiningWorker against `MiningTracker`: found, followed, its value changed, gone, found again (make_signal_sequence.py) | 40 frames: the area captured, the search, MiningWorker's trace line, the lock | to the bit |

In CI, `tests/signal_golden.rs`; `tests/signal_models.rs` loads the
shipped files.

**On real frames (2026-12-21): identical.** With SCW_PARITY_DATA,
`iris24/looks.txt` searches the 63 frames of `mining/frames` in IRIS's
default tracking boundary (440 x 200, 400 down, at 1440 lines; 33 found,
33 read, 24 locked) and `looks_wide.txt` in the middle half of the window
(63 found, 62 read); `crops.txt` cuts and reads 66 numbers from pins and
ends the finder gave (25 straightened, 31 values); and `track/*.txt` are
mining/track's five clips (steady, switch, flicker, natural, moving: 991
frames, 80 ms apart) through the search and MiningWorker. Every look,
crop, trace line and lock matches to the bit
(`real_frames_searched_as_iris_searches`,
`real_numbers_cut_and_read_as_iris_reads_them`,
`tracker_follows_real_clips_as_iris_does`). To make the answers again,
with B as below, in SCW_PARITY_DATA:

```
$B looks iris24/looks.txt iris24/looks.jsonl
$B looks iris24/looks_wide.txt iris24/looks_wide.jsonl
$B crops iris24/crops.txt iris24/crops.jsonl
for s in steady switch flicker natural moving; do $B track iris24/track/$s.txt iris24/track/out/$s.jsonl CROPS/$s; done
```

To make the fixtures again (F = crates/scw-vision/tests/fixtures):

```
python3 $F/make_signal_frames.py FRAMES 8 3 2560 1440    # and 8 4, 8 5; 6 7 1920 1080
python3 $F/make_signal_fixtures.py FRAMES $F/signal 11
dotnet build -c Release -p:IrisCore=/path/to/IRIS/Core/Iris.Core.csproj $F/iris24_bench
B="dotnet $F/iris24_bench/bin/Release/net10.0/IrisBench.dll"
$B looks $F/signal/looks.txt $F/signal/out/looks.jsonl
$B looks $F/signal/looks.txt $F/signal/out/looks_low.jsonl 0.05
$B crops $F/signal/crops.txt $F/signal/out/crops.jsonl
$B ink $F/signal/ink.txt $F/signal/out/ink.jsonl
$B units $F/signal/out/units.json
python3 $F/make_signal_sequence.py CLIP 1
$B track CLIP/sequence.txt $F/signal/out/track.jsonl $F/signal/track
cp CLIP/sequence.txt $F/signal/track/
```

`examples/profile_signal.rs` times the clip (on a cloud core at
1920x1080: a search 6 ms, a tracked look 1.2 ms, a look and a read 10 ms;
at IRIS's normal rates a locked signal costs about a quarter of one core).

In the watcher: `mining_cpu` (above), the boundary 440 px wide by
default, and the lock's search, its rank among the reads, in the session
log's "mining" event.

## One process (phase 3)

`sc-watch` is the watcher and its page in one process (crate `scw-app`). It
takes the watcher's options, which are watch.py's, and three of its own:
`--no-page`, `--port N` and `--no-browser`. The two-process programs are
still built: `sc-watch-watcher` (watch.py) and `sc-watch-ui`
(ui_server.py), the ones the parity checks run.

What one process changes:
- **Restart.** The page's restart button tells the watcher directly. The
  session ends at its next idle moment, as it did on the flag file, and the
  next one starts with the saved settings. No flag file, no new process.
- **Settings.** The schema marks what the watcher reads only at start.
  Saving one of those restarts the session the same way, so there is no
  button to press. The alert settings rebuild the alert player. Audits,
  frame saving and housekeeping reach the running session in place.
- **One lookup client** (`scw_rsi::ClientHub`), shared by the watcher's
  lookups and the page's buttons: one rate limiter, one outage breaker, one
  set of remembered answers. It is rebuilt when its settings change. Two
  asks for the same handle at once send one request; the second waits for
  the first's answer.
- **The page hears about commits.** Every connection in the process
  announces its commits (`scw_store::db::Changes`, a commit hook), and the
  stream wakes at once instead of polling every 0.4 s. It still looks at the
  files every 2 s for anything writing from outside.
- **A watcher that will not start** (a bad binding saved, say) leaves the
  page up to fix it, and starts again on the next save.

Checked:
- **Real frames.** `sc-watch --no-page` gives watch.py's session on real
  frames, identical (announcements, CSV, rows, audit pixels, log events).
  With the page on, a replay leaves the page answering exactly what
  watch.py plus ui_server.py answer on the same frames, on two folders.
- **Tests.** `app_ops` runs real sessions on made-up parts alongside the
  real page: a burst reaches the stream at once, audits switched off on the
  page stop the next audit, and the restart button and a restart-marked
  setting each start a new session. `stream_wake` shows the stream waits on
  commits, not a timer. `flight` shows two lookups of one handle send one
  request.
- **Live.** The restart button and a setting both started new sessions in
  one running process on the real screen.

Found while doing it, and fixed to match the Python:
- The port ran its database migrations on every open, where
  reputation.Database runs them once per file per process
  (`dbopen.migrated_once`). Each run was a commit, which in one process
  woke the page for nothing.
- The watcher's housekeeping read its settings once at the session's start.
  Python's `Policy.load()` reads them at every sweep, so a retention change
  on the page applies at the next one.

Not done: the page still receives the whole state on each change rather
than what changed, because that needs app.js to change, and ui/ is still
the Python's.

## Linux (phase 4)

The same programs build on Linux. What differs is behind the same
interfaces as on Windows:

- **Keys and joysticks** (`scw_input::linux::LinuxInput`): evdev, asked for
  the state of each key and button (EVIOCGKEY). That is the same polling
  as GetAsyncKeyState: nothing is grabbed or swallowed, so the game still
  gets the press. Windows key names map to Linux key codes, so the
  bindings are the same strings. Joysticks are named by vendor and product
  as on Windows (`vid231d:0126`), and their buttons are numbered in the
  stick's own HID order, so a saved `vid231d:0126.b7` is the same button.
  Joysticks are readable by the logged-in user. Keyboards need the `input`
  group (reading a keyboard is how a keylogger works), and the watcher says
  so at start.
- **Speech and tones** (`scw_audio::linux`): speech-dispatcher (`spd-say`,
  each line waited for, rate and volume from audio.json); the tone files
  play through `pw-play`, else `paplay`, else `aplay`.
- **The data folder**: `$XDG_DATA_HOME/sc-watch`, else
  `~/.local/share/sc-watch`; `portable.txt` and `SCW_DATA_ROOT` work as on
  Windows.
- **Capture on a Wayland desktop** (`scw_capture::screencast`): the
  screen-cast portal and PipeWire, as OBS and every screen recorder there
  do. KDE Plasma is Wayland, and the game on Wine's Wayland driver draws a
  native Wayland window that no X11 client can see - XWayland holds only
  X11 windows, so even its "whole screen" is not the screen. The portal
  (`portal.rs`, over D-Bus with zbus) asks the user once which screen to
  share - KDE shows its own dialog - and its restore token, kept in
  `data/screencast_token.txt`, shares the same screen again on later
  starts and restarts without asking. The stream (`pipewire.rs`) is read
  through libpipewire loaded at run time rather than linked, and its
  parameters (`spa.rs`) are built by hand from the SPA headers: the build
  needs no PipeWire headers and no C compiler beyond Rust's own linker, and
  a system without PipeWire gets a message rather than a program that will
  not start. Only plain memory is offered (no DMA-BUF modifiers), and only
  a frame that arrives while a grab waits is converted, so a 60 Hz screen
  costs next to nothing between bursts and no frame is older than its grab.
  The shared-memory buffers are mapped here, read-only, not by PipeWire:
  PipeWire maps a buffer with the access its producer declares, the
  portal's wlroots backend declares none, and that mapping crashed the
  first read (PipeWire 1.0 mapped it readable regardless). Each buffer's
  range is also checked against `/proc/self/maps` before it is first read,
  so a wrongly described buffer is an error, not a crash.
- **Capture on an X11 desktop** (`scw_capture::x11::X11Source`): the
  game's own X11 window, found by its title or Wine's WM_CLASS, else a
  whole monitor (RandR); one X11 client may read another's pixels with no
  prompt. `SCW_CAPTURE=x11` uses this on a Wayland desktop too, for a game
  on XWayland (Proton's default), with no dialog.

Tested on CI's Ubuntu runner, and the run's annotations say whether they
ran:
- `linux_uinput` makes a virtual keyboard and joystick with uinput, presses
  them, and reads them back.
- `x11_xvfb` makes a window named as Wine names the game's under Xvfb,
  finds it, and reads its pixels exactly; the monitor otherwise.
- `spa_oracle` compares the hand-built pods with SPA's own builder macros
  (tests/spa_oracle.c, compiled against the runner's SPA headers).
- `pipewire_stream` reads GStreamer's videotestsrc through a real PipeWire
  daemon and WirePlumber, pixel-exact.
- `portal_sway` runs the whole path: a headless sway desktop, the real
  xdg-desktop-portal with its wlroots backend told to share the one output
  without a dialog, and `ScreenCastSource` reading it pixel-exact. KDE's
  own backend and dialog are only met on the real PC.
- Unit tests cover the key map, the button order, the speech arguments and
  the XDG rule.

CI also makes the Linux test build (`packaging/linux/package.sh`): a
folder with `portable.txt`, the licences (cargo-about) and a README, as a
tar.gz on the run's page - unpack and run, nothing installed, as SC
All-In-One ships. It needs only the C library at run time. The licence
page (`about.hbs`) also credits IRIS, the one component that is not a Rust
library - its finder, reader, letter model and part of the word list, GPL-3.0
like sc-watch; CI fails the build if that credit is missing.

First run on the real Linux PC 2026-11-24 (Bazzite, KDE Plasma on Wayland,
the portal's screen cast at 5120x1440, auto trigger): 142 bursts, no
errors.

### Up to the Windows standard (2026-11-27)

What a Windows user has without asking, the Linux build now has too:

- **Started by a double-click.** sc-watch.exe double-clicked gets a
  console window: its lines are shown there and closing it stops the
  program. Started with no options and no terminal on a desktop, the Linux
  `sc-watch` reopens itself in one (`scw_app::terminal`): the desktop's
  own choice when it names one (xdg-terminal-exec), else Konsole on KDE,
  else the first usual terminal installed. In its own window an exit with
  an error waits for Enter, so the reason is read before it closes.
- **A screen chosen on the page.** On a Wayland desktop the desktop, not
  the Monitor setting, picks the screen; changing it meant deleting
  `screencast_token.txt`. Settings > Maintenance > "Share a different
  screen" (the page's `screen` job, offered where `stats.screen_share`
  says the portal is used) forgets the token and restarts the watcher, and
  the desktop asks again.
- **HDR said, not converted.** With HDR on, KDE converts the screen to
  SDR itself before sharing it (since Plasma 6.2.4, relative colorimetric:
  the SDR brightness as white, SDR content as drawn) - the conversion
  sc-watch makes for itself on Windows, so frames are read as they come.
  What KDE reports (`kscreen-doctor -o`: HDR on or off, the SDR
  brightness) for the shared screen - found by the portal's position and
  size - goes into the banner, the environment (`desktop hdr`) and a
  `desktop_hdr_on` event, and the capture line names the pixel format
  agreed. The Monitor and HDR capture settings say what they mean on Linux
  (settings_wording_linux.json, over the port's wording on Linux only).
- **The mining band read alone.** Each read of the overlay's band
  converted the whole shared screen and cut it down; Windows copies only
  the band. The PipeWire stream now converts only the part asked for.
- **Keyboard keys set up on the page.** Windows lets any program ask
  whether a key is down; Linux lets only the `input` group read a
  keyboard, which took sudo commands in a terminal (and, on Fedora Atomic,
  copying the group into /etc/group first). Settings > Maintenance > "Let
  sc-watch read keyboard keys" (the page's `keyboard` job, through
  `InputState::key_access` / `grant_key_access`, `scw_input::access`)
  checks where keys stand - readable, waiting on a new login, or needed -
  and sets it up with pkexec: the desktop's own password dialog runs a
  fixed script as root with the user's name as its one argument, then a
  new login finishes it. Every input device is now opened read-only
  (evdev's own enumerate opened them read-write where it could), so being
  in the group never lets sc-watch send anything to a device; CI checks no
  handle is writable. The page's detect says why a key is never seen.

Still to see on the real PC: KDE's HDR conversion against a no-HDR frame
of the same scene, the double-click start in Dolphin, the screen dialog
asked again from the page, and the keyboard setup's password dialog.

Deliberately stricter than debuglog.py: a Windows home folder inside an
event's values is scrubbed. debuglog.py scrubs the JSON text, where every
backslash is doubled, so such a path went into the log unscrubbed.

## OCR (phase 5) - the plan

What it is for (the user, 2026-11-26): OCR stays for two things only, and
never touches IRIS's reads.

- **`iris` (the default)**: IRIS finds and reads the name plates; OCR reads
  the chat window (the chat key), nothing else.
- **`ocr` (legacy)**: sc-watch's own pipeline from before 0.3.0 reads the
  plates and the chat - for players who keep the game's own HDR option on,
  where IRIS reads nothing.

No `iris+ocr`: OCR never stands in for a plate IRIS refused. A saved
`iris+ocr` runs as `iris`, and says so once.

**The engine: rten, pure Rust.** The same models the Python runs through
RapidOCR - PaddleOCR's PP-OCRv3 detector and recogniser, Apache-2.0 - run by
rten. Measured against onnxruntime 1.29 (the Python's) on real crops:

| | largest difference | every character / text pixel the same | per run (all cores) |
|---|---|---|---|
| recogniser, 1x3x48x320 | 6.0e-6 | yes | 13.5 ms (onnxruntime 6.3) |
| detector, 1x3x736x736 | 2.5e-5 | yes | 65.9 ms (onnxruntime 33.1) |

tract 0.21 (also pure Rust) gave the same answers at 60 and 611 ms. No
native library: the Linux build stays libc-only, and nothing is fetched at
build time. rten loads ONNX itself from 0.23, which needs Rust 1.89 (0.28:
1.94) - so the port's minimum Rust goes from 1.88 to 1.94. The threads it
uses are capped (the game runs beside it).

**The first improvement, measured.** RapidOCR's detector enlarges every
crop until its short side is 736 px; the crops sc-watch hands it are about
168x252, so it works on ~19 times the pixels. On test2 (in-game HDR on, 30
frames, the answer key in test_consensus.py), the legacy pipeline with only
the OCR step changed:

| OCR step | names read exactly | wrong names | ms per frame |
|---|---|---|---|
| detector at 736 (what ships) | 52 | 8 | 3,026-3,697 |
| detector at the crop's own size | 52 | 9 | 1,263-1,379 |
| detector enlarged to 480 | 53 | 8 | 2,472 |
| recogniser alone on our own box (+0.25 h) | 34 | 21 | 633 |
| the same, only name characters decoded | 26 (at +0.5 h) | 26 | 686 |

(Times with the game running beside it: as a ranking only.) The detector
earns its place - inside a crop it drops the noise our masks keep, and its
boxes leave ~0.2 of the text height round the letters - but not at 736 px.
Decoding only characters a name or range holds changes nothing once the
detector cuts the line (52 / 9 either way), and keeps CJK glyphs out (one
crashed a script on a cp1252 console). The rest of the legacy pipeline costs
~0.6 s a frame before any OCR: the next thing to measure.

**The steps**, each checked before the next:

1. `scw-ocr`: the two models under rten, the detector's DB post-processing
   (for upright HUD and chat text: threshold, components, box score, the
   unclip, the crop) and CTC decoding. Checked crop by crop against
   RapidOCR's own answers on every crop the legacy pipeline reads in the
   corpora (corpus, nohdr, winhdr, cockpit, 16x9): the same text.
2. The legacy name pipeline (sc_detector.py: the HUD masks, boxes, pairing,
   prep, ranges, the focused and dual reads, the gate and haze options), as
   `watch.py --reader ocr`: the same reads on the corpora.
3. Chat reads (chat.py: the region beside screen centre, helmet on and off,
   handles from the lines), as the Python's, on the frames with chat.
4. The `reader` setting as `iris` | `ocr`; the chat key works in both.
5. The improvements, each measured on the answer key and the corpora, and
   kept only where they win: the detector at the crop's size, only name
   characters decoded, then the 0.6 s before OCR.

**Step 1 - built** (`crates/scw-ocr`). The two models are built into the
program (models/ppocr/, unchanged from RapidOCR's package, with the
recogniser's character list taken from its own metadata), run by rten on
the global pool or `Ocr::with_threads(n)`. Around them, RapidOCR 1.2.3's
own steps, ported to give its answers: the detector's sizing (Python's
round half to even) and normalisation in float32; DB post-processing - the
threshold, the 2x2 dilation, `findContours` as OpenCV 5.0's Suzuki scanner
runs it from Python (outer borders and holes, the trace's own point order
and OpenCV's output order: the hull starts from it, and with it
minAreaRect's ties and float rounding - one box in 170 came out a pixel off
with the same points in another order), `convexHull` (Sklansky),
`minAreaRect` (rotating calipers), `boxPoints`, the score under
`fillPoly`'s mask (outline lines and edge fill), the unclip (Clipper 6.4.2's
round-join offset, pyclipper's truncation of the corners), the scaling back
(float32 then float64, half to even); the box order (one pass of swaps, as
1.2.3 has it); the crop - `getPerspectiveTransform` (the 8x8 LU solve),
the 3x3 inverse and OpenCV 5.0's new generic bicubic warp (float32
coordinates per row, double per point, the kernel's fused multiply-adds as
its x86 vector path runs them; RapidOCR's boxes are mostly tilted a pixel
or more, so this path is the usual one, not the exception); the
recogniser's batches of six by width / height, resize, normalisation and
CTC decoding, with the score numpy's pairwise mean of the kept steps and a
1e-50.

Checked against RapidOCR's own answers (the Python's onnxruntime 1.29) on
every crop the legacy pipeline reads in the five corpora - 3,021 crops,
2,921 plate crops, 40 focused-read crops, 60 chat regions; 4,823 boxes
(`tests/rapidocr_parity.rs`, data in SCW_PARITY_DATA/ocr; the numbers are
in the commit). Two known differences, neither in the steps ported, each
proven in the test rather than tolerated:
- RapidOCR batches the lines in `np.argsort` order of their width /
  height, and numpy's default sort (vectorised, so CPU-dependent) orders
  equal ratios its own way once there are more than 16; a line's batch sets
  its padding, and so its score - in one line of 4,823, its text (two
  letters, a focused read with 26 lines). The program uses a stable sort;
  the test feeds numpy's own order (rapidocr_order.json, 19 crops) and then
  holds those reads exactly.
- rten and onnxruntime differ in the detector map's last bits (2.5e-5): one
  pixel in the 3,021 crops lands on the other side of the 0.3 threshold
  (0.299968 against 0.300025) and moves a box corner by a pixel. The test
  shows it is that pixel: flipping it gives RapidOCR's boxes exactly.

**Step 2 - built** (`scw_ocr::legacy`). sc_detector.py's reader, as
`watch.py --reader ocr` runs it: the brightness masks (bright, near-white,
red; the haze locator with `haze`; saturated red added only where no box
is), the word boxes (a horizontal dilation, then components with enough
real ink), each shrunk to the ink of all the masks, duplicates dropped; the
name / range pairs; past eight pairs, the ranking by range shape (glyph
count against the crop's own 99th percentile, numpy's interpolation to the
bit); the km gate (`gate`: km_template.npy, five segmentations, numpy's
float32 pairwise sums); `prep_for_ocr` (grey, cubic x3, `normalize` as
OpenCV 5.0's vector convertTo does it - a fused multiply-add in float -
inverted, a 48 px white margin); the range read first and the name only
when the range reads (`RANGE_RE` by hand, with Python's `\d` and `\s`: the
OCR can return fullwidth digits and the ideographic space); the dim-range
retries (`dim_range_retry`, ranked by the gate); the focused read - the
centre crop to the OCR's own detector, its lines paired, a truncated range
re-read from a padded crop, up to three unpaired names near the centre
retried underneath - or through the masks (`focus_mask`); the dual read's
merge; and the auto trigger's monitor-rate pass (`watch.cheap_pass`). The
serial rules now take fullwidth digits as Python's `\d` does (the IRIS
reader produces none, so its reads are unchanged); the damaged-serial rule
and IRIS 2.2's words stay on unless `Options::as_python`.

Checked against sc_detector.py on every frame of the five corpora (298
frames; `tests/legacy_parity.rs`, data in SCW_PARITY_DATA/legacy, made by
tests/fixtures/make_legacy_ref.py): before any OCR, the boxes with and
without the haze locator, the pairs, the range-shape scores, the gate's
scores and the monitor-rate pass with the gate off and on - 2,001 checks;
then for the full read (plain, gate, haze, dim-range retry), the focused
read (direct and through the masks) and the dual read, every crop handed to
the OCR - byte for byte and in order - and the contacts: 3,874 checks. All
the same. The test feeds the pipeline RapidOCR's recorded answer for each
crop, so it holds the pipeline apart from the engine (held on its own in
step 1); with SCW_LEGACY_E2E the port's own OCR reads instead, and 3,870 of the
3,874 agree. The 4 are the focused reads of two frames whose crops hold 39
and 45 lines, where numpy's sort orders equal-shaped lines its own way
(step 1's first known difference): one line scored 0.553 is kept, one
text differs. RapidOCR run with a stable sort gives the port's lines
exactly. (The OCR then costs about a second a frame for a full read,
with the detector at 736 - step 5's first target.)
The reader's own work, without OCR: 73 ms a frame for a full read (92 with
the haze locator), 8 for a focused read through the masks, against about
600 ms for the Python's.

One step is held to OpenCV's own code rather than to what the Python
computes on this machine: the opencv-python wheel hands `prep_for_ocr`'s
cubic enlargement to Intel's IPP, whose last bit depends on the processor
(here its AVX-512 code moved 101 of 15,075 pixels of one crop by one grey
level; the port gives OpenCV's own result exactly). The reference turns IPP
off for that step only. What IPP changes in the Python's reads, measured
(tests/fixtures/ipp_effect.py): 7 of the 298 full reads differ - 5 names
read only with it, 3 only without - and 2 of the 298 focused reads, with
the same names. That is the Python's own noise from one computer to
another, not a difference the port adds.

**Step 3 - built** (`scw_ocr::chat`). chat.py: the chat window's place, a
fixed distance left of screen centre scaled by the height (helmet on; with
the helmet off further left, read only when the helmet-on place finds
nobody - one place's answer, never both), or the region set by hand; the
crop read by the OCR as it is (colour, no preparation); each line's handle
between a known channel tag (with OCR's O/0 and A/4) and the first colon,
`LINE_RE.search` by hand with re's backtracking - the optional closing
bracket tried taken and then not, since it is often read as I, J, 1 or l
and a handle may start with one - and Python's `\s`; channel words and
all-digit handles refused; one line per handle, upper-cased to compare.
Checked against chat.py (`tests/chat_parity.rs`): `handles_in` on 4,013
generated lines (placeholder handles: every tag and its OCR spellings, the
bracket's misreads, Unicode spaces, long and short handles, several tags in
a line) and the place and crop on 12 screen sizes helmet on and off
(fixtures/chat_ops.json, committed) - all the same (swapping the bracket's
two tries makes 167 lines differ); and on every frame of the five corpora
(298, the place worked out from the frame; every tenth also with a region
set by hand - 328 reads, 1,285 handles; data in SCW_PARITY_DATA/chat):
each crop handed to the OCR byte for byte, and fed RapidOCR's lines, the
same handles, lines, scores and place. With the port's own OCR
(SCW_CHAT_E2E) the same handles and lines, scores within 1e-4; about 0.4 s
a crop on all cores. None of the corpora shows the chat helmet off: the
helmet-off place is checked on the frames where the helmet-on one found
nobody (its crop and its read), not on a frame where it finds someone.

**Step 4 - built** (the watcher). `--reader ocr` reads the plates with the
legacy reader (`OcrDetector`): a full read; the focus key reads the centre
(`focus_size`, through the masks with `focus_mask`); the dual key and
`dual_on_read` read both and merge; `gate`, `haze` and `dim_range_retry`
apply; the auto trigger notices contacts with the monitor-rate pass, its
positions the name boxes, as watch.py's run_auto does without IRIS; and
`--debug` reports the OCR stages. `--reader iris` is unchanged, and a saved
`iris+ocr` reads as `iris`, said once a run. The chat key reads the chat
with either reader (`OcrChat`, the region worked out or `chat_region`).
The OCR's models load only when the `ocr` reader or a chat key needs them
(on their own threads - half the processor's, at least two - so the game
keeps the rest); with `ocr` and models that will not load, the watcher
stops; with only chat, the chat key says it cannot read. The settings page
words the reader's choices for this version ("ocr - legacy, for the game's
own HDR", "iris+ocr - reads as iris") and marks the options only the OCR
reader uses; the About page credits PaddleOCR, RapidOCR, OpenCV and
Clipper, with the Apache License's text. Run on the 48 frames of `corpus`
with `--reader ocr`: 24 reads, 8 contacts announced, about 0.6 s a frame;
with `--dual-on-read --debug` the dual reads and the OCR stages, as
designed.

**Step 5 - measured, and kept where it wins** (`examples/legacy_tune.rs`).
The detector's sizing, per use: RapidOCR enlarges every image until its
short side is 736. Scored on test2's answer key (in-game HDR, 30 frames,
three players, masked) and on all 298 corpus frames - frames whose players
read exactly as RapidOCR's sizing, player reads of handles that sizing
reads in three or more frames (likely real), handles read only once
(likely misreads) - on 8 threads:

| full read, plate crops | key: correct / other | reads | of frequent handles | read once | per frame |
|---|---|---|---|---|---|
| enlarged to 736 (RapidOCR) | 51 / 9 | 234 | 178 | 44 | 1.04 s |
| **own size (at most 960)** | 52 / 9 | 237 | 178 | 39 | **0.20 s** |
| enlarged to 480 | 53 / 8 | 236 | 178 | 42 | 0.54 s |
| enlarged to 320 (test2 only) | 50 / 11 | | | | 0.39 s |

| focused read | key | reads | of frequent | read once | per frame |
|---|---|---|---|---|---|
| lines at 736 (RapidOCR) | 28 / 1 | 190 | 131 | 41 | 0.40 s |
| lines at own size | 26 / 3 | 192 | 128 | 48 | 0.21 s |
| **lines at 736, re-read crops at own size** | 28 / 1 | 190 | 132 | 44 | **0.25 s** |

| chat read | handle reads | of frequent | read once | per frame |
|---|---|---|---|---|
| enlarged to 736 (RapidOCR) | 1,164 | 1,114 | 36 | 0.36 s |
| **enlarged to at least 520 px tall** | 1,194 | 1,138 | 34 | **0.27 s** |

So the watcher's OCR (`legacy::Tuned`) reads plate crops - the full read's,
and the focused read's re-reads - with the detector at their own size
(`legacy::PLATE_LIMIT`), the focused read's own lines at 736 as RapidOCR,
and the chat crop enlarged to at least 520 px tall (`chat::CHAT_LIMIT`):
its own height at 1440 lines, so read at its own size on a 1440 or taller
screen (the same answers as no resizing on all 298 frames) and brought up
to the size measured on a smaller one. Every corpus frame is about 1440
tall, so smaller screens are reasoned, not measured. On the 48 frames of
`corpus` the watcher with `--reader ocr` took 8.8 s instead of 28, with
the same 24 reads and 8 contacts announced. Decoding only the characters a
name or range holds (`Ocr::only_chars`) changed no read at any size, so
it is not used. The tests that hold the port to the Python run RapidOCR's
sizing throughout (`&Ocr`).

## The replay tool

```
cargo run --release -p scw-replay -- [options] <frames>...
```

Frames are PNG files, folders, or patterns (`D:/frames/burst_*.png`); bursts
are consecutive frames, `--burst` at a time (the watcher's trigger is not
modelled). `--scan-area`, `--min-votes` and `--listed` (handles that count as
people even when they read as a world label) work as the watcher's own;
`--json` writes one document for comparing; `--iris 2.2|2.1` picks IRIS's
reader (2.2 by default, as the watcher); `--as-python` reads exactly as the
Python does - IRIS 2.1, without the port's deliberate improvements (the line
join, the damaged-serial rule, IRIS 2.2's words). `--help` lists the rest.

## Build and test

```
cargo build --workspace
cargo test --workspace
```

CI (`.github/workflows/rust.yml`) runs format, lint (warnings are errors) and
tests on Windows and Ubuntu for every push to `main` and `rust-port`, and
for pull requests into them. A `v*` tag builds the release
(`.github/workflows/release.yml`): the Windows zip and the Linux tar.gz, as
a draft release.

**The Python program left the repository at 0.4.0** (the first Rust
release); it is in the `v0.3.0` tag and in the history. Nothing built or
tested here needs it. The fixture generators (`crates/*/tests/fixtures/
make_*.py`) recorded the references from it and import it from the
repository root: to run one again, bring it back in a scratch checkout -
`git restore --source v0.3.0 -- '*.py' requirements.txt` - with the dev
tree's Python environment.

## Data that never enters the repository

Real game frames, the reference readings made from them and copies of real
databases name real players. They stay on the machine they were made on.
Tests that need them read a folder from the `SCW_PARITY_DATA` environment
variable and skip themselves when it is not set, so CI and a fresh clone run
everything else. Fixtures in the repository are synthetic.

What the folder holds:

| Folder | What | Used by |
|---|---|---|
| `iris-golden/` | IRIS's own readings: the bench harness's `--golden` output, crops as PNG plus `golden.json` | `tests/iris_golden.rs` |
| `iris-detect/` | `frames.txt` (one PNG frame per line; relative paths from this folder) and `out/` - IRIS's own finder output, the bench harness's `det_{whole,app}_{dump,read}.json` | `tests/iris_detect_golden.rs` |
| `iris-detect/bandjoin/` | the same two for the bench with IRIS 2.1's BandJoin patched in and on (`IRIS_BANDJOIN=1`), on 304 frames | `tests/iris_detect_golden.rs` (`iris_reference_line_join`) |
| `iris22/out/` | IRIS 2.2's own reads of the `iris-detect/frames.txt` frames: the iris22_bench's `frames` output, `<n>.whole.json` and `<n>.iris.json` | `tests/pixel_golden.rs` (`real_frames_read_as_iris_reads_them`) |
| `iris23/` | IRIS 2.3's looks of the `mining/frames` frames: read by no test since 2.4 replaced the reader | - |
| `iris24/` | `looks.txt`, `looks_wide.txt` (the `mining/frames` frames, IRIS's tracking boundary and the middle half), `crops.txt` (pins and ends on them) and `track/*.txt` (mining/track's clips), with IRIS 2.4's answers: the iris24_bench's `looks`, `crops` and `track` output (`track/out/`) | `tests/signal_golden.rs` (`real_*`, `tracker_follows_real_clips_as_iris_does`) |
| `replay/` | `*.json`: `reference.py --frames-list iris-detect/frames.txt [options]` output, one file per configuration | `crates/scw-replay/tests/replay_reference.rs` |

```
SCW_PARITY_DATA=/path/to/parity-data cargo test --release -- --nocapture
```

To work on another machine with it, copy the folder there by hand or from
the owner's private copy - never through this repository. Every list in it
names its frames relative to the list's own folder (the chat and legacy
tests take a relative line from there too, as the others always did), so
the folder works wherever it is put, on Windows or Linux; frames the lists
name that lived elsewhere sit in its `dev-frames/`.

## How the structure changes

The port is when the app gets cleaned up, in this order:

1. **Parity first.** A stage gives the reference's bytes before anything about
   it is improved. Then improvements come one at a time, each measured on the
   corpus - a reader that quietly reads differently attaches the wrong name to
   a real person.
2. **Pure core crates.** `scw-vision` (and later the mining reader and the
   store's rules) make no OS calls and keep no globals: a frame and a settings
   value in, typed results out. The Python reader reads module-level switches
   (`sd.KM_GATE_ENABLED`, `sd.RED_SAT_ENABLED`, ...); here every tunable is a
   field of a settings struct passed in.
3. **One process, one owner per job.** Capture, reading, voting, the store,
   audio and the page are supervised tasks joined by typed channels - no file
   polling, no restart flag, no rate-limit table shared through a database.
4. **Live settings.** One typed structure, changed in place and pushed to the
   tasks that use it; only what must rebuild (say, the capture after a monitor
   change) does.
5. **One RSI client.** One rate limiter in memory, and a question asked twice
   at once is answered once.
6. **The page keeps its JSON API**, so the files in `ui/` work unchanged, and
   receives what changed rather than the whole state after every write.
7. **People's data carries across.** The three SQLite files and their
   migrations, the JSON settings files, share zips and audit images stay
   readable by both versions.
8. **Platforms behind interfaces.** Windows: DXGI capture (HDR converted on the
   GPU), GetAsyncKeyState and winmm. Linux: the screen-sharing portal over
   PipeWire, evdev, speech-dispatcher, a layer-shell overlay on KDE.

## Layout

```
crates/scw-vision    image functions (cv); IRIS 2.1's reader, finder and plate reads (iris);
                     IRIS 2.2's networks and plate reads (pixel); name classifier and
                     burst vote (names); frames to contacts (pipeline)
crates/scw-capture   frame sources: the Windows desktop (8-bit or HDR float), saved frames
crates/scw-input     key and joystick bindings, and the Windows state readers
crates/scw-store     the JSON config files, report flags, sc-watch.db, watchlist.db,
                     sharing with org mates, frame and audit housekeeping, settings
crates/scw-rsi       player and org lookup (SENTRY, starcitizen-api.com) and rsi_cache.db
crates/scw-watch     the watcher (watch.py) and the sc-watch-watcher program: tracking, announcing, lookups, audits, logs, the session
crates/scw-ui        the page's server (ui_server.py) and the sc-watch-ui program; the page is ui/, built in
crates/scw-app       sc-watch: the watcher and the page in one process
crates/scw-audio     what alerts say, the tones, audio.json, and the alert player
crates/scw-replay    saved frames through the pipeline, as text or JSON
```

Planned beside it: `scw-mining` and `scw-overlay`, joining `sc-watch`.

Licence: GPL-3.0-or-later, as the rest of sc-watch. The IRIS reader and the
mining overlay are ported from IRIS (github.com/Niteb1rd/IRIS, GPL-3.0).
