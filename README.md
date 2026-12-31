# sc-watch

Reads player handles off the Star Citizen flight HUD after a ping, checks them
against a local reputation database and RSI org data, announces them by audio,
and shows them as tiles in a local web page.

Windows and Linux.

**[Download the latest release](../../releases/latest)**

---

## New in 0.7.0

**"Can I break it" fills itself in on SC Watch MFD.** With the
[mining overlay](#the-mining-overlay) on and
[SC Watch MFD](https://github.com/SC-Watch/sc-watch-mfd) 0.10.0 or later
running, sc-watch also reads the mining HUD's results panel - the rock's name,
mass, resistance and instability - and, in ships with one laser, the laser and
its modules. The MFD says from that whether your laser breaks the rock. Nothing
to type and nothing to set, and without the MFD none of it runs.

**The rocks of Nyx I have names.** They show about half the usual signal: gold
is 1,782 there and 3,585 anywhere else. Where one rock here shows what two show
there, the label says both: "Copper 1x / 2x".

Both are what SC-Watch Mining Overlay 0.4.0 does, so it no longer matters which
of the two you run.

## New in 0.6.2

**A picked name stays in the audit box.** The window is drawn again whenever
new reads come in, and that emptied the box between picking a name and
pressing **confirm**. What you picked or typed now stays, and a click no
longer gets lost when new reads arrive in the middle of it.

**The chat key no longer misses a quick press.** With the always-on trigger it
was only looked at between reads, and each new contact's read takes a second:
in a busy place a tap was missed more often than not. It is listened to all
the time now, and a press during a read reads the chat right after it. If the
key is on a joystick whose number is not there, the console says so, and the
session log names the sticks.

**Less junk among the names**, tuned on twelve sessions' logs (37,731 reads):

- An abandoned ship's serial that lost its first letter, or has a strange
  sign before it, is a serial, not a player.
- A label read only in part - `WRECKA`, `ORIGI` - is no contact when one frame
  alone read it so. A player really called that is read alike by two frames,
  and stays.
- `_STARWEAVER` or `TARWEAVER`, read by one frame, is `STARWEAVER` when that
  name has been read well three times this session.
- A name cut short just before the whole name was read becomes a sighting of
  the whole name, and leaves the audit queue.

Run over those logs again, that raises half the audits, 176 instead of 352, and
every name read well is still there. A handle on one of your own lists always counts as a
player.

## New in 0.6.1

**The OCR reader's settings have a tab of their own**, **Settings → OCR
reader**, which is there only while **Name reader** is `ocr`. Reading the chat
uses OCR too, needs none of them, and works with either name reader.

## New in 0.6.0

**A key for the always-on reading.** Set **Always-on key** (**Settings →
Capture**) and each press starts or stops it while you play: sc-watch says
"tracking on" or "tracking off", and the page's header shows which it is. Off,
nothing on the screen is looked at until you press the read key. **Trigger**
says which of the two it starts with. The mining overlay's key is caught the
same way now: a quick tap counts whatever sc-watch is busy with.

**Clearing the audit queue.** **select** on a player's tile and **clear
selected**, or **clear all** in one go - after a second click, because the
saved pictures go with them. As with *dismiss*, the players' records stay as
they were.

**Fewer settings.** The options that only the old OCR name reader has are shown
only while **Name reader** is `ocr`, and **OpenCV threads**, which did nothing
any more, is gone from the page. With IRIS, the default, the focused key (`9`)
and the wide + centre key are no longer listened to: they did a normal read,
which is what the read key is for. Your saved settings are kept.

## New in 0.5.1

**The scan number on another screen.** While the
[mining overlay](#the-mining-overlay) runs,
[SC Watch MFD](https://github.com/SC-Watch/sc-watch-mfd) 0.7.0 or later gets
the number it reads, and shows what is in the rock on its MINING page.

## New in 0.5.0

**IRIS 2.4's mining reader.** The mining overlay now reads the scanner
with the two networks [IRIS](https://github.com/Niteb1rd/IRIS) 2.4.0
ships: one finds each signal's map pin and where its number ends, one
reads the number, straightened where the HUD tilts. It follows the signal
up to 40 times a second and reads it up to 20 times, as IRIS does at its
normal CPU use; **Mining CPU use** (`high`, `ultra`) asks for more. While
the number is lost the label stays where it was instead of chasing a
wrong box. **Mining reads a second** is gone, and the search area is 440
px wide by default, as IRIS's: a settings file from 0.4 that still has the
old default, 300, gets the new one.

## New in 0.4.1

**Linux: runs on more systems.** 0.4.0's Linux programs needed glibc 2.43
(Ubuntu 26.04, Fedora 44 and newer) and did not start on older systems such
as Ubuntu 24.04 or SteamOS. 0.4.1 needs glibc 2.39 or newer.

**A module of [SC All-In-One](https://github.com/SC-Watch/SC-All-In-One-Tool).**
It can install, update, start and stop sc-watch from its own window: sc-watch
stops cleanly when the file named in `SCW_STOP_FILE` appears, and no longer
waits for Enter after an error when there is no terminal to press it in.

## New in 0.4.0

**The same tool, rewritten in Rust.** One program, `sc-watch`, runs the
watcher and its page together - no Python, nothing to install. It reads
the same data as 0.3.0: copy your `data` folder across, as in
[Upgrading](#upgrading). Where it does what 0.3.0 did, it was checked
against 0.3.0 on real recorded sessions and reads them the same.

**Linux.** A build for Linux sits beside the Windows one: screen capture
through the desktop's own screen sharing on Wayland (KDE Plasma asks once
which screen to share) or straight from X11, joysticks as they are,
keyboard keys after a one-time setup from the page, speech through
speech-dispatcher, and the mining overlay on KDE Plasma, Sway and Hyprland.
See [Linux](#linux).

**IRIS 2.2's name reader, by default.** Two small networks from
[IRIS](https://github.com/Niteb1rd/IRIS) 2.2.0 - one finds each name plate
and its rows, one reads a whole row. 0.3.0's letter reader is a setting away
(**Settings → IRIS reader → IRIS reader version** `2.1`), and the OCR reader
remains for Star Citizen's own HDR option (**Name reader** `ocr`).

**The mining overlay** (off until you turn it on): scan a rock and a label
under the signal says what it is - "Hephaestanite 4x" - from IRIS 2.3.0's
mining reader, kept under the signal as your head turns. See
[The mining overlay](#the-mining-overlay).

Also:

- **Short reads are completed.** About one read in twenty stops early in a
  name. A short read now becomes the whole name when a read confirmed that
  name in the last five minutes - unless the short name is somebody's own:
  on your lists, or an account RSI confirmed. **Settings → Name reads**.
- **The chat key works with the always-on trigger** too.
- **Saving a setting the watcher reads restarts it by itself.**

Gone: the `iris+ocr` reader (a saved `iris+ocr` reads as `iris`), the Python
version's command-line tools, whose jobs the page does, and
`--check-resolution`.

## New in 0.3.0

**A much faster name reader, now the default.** sc-watch reads plates with
the nameplate finder and per-letter reader of
[IRIS](https://github.com/Niteb1rd/IRIS) (GPL-3.0, ported to Python - see
[Licence](#licence)): a small network trained on the HUD font, one letter at
a time. In game it reads a frame in under a fifth of a second, where the OCR
reader of earlier versions took about a second. **Settings → Detection →
Name reader**:

- `iris` (the default) - IRIS alone. The focus and wide + centre keys do a
  normal read with it: they exist to work around OCR's limits.
- `iris+ocr` - IRIS, with OCR reading the plates IRIS is unsure of.
- `ocr` - the reader every earlier version used.

On a set of test frames with the game's HDR option off, IRIS read every name
the OCR reader did, and more. In a busy cockpit - the heading tape and pitch
ladder crossing plates, labels stacked together - its finder skipped about
half the plates OCR read. If that is how you fly and you miss people you can
see, set **Name reader** to `ocr`.

**HDR works.** With Windows HDR on, every earlier version captured a blown-out
picture: the copy Windows gives capture tools treats 80 nits as white.
sc-watch now captures the HDR picture itself and converts it back to the
game's own image (**HDR capture**, on by default). NVIDIA RTX HDR works with
it. What to set is in [HDR: what to set](#5-hdr-what-to-set).

**Always-on mode is practical.** Trigger `auto` with the IRIS reader scans
every frame for new contacts and reads each one as it appears - about one CPU
core while playing, and no frame-rate cost we could measure on a machine
where the game was limited by its graphics card. It waits half a second
before reading a new contact (**Always-on read delay**), because the HUD
types a new name in letter by letter.

Also:

- **A misread no longer keeps a real player's history.** If a misread was
  stored first, later clean reads of the real name were filed under it, and
  its audit never closed. Now, when one spelling is a real account and the
  other is not, the real one keeps everything - whichever came first - and
  the misread's audit closes. Two real accounts that look alike stay apart,
  as before.
- **Moons, planets, stars, creatures, minerals and plants** that the HUD
  labels over a distance line are no longer reported or looked up (a word
  list from IRIS). Someone on your own lists - a report, a watchlist, a
  flagged org's roster - with one of those words as a handle still is.
- **Red player labels with HDR off** are found by the OCR reader again:
  without HDR their red text never got bright enough for its brightness rule,
  so a red - hostile - contact was simply not seen. The IRIS reader always
  saw them.
- **SENTRY can now say an account does not exist**, so misreads are caught
  without an API key - see [The API key](#the-api-key-and-what-you-get-without-one).
- **The reports view:** the header's reports count opens every reported
  player - yours and your org mates', including people you have never met -
  and the contacts grid shows only people the watcher has actually seen.
- **OpenCV threads** (Detection, advanced): image work is capped at 2 CPU
  threads - with the game running, more only competed with it for cores.

**Upgrading from 0.2.x:** copy your `data` folder into the new one, as in
[Upgrading](#upgrading). Your settings carry over and the new ones start at
their defaults - so the IRIS reader is on. For the old behaviour, set
**Name reader** to `ocr`.

## New in 0.2.3

Fixed:

- **Chat reads found nobody with your helmet off.** Taking the helmet off
  moves the chat window a little to the left - with it on, a pitch indicator
  sits beside the chat and pushes it right - and the reader looked only where
  it sits with the helmet on, so it cut the `[GLOBAL]` tag off every line and
  read nothing, though the tone played. It now looks where chat sits with the
  helmet on and, only if that finds nobody, where it sits with it off. With
  the helmet on, nothing changes.
- A chat read that finds nobody now says so in the session log, and says it
  looked in both places - an empty read used to leave no trace there.

**Upgrading from 0.2.2:** copy your `data` folder into the new one, as in
[Upgrading](#upgrading).

## New in 0.2.2

Fixed:

- **Misreads shown as real players with no org.** For a handle it does not
  know yet, SENTRY can answer at first with a placeholder - no enlistment
  date, no record, no orgs - while it checks RSI. sc-watch took that as a real
  player, kept it for 30 days and never flagged it as a misread. Placeholders
  are no longer taken as players, and any already stored are cleared the first
  time 0.2.2 starts, so those contacts are looked up again.
- **Accounts RSI no longer has** were shown as current players from SENTRY's
  last copy. They are not counted as current accounts any more.

Kinder to SENTRY, following its published guidelines:

- When it says it is busy, sc-watch waits as long as it asks, as it already
  did when it said "too many requests" - and adds a few random seconds to every
  wait, so it never comes back on the dot.
- A short "too many requests" now pauses every request for that wait, instead
  of retrying a lighter request straight away.
- The watcher and the page now share one pace, so between them they stay
  inside the requests a minute SENTRY allows one address.

**Upgrading from 0.2.1:** copy your `data` folder into the new one, as in
[Upgrading](#upgrading).

## New in 0.2.1

**The Piracy and Smuggling flags no longer need starcitizen-api.com.** SENTRY
now gives each org's declared focus, so they work without an API key - and
without a service that has been failing about half the time.

Fixed:

- **"HTTP 500" errors that stayed after retrying.** They came from
  starcitizen-api.com, asked as a fallback while SENTRY was still reading an
  org. Tiles now name the service that failed, and say when SENTRY is still
  reading an org.
- **Every lookup failing for an hour at a time.** SENTRY limits how many
  players it fetches from RSI on the spot - anyone it does not have yet, which
  includes every misread. Hitting that limit used to switch SENTRY off
  entirely, so every lookup fell to starcitizen-api.com. Now only those
  fetches wait, and players SENTRY already has are answered as normal. See
  [When a lookup fails](#when-a-lookup-fails).
- **A flagged org's title stayed blank** if SENTRY had not read the org's
  focus yet when you flagged it. The name is now taken either way, and orgs
  already flagged without one are named in the background.
- **Without a key, correcting a misread in an audit** warned that both names
  were real accounts. A name nobody can check is now treated as unchecked, not
  as real.
- **Renamed handles.** Asked about a handle somebody has since renamed away
  from, SENTRY answers with that person's new profile; that answer is no longer
  filed under the old handle.

New:

- **Tiles finish themselves.** A profile waiting on an org's focus, or a
  contact whose lookup failed, is checked again in the background - every 10
  minutes at first, then less often - instead of waiting until you meet that
  player again. What it finds shows on the tile; it is not spoken.
- **Old profiles are refreshed through SENTRY**, which reads RSI again, rather
  than being sent to the other service.
- **About half the requests to SENTRY.** The same question asked twice in a
  few seconds is answered once, lookups from the page share one pace, and the
  clean-up jobs no longer spend SENTRY's hourly allowance: *Remove handles with
  no RSI account* never asks it to fetch the misreads it is looking for, and
  *Look up contacts that were never checked* does 60 a run.
- **A log of what was asked of SENTRY**, for working out lookup problems. No
  names in it - see [Where your data lives](#where-your-data-lives).

Without a key, an org you have not seen before still gets no **Syndicate**
mark - that comes from starcitizen-api.com. See
[The API key](#the-api-key-and-what-you-get-without-one).

**Upgrading from 0.2.0:** copy your `data` folder into the new one, as in
[Upgrading](#upgrading).

## New in 0.2.0

**Coming from 0.1.x? Read [Upgrading](#upgrading) first.** Your data is not
where this version keeps it, and sc-watch will look empty until you bring it
over. Nothing of yours has been deleted.

Fixed - worth knowing if 0.1.x seemed broken:

- **Spoken alerts only ever said the first line of a session.** Every alert
  after it was silent, which looked like a sound problem on your end. They are
  all spoken now.
- **Restart the watcher** closed it in the downloaded build instead of
  restarting it.
- **Audit pictures never showed** in the downloaded build, and the audit
  **dismiss** button did nothing.
- **Flagged orgs held about a quarter of their members**: member lists stopped
  after the first page.
- Two requests arriving at once could show a stranger as watch-listed.
- Two chat-reading bugs: where the chat box was looked for, and how a line's
  channel tag was split from the name.

New:

- **One zip, no installer.** Everything, your data included, lives in the
  folder you unpack. See [Install](#install).
- **[Shared watchlists](#shared-watchlists-1)**, kept apart from your own
  records - and one list comes with the tool.
- **An Orgs tab** for flagged orgs: the member list, the members who have left
  (still flagged), and members you add by hand because the public roster
  hides them. See [Flagging an org](#flagging-an-org).
- **An API key is now optional.** Lookups go through SENTRY first, which also
  shows the other orgs a player belongs to. See
  [The API key](#the-api-key-and-what-you-get-without-one).
- **[Sharing with your org](#sharing-with-your-org)**: swap reports, flagged
  orgs and hand-added members with an org mate, and remove everything of
  theirs in one click.
- **Spoken alerts you can reword or switch off**, line by line. See
  [Audio](#audio).
- Your own report reasons; filling in an org's focus or an account's age when
  a lookup could not get it; a **to audit** view; lookups that run on the tile
  instead of in a window; one-click support bundles.

Removed: the *Read ONLY the centre, every time* setting. Bind the centre-read
key instead - it does the same thing when you want it.

---

## Quick start

1. Download **sc-watch-x.y.z-windows-x86_64.zip** from the releases page
   and unpack it anywhere you can write to. (Linux: see [Linux](#linux).)
2. In Star Citizen's graphics options, **turn chromatic aberration off**. This
   is not optional. With it on the reader gets roughly one label in ten.
3. Run **sc-watch.exe**. A console window opens and a browser tab appears. In
   game, ping, then press **`0`**.

Contacts appear as tiles within a second or two and are read out loud.

If nothing appears, skip to [When it reads nothing](#when-it-reads-nothing).
Nine times out of ten it is chromatic aberration.

---

## Is this safe to run?

It is read-only and entirely out-of-process:

- It captures the desktop through **DXGI Desktop Duplication**, the same API a
  screen recorder uses (on Linux, the desktop's screen sharing, or X11). It
  never reads or writes the game's memory, and it **never opens or inspects
  the game's process** at all.
- Nothing is injected into the render pipeline. The **mining overlay**, off
  unless you turn it on, is a separate click-through window above the game,
  like any desktop widget.
- It **sends no input**. Keys are read with `GetAsyncKeyState`, which polls
  what is already held (on Linux the same question is asked of each input
  device, opened read-only). No hook is installed and no keystroke is
  swallowed, so the game receives everything you press exactly as you pressed
  it.
- Joysticks are read through the legacy **winmm** API, which is also polling.

Overlays that inject into the render pipeline and tools that synthesise input
are what anti-cheat systems care about. This does neither. It is a screen
reader that happens to be pointed at a game.

Not affiliated with or endorsed by Cloud Imperium Games.

---

## Install

One download, no installer. The zip is the whole program, built in Rust:
the OCR models and IRIS's networks are built into it. Nothing is written
outside the folder you unpack it into, except the scan number while the
[mining overlay](#the-mining-overlay) runs.

### Unpack and run

1. Download **sc-watch-x.y.z-windows-x86_64.zip**.
2. **Right-click the zip, choose Properties, tick Unblock**, then Apply.
   Windows marks downloaded files and will otherwise complain when you run the
   executables.
3. Extract it somewhere you can write to. `D:\Games\sc-watch` is fine.
   **Do not extract into `C:\Program Files`**, which is read-only for normal
   accounts.
4. Run **`sc-watch.exe`**. A console window opens and a browser tab appears.
   Closing that window stops sc-watch.

Windows may warn about an unrecognised publisher. That is because the build is
not code-signed, which costs money and a registered organisation. Choose
**More info**, then **Run anyway**.

**Everything lives in that one folder.** Your database, settings and
screenshots go in `data\` beside the executables, so the whole installation is
one directory you can move, back up, or zip and send to someone. That is what
the file named **`portable.txt`** in the folder does.

Delete `portable.txt` and your data goes to `%LOCALAPPDATA%\sc-watch` instead,
which is worth doing if you would rather unpack a new version over the old
folder without thinking about it. Either way:

```
sc-watch.exe --where
```

prints exactly where the program and your data are.

### Linux

**sc-watch-x.y.z-linux-x86_64.tar.gz** is the same program for Linux. Unpack
it in your home folder (not on a Windows drive: that keeps no "may run" flag)
and double-click **sc-watch**, or run `./sc-watch` in a terminal. It needs
nothing installed beyond the system's C library, and works the same on
Bazzite and other immutable systems. The `README.txt` in the folder covers it
all; in short:

- **The screen.** On a Wayland desktop (KDE Plasma's default) the desktop asks
  once which screen to share - pick the one the game is on - and shares the
  same one from then on. **Settings → Maintenance → Share a different
  screen** makes it ask again. A game on X11 is read straight from X11.
- **HDR.** Nothing to set: with HDR on, KDE converts the screen to SDR itself
  before sharing it. The start-up lines say whether KDE has HDR on.
- **Keys.** Joystick buttons work as they are. Keyboard keys need your user in
  the `input` group, because Linux lets only that group read keyboards:
  **Settings → Maintenance → Let sc-watch read keyboard keys** sets it up
  through the desktop's own password dialog, then log out and back in. Being
  in the group lets any program you run read keystrokes.
- **Speech** goes through speech-dispatcher (`spd-say`); without it the tones
  still play, and the start-up lines say so.

### From source

For anyone who wants to read or change the code. Rust (stable), then:

```
cargo build --release -p scw-app -p scw-watch -p scw-ui
target/release/sc-watch
```

`sc-watch` is the watcher and the page together; `sc-watch-watcher` and
`sc-watch-ui` run each alone. Run from source and everything stays in your
user profile's data folder (`sc-watch --where` says where), unless a
`portable.txt` sits beside the program. How the Rust version was checked
against the Python one, and everything else about the code, is in
[PORT.md](PORT.md).

### Upgrading

**From 0.1.x.** Every 0.1.x build kept your data in `%LOCALAPPDATA%\sc-watch`;
this version keeps it in the `data` folder beside the program. Until you bring
it over, sc-watch opens an empty database - and says so at the top of the page
and in the watcher window. The old data is untouched.

1. Close sc-watch.
2. If you installed 0.1.x with its setup program, uninstall it (Windows
   Settings, Apps). **When it asks whether to delete your data, answer No.**
3. Unpack the new zip. In the new folder, make a folder called **`data`** if
   there is not one already.
4. Paste `%LOCALAPPDATA%\sc-watch` into Explorer's address bar, and **copy**
   everything in it into that `data` folder. Copy rather than move: the old
   folder is your backup until you are happy.
5. Run **`sc-watch.exe`**. Your contacts are back, and the note goes away.

Or skip the copy: delete `portable.txt` from the new folder and it goes on
using `%LOCALAPPDATA%\sc-watch`, as 0.1.x did.

**From 0.2.0 on - 0.3.0 to 0.5.0 included.** Close sc-watch, unpack the new
zip somewhere, and copy your **`data`** folder into it. Nothing else in the
folder is yours. 0.4.0 is a new program in Rust, and it reads the same data:
your database, reports, lists, settings and audits all come across.

Your database is upgraded in place the first time the new version opens it.
Older databases keep working; nothing is dropped, and anything new is added
around what is already there.

If you deleted `portable.txt` and your data lives in `%LOCALAPPDATA%\sc-watch`
instead, there is nothing to copy - unpack the new zip and run it.

---

## Before it will read anything

Five things decide whether this works, and most of them are settings in the
game or what is on your screen rather than anything in this tool.

### 1. Turn chromatic aberration OFF

Star Citizen, Options, Graphics. This one is close to non-negotiable.

Chromatic aberration splits every bright edge into red and blue fringes. HUD
text is thin and bright, so the effect lands squarely on the glyphs and the
recogniser stops committing to them. With it on, expect roughly **one label in
ten**. With it off, expect nearly all of them.

If you change one thing, change this.

### 2. Turn the debug overlay off

If you have ever typed `r_displayInfo 2` in the console, set it back:

```
r_displayInfo 0
```

The overlay is bright text in the corner of the screen. It is not fatal, but it
eats about **a third of the per-frame reading budget** on text that is not a
contact, and that budget is what decides whether the ship you are actually
pointing at gets read before the burst ends.

### 3. Do not let other HUD elements sit on top of names

This is the one people do not think of.

The reader finds a contact by locating a bright **name** and pairing it with
the bright **range line directly beneath it**, centred within a few pixels. It
then reads only those two small crops.

When another bright thing overlaps that pair, three things go wrong:

- **The pair merges.** A name sitting over a fuel gauge or a mission marker
  merges into one blob during segmentation, and the blob is the wrong shape, so
  it is discarded. A real case: a handle overlapping the H-FUEL readout came
  back as `2.0kga`, which is neither the name nor the range.
- **The range line is captured by the wrong thing.** If a brighter horizontal
  element sits where the range should be, the name pairs with that instead and
  the contact is thrown out for having an implausible range.
- **The name is truncated.** A cockpit strut or a bracket crossing the first
  letter loses it. `KEPSS` becomes `EPSS`, which is then a different person as
  far as any database is concerned.

**What to do:** if a contact is not being read, yaw a few degrees so its label
sits over empty space, and press the key again. Contacts against open sky or
dark space read best. Labels near the middle of the screen, over the cockpit
frame or over the MFDs, are the worst case.

The centre-read key (**`9`** by default) helps here for a different reason: it
reads only the middle of the screen, so it spends its whole budget on whatever
you are pointing at rather than competing with twenty other labels. That is
the OCR reader only; the IRIS reader (the default) has no such key.

**This matters even more with the IRIS reader.** Its finder wants a plate
standing clear of other text, and in a cockpit full of HUD - the heading tape
across a plate, the pitch ladder beside it, labels stacked together - it
skipped about half the plates the OCR reader read. If that is how you fly and
you miss people you can see, set **Name reader** to `ocr`.

### 4. Watch out for bright backgrounds

The OCR reader finds text by **brightness**, not by colour. That choice is
deliberate, because a hostile label is red and a friendly one is cyan and one
brightness rule sees both. The cost is that it needs the label to be brighter
than what is behind it. The IRIS reader looks at colour and contrast as well,
but it too needs the label to stand out from what is behind it.

Against a bright background the label stops standing out. Measured on a real
frame of a contact in front of a sunlit planet: the label peaked just below the
threshold and **not one pixel of it** registered, so nothing was found at all.
The same handle against dark space reads perfectly.

Worst cases, in rough order:

- Flying toward the sun, or with the sun just off-screen creating glare
- Atmospheric flight in daylight, especially in haze
- A bright planet surface filling the view
- Station interiors with lots of white surfaces

**What to do:** put the contact against sky or space if you can, and try again.
If you fly in daylight often with the OCR reader, turn on **Haze locator** in
its settings, an extra pass for washed-out scenes.

### The limitation this creates, stated plainly

This tool cannot see a label that does not stand out from its background, and
lowering the threshold to catch dim labels does not work. That has been
measured: dropping the brightness floor lost four real detections and removed
no junk, because a lower floor merges nearby glyphs into blobs that the size
filter then throws away.

So there will always be contacts it misses. **Missing a contact is the failure
mode this tool is built to accept.** The alternative, a lower bar that invents
names, is far worse, because an invented name attached to a reputation is a
claim about a real person that nobody made.

If it misses one, ping again from a slightly different angle.

### 5. HDR: what to set

Two different switches are called HDR, and they do different things to this
tool.

**Star Citizen's own HDR option: keep it OFF.** With it on, the game draws a
glow around HUD text and the letters bleed into each other - the "halo"
round names. The IRIS reader misses most plates, and the OCR reader does
worse too. The glow is drawn by the game itself, so nothing on the capture
side can undo it.

**Windows HDR** (Windows Settings → System → Display → Use HDR): **fine,
with HDR capture.** The copy of the screen Windows hands to capture tools
treats 80 nits as white. So with Windows HDR on, every earlier sc-watch got a
blown-out picture: bright scenes flat white, and HUD text solid white inside
a halo of its own glow, misread. **HDR capture** (Capture settings, `auto` by
default) reads the HDR picture itself and converts it back to exactly what
the game drew, at your SDR white level. The watcher window says
**HDR capture** at startup when it is in use. It costs about 40 ms of CPU a
frame at 5120x1440. If it cannot start, the watcher says so and uses the
ordinary capture, with a warning to turn Windows HDR off.

**NVIDIA RTX HDR: works.** It turns the game's normal picture into HDR in the
driver, without the game's own glow, and it needs Windows HDR on - so it
needs HDR capture, which is on by default. In our test the converted frames
were as crisp as with HDR off, and misreads were about half those of the
old, blown-out capture.

So, either:

- **everything SDR**: Windows HDR off for the game's screen and the game's own
  HDR off - the simplest; or
- **RTX HDR**: Windows HDR on, the game's own HDR off, HDR capture on `auto`.

Not: the game's own HDR option on, whatever else is set.

---

## The API key, and what you get without one

sc-watch looks players up through two services. **SENTRY** is asked first: it
needs no key, answers in a fraction of a second for most players, lists every
org someone is in - including the side-orgs that never show on a profile - and
gives each org's declared focus. **starcitizen-api.com** is a fallback for
anything SENTRY cannot answer, and it needs a free key.

**Without a key** you still get which orgs someone is in (all of them), each
org's focus - the **Piracy** and **Smuggling** flags - whether any is one you
have flagged, how old the account is, and the check that refuses to merge
`SLIVER` and `5LIVER` because both are real accounts - all from SENTRY.

And whether a name is a real account at all: when SENTRY has not heard of
someone it checks RSI, and sc-watch asks again after 30 seconds, 90 seconds
and 4 minutes. A name RSI has no account for is then marked as a misread for
you to correct - with or without a key.

**A key adds two things:**

- **The Syndicate mark on orgs you have not seen before.** It comes from an
  org's type, which SENTRY does not carry. sc-watch asks starcitizen-api.com
  for it when it can, and never waits on it.
- **A fallback** when SENTRY is down or busy, or is still checking someone -
  the answer comes at once instead of after SENTRY's check.

If SENTRY's copy of a player is out of date, sc-watch asks SENTRY to read RSI
again rather than going elsewhere: **try now** on a tile waits up to half a
minute for that, and the watcher picks up the new copy on its next try.

The choice between the two is **Settings → RSI lookups → Lookup source**:
`sentry` (the default) or `sci` for starcitizen-api.com only.

### Getting one

1. Go to **starcitizen-api.com** and register. The free tier is enough.
2. Copy your key.
3. Paste it into **Settings → RSI lookups** in the web UI and press **save
   key**. Without a key, the UI shows the same box in a notice at the top.
4. Restart the watcher - the button appears once the key is saved.

The UI saves it for you as `sc_api_key.txt` in your data folder. To do that by
hand instead: `sc-watch.exe --where` prints the folder, and the file holds just
the key on one line - no quotes, no `KEY=` prefix, and watch that Explorer does
not make it `sc_api_key.txt.txt`. An environment variable named `SC_API_KEY`
also works, and wins over the file.

Without a key, the watcher's console says so at startup, lists what you are
missing, and prints the exact path of the file for your install.

**Confirm it worked:** after the restart, the notice about a missing key is
gone from the top of the page and from the watcher window. A handle SENTRY has
not heard of is then answered at once, rather than after SENTRY's own check.

The key is stored in plain text on your machine and is sent only to
starcitizen-api.com.

---

## Using it day to day

Ping, then press the read key. That is the loop.

| key | what it does |
|---|---|
| `0` | read the whole screen |
| off | start or stop the always-on reading, which reads each new contact by itself (**Always-on key**) |
| off | read the chat window and list who is talking (**Chat read key**) |

All of them are rebindable, including to joystick buttons and combinations.
With the OCR reader there is a fourth, `9`: read only the centre, for whoever
you are pointing at.

**The web UI** is at `http://127.0.0.1:8731`. Each contact is a tile. Click one
to open its window, where you can flag them, add a reason, correct a misread,
mark it as not-a-player, or look up the profile.

**Amber digits** in a handle mean two readings disagreed on that character and
the tool has not yet confirmed which is right. Once enough sightings agree, or
you confirm it by eye, the tinting stops.

**The audit queue**, counted in the header, is reads the tool is unsure about.
Opening one shows you the actual cropped pixels it read, so you can say what
the label really said. This is the single most useful thing you can do for
accuracy. To empty the queue, pick players with **select** and press **clear
selected**, or press **clear all** twice: the reads and their pictures go, the
players' records stay as they were.

---

## Settings reference

Everything below is in the **Settings** tab of the web UI, and the names here
match the labels you see on screen exactly. Advanced settings are hidden until
you tick **Show advanced settings**, and they are hidden because the defaults
were measured and are usually right.

Most Capture and Detection settings are read when the watcher starts, so
saving one restarts the watcher by itself - the page says so. There is also a
**Restart watcher** button in Maintenance.

The options that only the old OCR name reader has are in a tab of their own,
[OCR reader](#ocr-reader), which is there only while **Name reader** is `ocr`.

### Capture

*What starts a read, and how much of the screen it looks at.*

| setting | default | what it does |
|---|---|---|
| **Trigger** | `key` | `key` reads when you press the key. `auto` scans every frame and reads each new contact as it appears. With the IRIS reader that is about one CPU core while you play; with the OCR reader it is heavy - stay on `key` with OCR. The always-on key switches between the two while you play; this is the one it starts with. |
| **Always-on key** | `off` | Starts and stops the always-on reading while you play: each press switches it, and says "tracking on" or "tracking off". Started again, it reads everyone on the screen, but calls out nobody it called out not long ago (**Re-announce after**). |
| **Read key** | `0` | Full-screen read. Pick something you never touch in flight. Good choices: `0`, `-`, `=`, or a spare joystick button. |
| **Chat read key** | `off` | Reads the chat window and lists who is talking. Costs no ping and finds people you will never get a HUD label for. Try `8` if you spend time in busy areas. |
| **Chat window region** *(adv)* | `auto` | Where chat sits. `auto` works it out from your resolution, and looks in both places the game puts it: with your helmet on, which adds a pitch indicator and pushes chat right, and with it off. Only set it - x, y, width, height as fractions of the screen, e.g. `0.15,0.30,0.35,0.45` - if chat reads nothing and you have moved the chat window; a region you set has to cover wherever you use chat. |
| **Frames per read** | `3` | How many frames one press captures. Frames vote against each other, so a single bad read cannot name someone. `3` is the sweet spot. `5` for difficult scenes. `1` only for testing. |
| **Gap between frames** | `0.1 s` | How long to wait between those frames. Tight is better: contacts drift and labels fade, and a late frame often catches neither. **Start at `0.1`.** Above about `0.5` the hit rate drops off, so treat `0.5` as the practical ceiling rather than the range end. |
| **Delay before first frame** | `0 s` | Waits after the key press before grabbing. Set `0.3` to `0.5` if you tend to press the key while the scan animation is still sweeping. Every second here is a second before you get an answer. |
| **Always-on read delay** *(adv)* | `0.5 s` | With Trigger `auto`: how long to wait after a new contact appears before reading it. The HUD types a new name in letter by letter, and reading at once caught half-typed names. |
| **Monitor** | `1` | Which screen the game is on, counting from 1. If you get black frames or the wrong screen, this is the setting. On a Linux Wayland desktop the desktop picks the screen instead (see [Linux](#linux)). |
| **HDR capture** | `auto` | With Windows HDR on for the game's screen: captures the HDR picture and converts it back to the game's own image, instead of the blown-out copy Windows gives capture tools. `off` always uses the ordinary copy. See [HDR: what to set](#5-hdr-what-to-set). Windows only: on Linux, KDE converts the screen itself. |
| **Always-on rate** *(adv)* | `5 Hz` | How many times a second the always-on reading looks for new contacts. Higher notices them a little sooner and costs more CPU. |
| **Queued reads** *(adv)* | `3` | How many presses can stack up while a read is already running. Raise it if you mash the key in a busy moment. |

### Detection

*How hard the reader tries, and what it is willing to believe.*

| setting | default | what it does |
|---|---|---|
| **Name reader** | `iris` | `iris`: IRIS's reader (which one: [IRIS reader](#iris-reader)) - about ten times faster than OCR. `ocr`: the reader from before 0.3.0, for when Star Citizen's own HDR option is on and IRIS reads nothing - slower, with [options of its own](#ocr-reader). A saved `iris+ocr` reads as `iris`. Chat reads always use OCR. |
| **IRIS scan area** *(adv)* | `whole` | How much of the screen the IRIS reader searches: `whole`; `narrow` skips 5 % top and bottom and 3 % each side; `iris` is IRIS's own 15 % and 8 %, which skips contacts near the edges; `centre` the middle half. Smaller is faster. |
| **IRIS always-on scan area** *(adv)* | `narrow` | With Trigger `auto`: the area scanned on every frame to notice a new contact. Reads still use the scan area above. |
| **Votes to announce** | `1` | How many frames of a burst must agree before a name is announced. `1` is fast and occasionally wrong. **`2` is the single setting most worth changing**, and costs you nothing but a moment. |
| **Re-announce after** | `300 s` | How long before the same contact is called out again. `60` if you want reminders, higher if the same person keeps interrupting. |
| **Same-contact radius** *(adv)* | `180 px` | With the always-on reading: how far a contact may have moved since the last look and still be the same one, not a new one to read. |
| **Contact expiry** *(adv)* | `20 s` | With the always-on reading: how long a contact is remembered by its place on the screen after it stops being seen. |

Contacts the game labels `UNKNOWN` are never reported. There is no setting for
it, because there was no useful setting of it: an UNKNOWN is an asteroid, a
cow, a crate or anything else the game has not identified, it is the most
common label on a busy screen, and you can already tell what it is from your
own instruments. They are discarded the moment the label is read, before any
voting, database work or lookup happens.

The same goes for the stars, planets, moons, creatures, minerals and plants
the HUD labels over a distance line - `DAYMAR`, `QUANTAINIUM` and so on, a
word list taken from IRIS. Whole words only, so a handle that merely starts
with one is a player. The start of one (`BEXALI`), and a few words a player
could choose (`ANVIL`, `ORIGIN`), are discarded only when a single frame of
the burst read them: two frames that agree make a player. And if a handle on
one of your own lists - a report, a watchlist entry, a flagged org's roster -
is one of those words, it is reported anyway.

### Audio

*What you hear when something is found.*

| setting | default | what it does |
|---|---|---|
| **Audio** | `both` | `off`, `tones`, `speech`, or `both`. Use `tones` if speech steps on your comms. |
| **Volume** | `0.9` | Speech volume, 0 to 1. |
| **Speech rate** | `175` | Words per minute. `140` is slower and clearer, `220` gets out of the way faster. |
| **Say handles aloud** | on | Off gives you only the tone that says "something was found". Worth turning off if the speech engine mangles the odd spellings people use, which it does. |
| **Handles spoken per read** | `2` | Stops a busy scene becoming a thirty-second monologue. |
| **Summarise above** | `3` | Past this many contacts, say "five contacts" instead of listing them. |

The tones are ordinary WAV files in your data folder. Replace them with your
own if you want different sounds.

**Spoken alerts** (its own page under Settings) lists every line the voice can
say - "Warning, NAME, 2.4 kilometres, Piracy", "Known contact, NAME, ..." - and
the pieces those are built from: one for each reason someone can be known
(your report, a shared report, a flagged org, the watch list) and one for each
org flag (Piracy, Syndicate, Smuggling, Infiltration, new account). Reword any
of them, press **hear it** to listen, or untick **on** to stop it: a flag or
reason that is off no longer announces anybody, and a contact with nothing
else switched on just gets the ordinary tone. Changes apply from the next
alert, without a restart.

Each line takes a few seconds to say, so in a busy fight alerts can arrive
faster than the voice can read them out. One still waiting 20 seconds after
its read is skipped rather than said late - it is still on the tile and in
the watcher window.

### RSI lookups

*When to look a handle up, and where. SENTRY needs no key - see
[The API key](#the-api-key-and-what-you-get-without-one).*

| setting | default | what it does |
|---|---|---|
| **Look handles up** | on | Look players up at all. Off, the watcher looks nobody up and the background checks ask nothing; buttons you press still do. |
| **Lookup source** | `SENTRY first` | `SENTRY first` asks SENTRY first and starcitizen-api.com for what it cannot answer. `starcitizen-api.com only` asks only starcitizen-api.com, the way it worked before SENTRY - and then nothing is looked up without a key. |
| **Votes before lookup** | `2` | How confident the reader must be before a name is looked up. Lower means more lookups on possibly-misread names. Confirming an audit by hand always looks up. |
| **API mode** *(adv)* | `auto` | For starcitizen-api.com only. `auto` lets it answer from its own stored copy where it has one; `live` makes it read RSI every time, which is slower; `cache` only ever uses its stored copies. Member lists always use `live`. Leave it on `auto`. |

### Shared watchlists

*Lists other people keep. See [Shared watchlists](#shared-watchlists-1) for
what they are and how to remove one.*

| setting | default | what it does |
|---|---|---|
| **Use shared watchlists** | on | Off silences every imported list at once. Nothing is deleted, and the panel still works so you can turn it back on. |
| **Flag lookalike spellings** *(adv)* | on | Also flag a handle that could be an OCR misreading of a listed one. These are drawn as "could match", never as a hit, and never raise an alert on their own. |

### Audit

*Keeping the picture behind a read, so you can check it by eye.*

| setting | default | what it does |
|---|---|---|
| **Write a session log** | on | A plain-text log of what the watcher did, in `debug_bursts/`. It is what a support bundle is mostly made of. |
| **Save uncertain reads** | on | Saves the cropped pixels behind reads the tool is unsure about. **Leave this on.** It is how a wrong name gets corrected instead of hardening into a record. |
| **Keep audits for** | `7 days` | How long those rows and their images survive. |
| **Keep the full frame** | on | Saves the whole frame next to the crops so you can see the context. Uses more disk. |
| **Frame quality** *(adv)* | `90` | JPEG quality for those frames. Below about 80 the text gets hard to judge by eye, which defeats the point. |

### Storage & cleanup

*Captured frames are big. This is what stops them piling up.* During
development one directory reached 1.1 GB.

| setting | default | what it does |
|---|---|---|
| **Save every frame (debug)** | off | Writes every frame of every burst to disk. Turn on to diagnose something, then turn it back off. |
| **Delete old frames** | on | The sweep itself. Leave on. |
| **Clean up at startup** | on | Sweep when the watcher starts. |
| **Clean up every** | `30 min` | How often to sweep during a session. `0` disables the timer. |
| **Delete frames older than** | `24 h` | Age limit for captured frames. |
| **Always keep newest** | `20` | Never delete the most recent N in a directory, whatever the age rule says. |
| **Hard file cap** *(adv)* | `0` | A cap regardless of age. `0` means no cap. |

Maintenance also holds one-off jobs - deleting misreads, looking up
contacts that were never checked, restarting the watcher and, on Linux,
sharing a different screen and setting up keyboard keys. Every one that
deletes anything shows you what it would do before it does it.

### Interface

*The web UI itself.*

| setting | default | what it does |
|---|---|---|
| **Port** | `8731` | Change if something else already uses it. Needs the UI restarted. |
| **Open a browser on start** | on | |
| **Contacts shown** | `120` | How many tiles the page renders. Lower it if the page feels heavy. |
| **Tile size** | `380 px` | Bigger tiles, fewer per row. |
| **Square tiles** | on | |
| **Show advanced settings** | off | Reveals everything marked *(adv)* above. |

### IRIS reader

| setting | default | what it does |
|---|---|---|
| **IRIS reader version** | `2.2` | `2.2`: IRIS 2.2.0's reader - one network finds each plate's distance line and name rows, one reads a whole row; it reads names over bright ground, red names and names wrapped onto two or three rows that 2.1 often missed. `2.1`: the letter-by-letter reader 0.3.0 used, for comparing, or if 2.2 misbehaves on your screen. Only with the `iris` name reader. |

### Name reads

| setting | default | what it does |
|---|---|---|
| **Complete short reads** | `300 s` | About one read in twenty stops early in a name. A burst's name that is the start of a name confirmed (two votes or more) this many seconds ago or less becomes that name - announced, logged and looked up as it - when it has four letters or more, only one name fits, and the short name is not somebody's own (on your lists, or an account RSI confirmed). A short name read once, up to this many seconds before the whole one, becomes a sighting of it too. And a read one frame alone made, which differs from a name read well three times this session only by a strange sign at an end or a lost first letter or two, is that name. `0` turns all of it off. |

### Mining overlay

See [The mining overlay](#the-mining-overlay) for what it does.

| setting | default | what it does |
|---|---|---|
| **Mining overlay** | `off` | `on` finds the scanner's signal in the HUD, reads it, and draws what it is just under it. `off` runs none of it. |
| **Mining overlay key** | `off` | Each press pauses the overlay or carries on, and says so. `off`: it runs all the time. |
| **Keep the last label** | `10 s` | How long the label stays after the game drops its signal number. `0` takes it down with the number. |
| **Mining label size** | `150 %` | The label's letters, as a share of the signal's own digit height. |
| **Mining CPU use** | `normal` | Once a signal is found, how often it is followed and its number read, as IRIS's CPU usage: `normal` up to 40 and 20 times a second, `high` 60 and 30, `ultra` 90 and 40. |
| **Mining search: top / bottom / width** *(adv)* | `400 / 600 / 440 px` | Where on the screen the signal is looked for while none is found, in pixels of a 1440-line screen (scaled to yours). |
| **Game field of view** *(adv)* | `auto` | Tilts the label as the game tilts its HUD. `auto` reads it from the game's settings file (see **Game folder**); or give it in degrees. |
| **Game folder** *(adv)* | empty | The game's folder (the one with `Bin64` and `user` in it), when the game is not in the launcher's default folder - for its field of view. sc-watch never looks at the running game itself. |

### OCR reader

*What only the old OCR name reader has.*

This tab is there only while **Name reader** (Detection) is `ocr`. The IRIS
reader uses none of it, and does not listen to the two keys. Neither does
reading the chat, which uses OCR whichever name reader is on: its two settings,
**Chat read key** and **Chat window region**, are under Capture.

| setting | default | what it does |
|---|---|---|
| **Focused read key** | `9` | Centre-only read. It spends the whole reading budget on whatever you are pointing at instead of competing with twenty other labels. |
| **Wide + centre key** | `off` | Reads the **whole screen and the centre on one press** and merges both. See [Wide + centre](#wide-and-centre-the-one-to-try-if-reads-are-poor) below. Set it to a key or button, or leave `off`. |
| **Make the normal read key do both** | off | Turns every normal read into a wide + centre read, with no second binding to remember. Simpler, and you pay the extra cost on every ping. |
| **Focused box size** | `auto` | The centre region the focus key reads. `auto` sizes it from your screen height: 1200x600 at 1440 tall, 900x450 at 1080p, 1800x900 at 4K. Bigger tolerates your target drifting off centre; smaller is faster. Give pixels to override, e.g. `1600x800` if you keep just missing. |
| **Mask focused reads** *(adv)* | off | Changes how centre reads are prepared for the recogniser. Slower, and only occasionally better. Leave off. |
| **Range gate** *(adv)* | off | An extra check that a range line really is one. Rejects more junk and occasionally a real contact with it. |
| **Re-read dim range lines** | off | **Turn this on if you can plainly see names that never get reported.** Some displays draw the range line dimmer than the name above it, and one brightness rule then keeps half a label and throws the contact away. Costs about half a second per read. This completely fixed one tester's setup. |
| **Haze locator** | off | For washed-out daylight and atmospheric flight. Turn on if you fly in atmosphere and detection falls off a cliff. |

### If you change one thing

**Votes to announce, from `1` to `2`.** It is the difference between a tool
that is usually right and one you can act on.

---

## Wide and centre: the one to try if reads are poor

*For the OCR reader (`ocr`) only. The default `iris` reader has no such keys:
IRIS has no per-frame budget to share out.*

The reader has a fixed budget of recognition work per frame. A **wide** read
covers the whole screen but splits that budget across every label on it, so a
small, dim or awkward one loses to a bright easy one. A **centre** read crops
to the middle and lifts the cap, so whatever you are pointing at gets the whole
budget to itself.

**Wide and centre does both on one press and merges the results.** Where they
overlap, the centre reading wins, because it is the better-evidenced one.

Turn it on either way:

- Set **Wide + centre key** to its own key or button, and use it when it
  matters.
- Or tick **Make the normal read key do both**, and never think about it again.

### What it costs and what it buys

Measured across nine frames from three different machines:

| | wide alone | wide + centre |
|---|---|---|
| time per frame | 0.86 s average | 1.22 s average |
| overall | 1x | **1.4x** |

Not double, because the centre crop is smaller and usually holds fewer labels.

What it buys depends entirely on how well the wide read already works on your
display. On a machine where wide reads were already good, it added nothing and
lost nothing. On a machine where they were struggling, it was the difference
between almost nothing and almost everything:

| frame | wide alone | wide + centre | recovered |
|---|---|---|---|
| 1 | 0 | 1 | `CHUTESX` |
| 2 | 0 | 0 | |
| 3 | 0 | 2 | `GMONEY7879`, `MISTI_IS` |
| 4 | 1 | 3 | `OMEGAQNYX737`, `SH-U6REST` |
| 5 | 0 | 1 | `FAIREFACEE` |

One contact across five frames became seven.

The reason it helps so much there is that the centre read does not use the
brightness locator at all. It hands the crop straight to the recogniser. So a
label that is too dim or too washed-out for the locator to find, which is the
main limitation described in
[Watch out for bright backgrounds](#4-watch-out-for-bright-backgrounds), can
still be read this way. One of those recovered contacts was a label with
literally **one pixel** above the brightness threshold.

**If you are missing contacts you can plainly see, try this.** It costs a
third more time per read.

### The catch, measured

It is not free, and the cost is not just time.

The centre read skips the brightness locator, which is what lets it see dim
labels. It also means it will read text the locator would have rejected. In a
**crowded scene**, where a dozen player labels overlap each other, it finds
real people the wide read gave up on entirely, and it gets some of their names
wrong. Measured on one frame of a large group at 600 to 900 metres:

| what it reported | what the label actually said |
|---|---|
| `AAKOBOLDNAMEDKITHRAX` | correct |
| `IDRAGUA8NAME560` | `IDKAGOODNAME560` |
| `LHEMOLRYONE` | `THEMOLDYONE` |
| `6NOPSAIKHO` | `NOTSAIKHO` |
| `SAGROFASUBIRARO48` | two overlapping labels merged into one |

One of five exactly right, three close but wrong, one nonsense. Every one of
them is a real person whose label was physically overlapped by another.

**Voting does not save you here.** Reading the same frame three times gives
byte-identical results, wrong names included. Frame voting defends against
random errors; overlapping labels produce the same wrong answer every time.

What does defend you is the profile lookup: a garbled name does not resolve to
a real RSI account, and the tool says so on the tile rather than treating it as
a person. **So an API key matters more when you use this**, and so does
checking the audit queue.

### In short

| | wide only | wide and centre |
|---|---|---|
| contacts found on a difficult display | few | many |
| contacts found in a crowded scene | almost none | many |
| name accuracy in a crowded scene | — | mixed, see above |
| time per read | 1x | 1.4x |

Turn it on if you are missing people. Keep an API key configured so misreads
get caught, and glance at the audit queue afterwards.

Its other limit is the focus box: contacts outside the centre region are found
only by the wide half of the read, exactly as they are now, so nothing gets
worse. Widen **Focused box size** if your targets sit off-centre.

---

## The mining overlay

Off until you turn it on (**Settings → Mining overlay**). Scan a rock in game
and a label just under the scanner's signal says what it is - the rock and how
many, "Hephaestanite 4x" - from IRIS's table of signals and the rocks of Nyx I
(your copy is `mining.txt` in the data folder). It reads the signal with IRIS 2.4.0's two
networks and follows it as your head turns, tilted as the HUD is.

It is a click-through window above the game, so the game must be borderless
windowed, not exclusive fullscreen. On Linux it is drawn on the desktop's
overlay layer (KDE Plasma, Sway, Hyprland); on GNOME, which has none, labels
are written in the console instead.

The tilt needs the game's field of view, read from the game's settings file
when the game is in the launcher's default folder. Elsewhere set **Game
folder**, or give the field of view in degrees; until then labels are placed
as at 70 degrees.

While it runs, it also writes the number it reads to a small file,
`sc-watch/scan.json` in your session's own folder (`$XDG_RUNTIME_DIR` on
Linux, the temporary folder on Windows), for
[SC Watch MFD](https://github.com/SC-Watch/sc-watch-mfd) 0.7.0 or later: its
MINING page then shows what is in the rock by itself. The file holds the
number, the time and this program's name, and goes when the overlay is paused
or stops. Nothing is sent anywhere.

**Can I break it?** While SC Watch MFD 0.10.0 or later runs and you sit in a
mining ship, sc-watch also reads the mining HUD's results panel and puts the
rock's name, mass, resistance, instability and the game's own verdict in that
file, and in ships with one laser also the laser and modules the HUD names. The
MFD works out from that whether your laser breaks the rock. It asks for it with
a file of its own beside this one (`ask.json`); without the MFD none of this
runs. It was tried with the HUDs of the Golem and the MOLE, in the pilot's seat
and in a turret; other ships may draw theirs differently.

## Keys, joysticks and combinations

Press **detect** next to any key setting, then press what you want to use. It
waits for you to finish before committing, so combinations work: hold your
modifier, press the button, and it records the whole thing.

Examples of what a binding can look like:

```
0                        a keyboard key
rctrl                    a modifier on its own
joy0.b24                 button 24 on the first joystick
rctrl+joy0.b24           hold the modifier, press the button
vid231d:0127.b12         a specific device by hardware id
```

Binding by hardware id is worth using when you have several sticks, because
device order can change between reboots and a hardware id will not.

### Joystick support, and its one real limit

Joysticks are read through the legacy Windows joystick API (on Linux,
evdev). It installs nothing and intercepts nothing, which is why it was
chosen.

It has a hard limit of **32 buttons and 6 axes per device**, and **16 devices**
total. That limit is in the Windows API, not in this tool.

**VIRPIL devices work.** Tested against a four-device VIRPIL setup, all four
were detected and readable:

```
joy0  vid231d:0127   32 buttons, 5 axes
joy1  vid231d:0126   32 buttons, 5 axes
joy2  vid231d:011f    2 buttons, 3 axes
joy3  vid231d:3201   32 buttons, 6 axes
```

The catch is that VIRPIL boards can expose more than 32 buttons, and anything
past the 32nd is invisible here. With several devices you still have plenty of
addressable buttons, and if the button you want is out of range there is a
clean workaround: **map it to a keyboard key in VIRPIL's own software** and
bind that key instead. That is a normal thing to do with VIRPIL configuration
software and this tool cannot tell the difference.

VKB, Thrustmaster and Logitech devices work on the same terms.

To see what your machine exposes:

```
sc-watch.exe --list-inputs
```

That prints every device the API can see, with its hardware id and its button
and axis counts, which is what you need to write a binding by hand.

---

## When it reads nothing

Work down this list. It is ordered by how often each one is the answer.

1. **Chromatic aberration is on.** Turn it off. This is the answer most of the
   time.
2. **The wrong monitor.** Set **Monitor** in Capture settings.
3. **Names covered by other HUD elements.** See
   [point 3 above](#3-do-not-let-other-hud-elements-sit-on-top-of-names). Yaw
   slightly and try again.
4. **A bright background.** See
   [point 4](#4-watch-out-for-bright-backgrounds). Try the same contact against
   dark sky.
5. **Names visible but never reported.** Two things to try, in this order:
   turn on **Wide and centre** (see
   [above](#wide-and-centre-the-one-to-try-if-reads-are-poor)), which recovered
   most of a tester's missing contacts, then **Re-read dim range lines**.
   Both are the OCR reader's (**Name reader** `ocr`), and in its tab.
6. **Daylight or atmospheric flight.** With the OCR reader, turn on **Haze
   locator**.
7. **The debug overlay is on.** `r_displayInfo 0`.
8. **HDR.** Star Citizen's own HDR option on? Turn it off. Windows HDR on?
   The watcher window should say **HDR capture** at startup - see
   [HDR: what to set](#5-hdr-what-to-set).
9. **A busy cockpit with the IRIS reader.** Try **Name reader** `ocr`.

Still stuck? Turn on **Save every frame (debug)**, ping and read a contact
you can plainly see, then send a support bundle - see
[Sending a support bundle](#sending-a-support-bundle). The frames and the
session log say what the reader made of your screen.

**Save screenshots as PNG, not JPEG.** JPEG compression damages exactly the
thin bright text this depends on, and it makes it impossible to tell whether a
problem is your HUD or the file format.

---

## Shared watchlists

Other people keep lists of players they say have done something. This reads
them, and keeps them at arm's length.

A list lives in its own database, `watchlist.db`, and **never touches your own
records**. A claim from a list cannot move your score, cannot merge two
identities, and is drawn on a tile in its own colour with the list named on it:
*listed on <the list>*. It is information about what somebody else said, for
you to do what you like with - not a verdict this tool has reached.

**One list ships with the tool**, marked *came with sc-watch* in the panel so
you can tell it from anything you import. It is other players' claims about
other players, collected from a source that checks them, with the reasons
they gave. If you would rather not have it: **Settings → Shared watchlists →
forget**, and it is gone for good - deleting a list is permanent and it does
not come back on the next launch.

**Importing one.** Paste what you were given - RSI links, bare handles, or
`handle - what they did`, one per line. Press **preview** first: it shows you
exactly what it read and what it could not, before anything is stored. A token
that is not a legal handle is never guessed at, because a mangled handle in a
griefer list is an accusation against whoever really owns that name.

**Silence** keeps a list but stops it flagging. **Forget** deletes it and
every claim it ever made, leaving nothing behind in your own records.

Some lists hedge - "some of these are still vague" - and an entry under a
caveat like that is stored as **unconfirmed** and drawn differently. A
lookalike spelling is drawn differently again, and says *could match* rather
than *listed on*: `SLIVER` and `5LIVER` are two different people.

---

## When a lookup fails

Profile lookups go through two third-party services, and some days one of
them is slow, rate limited, or down. None of that should look like "this
player is fine".

- A tile that could not be looked up says **RSI lookup failed**, with the
  reason, and offers a **try now** button. It never says "no flags".
- A failed lookup is retried automatically: twice within a minute by the
  watcher, and - for contacts you have met - again later in the background,
  at most every 6 hours.
- After three failures in a row, sc-watch stops asking that service for a
  minute, then two, up to five - so a dead service does not become a
  five-second wait on every contact. When a service says how long to wait -
  it is busy, or has had too many requests - sc-watch waits that long, plus a
  few random seconds. The first request after a pause is a probe; the console says when
  lookups are paused and when they resume.
- If the service cannot be reached and there is an **old stored profile**, it
  is shown rather than nothing, with its age on the tile and a refresh button.
  Orgs and account ages change slowly; a six-week-old profile is most of the
  answer, and on a bad day it is the only one.
- A tile's **look up**, **try now** or **refresh** button asks again straight
  away, skipping your cache, while you carry on: the tile says *looking up…*,
  then changes - or says *failed* beside the reason. The full answer is in the
  line at the bottom of the page. SENTRY's copy is only used for it if SENTRY
  read RSI within the last day; otherwise SENTRY is asked to read RSI again,
  for up to half a minute, and only then the other service - keeping the other
  orgs SENTRY saw. **Look up** in the header shows an answer in full,
  including which service gave it.
- **Two services, failing separately.** If SENTRY is slow or down, lookups go
  to starcitizen-api.com without waiting; if starcitizen-api.com is down,
  SENTRY still answers for anyone it has. Each pauses on its own.
- **SENTRY is rate limiting new lookups.** SENTRY fetches a player it does
  not have yet - including a misread - from RSI on the spot, and limits how
  many of those it does per hour. When it says to wait, sc-watch stops asking
  for them until the time is up, and the tile says so. Players SENTRY already
  has keep being answered meanwhile.
- **Focus unknown - SENTRY is still reading it.** The first time anyone asks
  SENTRY about an org it has not read lately, it reads RSI in the background,
  which takes a few minutes. The tile shows everything else meanwhile, marked
  *focus unknown*. The watcher checks back after 1½ and 4 minutes, then the
  page keeps checking in the background - every 10 minutes at first, then
  less often - and the tile fills in when the answer arrives. **Try now** asks
  again whenever you like.

---

## Sending a support bundle

If something goes wrong, **Settings → Storage & cleanup → Report a problem**
builds a zip you can send. It is deliberately small in what it takes:

**In it:** the session logs (what the watcher did and what it read), your
settings with secrets removed, your report reasons, and - unless you choose
*text only* - the screenshots behind recent reads.

**Not in it:** your reputation database, your imported watchlists, the profile
cache, your sightings log, and your API key. The manifest inside the zip says
all of this, so you can check before you send it.

**Read the warning about screenshots.** A full frame is your whole screen at
that moment. If a QR code, an account page, a second monitor or a chat overlay
was visible, it is in the picture. Open a few before sending, or use *text
only, no screenshots*, which sends the logs alone.

---

## Where your data lives

Everything is local. No account, no telemetry, no server.

Run `sc-watch.exe --where` to see the exact paths. Normally `data\` beside
the program, containing:

| file | what it holds |
|---|---|
| `sc-watch.db` | sightings, reports, orgs. The important one. |
| `watchlist.db` | lists other people keep, including the one that ships with the tool |
| `rsi_cache.db` | cached profile lookups, so the same handle is not fetched twice |
| `sc_api_key.txt` | your API key, if you added one |
| `settings.json` | everything from the Settings tab |
| `flags.json` | your report reasons, if you changed them |
| `audit/` | cropped screenshots of labels you asked to check by eye |
| `tones/` | the alert sounds, replaceable |
| `sightings.csv` | a plain-text log of everything seen |
| `debug_bursts/`, `live_frames/` | session logs, and captured frames if enabled. Frames are large and swept automatically. |
| `debug_bursts/sentry_requests.log` | one line per request sent to SENTRY - why, what kind, the answer - for working out lookup problems. No names in it, never sent anywhere, and not in support bundles. Kept under 4 MB. |

**To back up, copy `sc-watch.db`.** That is your reputation history. Everything
else regenerates.

The web UI binds to `127.0.0.1` and refuses any request that does not arrive
with a loopback host header, so no other machine can reach it and no website
open in your browser can drive it.

---

## Reporting someone

A report is a claim about something a person did: a category, a note and a
date. The tool keeps that separate from facts like which org someone belongs
to, and will not invent one from the other.

It will also refuse to fold two spellings together when both resolve to real
RSI accounts, because `SLIVER` and `5LIVER` are two different people and giving
one of them the other's history is the worst mistake this tool could make.
SENTRY answers that check for anyone it has, key or no key. A name nobody can
check - no key, and SENTRY has never heard of it - is not taken as a real
account: a merge you confirm by hand then goes through, and the page tells you
it could not be checked.

### The reasons you can report under

The reasons on the flag menu are yours to change: **Settings → Report
reasons**. Each has a label, a colour, and whether it counts against someone,
for them, or neither - so "fair fight" or "helped me out" is as easy to add as
another kind of griefing. A reason you retire stays readable on the reports
already filed under it, rather than turning them into a raw key.

Flagging in the moment costs one click and no reason: press **flag** while
something is shooting at you and give it a reason later, from the tile or the
header count.

### Flagging an org

The **orgs** button in the header opens a tab of its own. Flag an org by its
SID and every member is marked the first time you meet them, with no report
written against anyone.

A flag alone reaches almost nobody, so flagging pulls the org's member list.
A profile lookup does not always show every org a player is in - the older
lookup service shows only the main one - and a piracy side-org is nearly always
an affiliate. The member list is the sure route to those people.

Pick an org and you get its roster: each member's rank, how old their account
is, which other orgs they are in - other flagged ones in red - whether you have
met them, and any reports you have filed. Click someone you have met to open
your record of them.

**Look up members** fills in the profiles the roster does not carry, one
request a second in the background, with a progress line and a stop button. It
skips anyone who already has a current profile. Nobody from a roster becomes a
contact on your grid: you have to actually meet them.

**Former members.** A refresh records who is new, who has dropped off the
roster since the last pull, and who has come back. Someone who drops off stays
flagged, because leaving is also what hiding your membership looks like - the
API leaves hidden members off the roster entirely - so the tile says
*off it since 21 Sep (left, or hid it)* rather than claiming they left.

Pulling a list is one request a second, a page at a time - 100 members a page
from SENTRY - so a large org takes a moment. It runs in the background and nothing pulls one on a timer.
If the list comes back empty or stops part way, nothing is recorded as having
left: a failed request must not turn into a claim about a person.

**Adding members by hand.** Some orgs keep most of their people off the public
roster. Put someone on a flagged org's roster yourself - from the org's page
(**add a member by hand**) or from a contact's detail window - with a note of
what you know. They carry the flag like any listed member, whether or not you
have met them yet, and **a refresh never drops someone you added**: only you
take them off. Everywhere the membership shows, it says *added by you* - or
*added by NAME*, for someone an org mate's file added. Handles must be exact;
nothing is matched to a similar-looking name.

**Filling gaps.** When a lookup could not get something - an org's focus, its
name, when an account was made - the contact's detail window lets you enter it
from their RSI page. It shows as *yours*, and RSI's own answer replaces it the
moment a lookup gets one.

This records membership, not blame. Unflagging removes the membership rows and
the history with it, after a second click that says so.

## Sharing with your org

**Settings → Sharing** swaps records with an org mate you trust.

**Export** makes a small .zip of your own records: your reports (who, which
reason, your note, when), the reasons they use, the orgs you flagged, and the
members you added to rosters by hand. You give the name to be shown with them -
your in-game name is best. It leaves out where and when you played,
screenshots, settings, your API key, watchlists, and anything you imported from
someone else - their reports, and the orgs their files flagged. Send the file
however your org shares files.

**Import** shows what a file holds before anything is added. Their reports
appear on tiles in the usual colours with a small *from NAME* note, and count
like your own - you chose to trust them. Importing a newer file from the same
person updates what you have from them rather than doubling it, and drops what
they have since deleted. Your own records are never touched. **Remove
everything from NAME** takes it all back out in one click; orgs their import
flagged stay flagged until you unflag them.

---

## Licence

Free software under the **GNU General Public License v3.0**. Full text in
[LICENSE](LICENSE).

Use it, study it, change it, share it. If you distribute a modified version you
must publish your source under the same terms, so nobody can take this closed
and sell it.

The licence deliberately does not restrict **use**. No open-source licence
does. The limits on misuse are in the design instead: it refuses to merge two
handles that both resolve to real accounts, it keeps org membership separate
from any claim about what a person did, and it keeps the pixels behind an
uncertain read so a bad one can be corrected rather than hardening into a
record.

No warranty. This tool reads blurry text off a screen and is sometimes wrong
about a name. Treat what it tells you accordingly.

Third-party components keep their own licences, all compatible with GPL-3.0
and listed with full texts in `licenses/third-party.html` in the download.
All are permissive but one: [IRIS](https://github.com/Niteb1rd/IRIS) by
Niteb1rd - the nameplate finders and name readers (2.0's letter reader and
2.2.0's two networks), the mining reader (2.4.0's two networks) and their
models - is GPL-3.0 like this project, ported from C# to Rust, and the word
list of labels that are not players is taken in part from it. The OCR models
are PaddleOCR's PP-OCRv3 (Apache-2.0).

---

## How it works

Capture a burst of frames - with Windows HDR on, the HDR picture, converted
back to what the game drew. Then find the plates and read them.

The **IRIS reader** (the default) masks HUD text by colour and contrast, finds
each distance line and the name centred above it, and reads the name one
letter at a time with a small network trained on the HUD font. The **OCR
reader** masks for HUD-bright pixels rather than for a colour, because a
hostile label is red and a friendly one is cyan and one brightness rule sees
both, groups the surviving pixels into label boxes, pairs each name with the
range line beneath it, and reads only those crops with a general text
recogniser. Either way, vote across the burst, so a single bad read cannot
name someone.

### A warning about the numbers

Every threshold in the OCR reader (`crates/scw-ocr`) is a measurement, not a
guess. The IRIS readers' are IRIS's own, ported unchanged and checked to read
exactly as IRIS does. Each was
chosen by running a 48-frame validation set and comparing what changed, and
several obvious-looking improvements were tried and rejected because they made
things worse.

**That validation set is not in this repository, and neither is the record of
those measurements.** The frames are screenshots of other players' ships, and
the write-up names roughly 150 handles encountered while testing. Publishing
either would hand out a log of who was flown near and when, which is not ours
to give away.

The practical consequence: if you change a threshold here, nothing in this
repository can tell you that you were wrong. Build your own corpus first.
Thresholds calibrated on one scene type break on others, and that is the single
most reliable way to make this tool worse.

The OCR models and the steps around them are part of the same story. OCR
output is not stable across recogniser versions, so the models are built in
as RapidOCR 1.2.3 shipped them, and the Rust reader is checked to give the
Python one's answers on the same crops.
