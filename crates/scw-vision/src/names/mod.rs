//! What a read says, as text: sorting a raw read into what it is
//! ([`classify_name`], sc-watch's sc_detector.classify_name) and voting a
//! burst of reads into contacts ([`vote`], consensus.py).

pub mod vote;

use vote::MIN_PREFIX;

/// What a raw read turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NameKind {
    /// A real handle, worth reporting and looking up.
    Player,
    /// An abandoned ship's serial number, not a person.
    ShipSerial,
    /// A crewed NPC vessel: "Firstname Lastname".
    NpcCrew,
    /// The game's UNKNOWN label, however it was read.
    UnknownContact,
    /// A place, creature, mineral or HUD marker ([`NON_PLAYER_WORDS`], and
    /// in this port [`IRIS_22_WORDS`] and [`LOGGED_WORDS`]).
    WorldLabel,
    /// Nothing usable.
    Unreadable,
}

impl NameKind {
    /// The Python's name for it (stored in the databases and logs).
    pub fn as_str(self) -> &'static str {
        match self {
            NameKind::Player => "player",
            NameKind::ShipSerial => "ship_serial",
            NameKind::NpcCrew => "npc_crew",
            NameKind::UnknownContact => "unknown_contact",
            NameKind::WorldLabel => "world_label",
            NameKind::Unreadable => "unreadable",
        }
    }
}

/// Words the HUD draws over a distance line that are not people: stars,
/// planets and moons, creatures, mineable minerals, harvestables and a few
/// HUD markers. From IRIS's exclusion list (App/Assets/exclusions.txt,
/// github.com/Niteb1rd/IRIS, GPL-3.0), its unambiguous categories only.
/// EXACT whole-word matches, deliberately: GOLD, PYRO or DIAMOND are words a
/// player could choose, so the watcher lets a match through when the handle
/// is on one of the user's own lists.
pub const NON_PLAYER_WORDS: [(&str, &str); 8] = [
    ("star", "STANTON PYRO NYX CASTRA"),
    ("planet", "HURSTON MICROTECH ARCCORP CRUSADER"),
    (
        "moon",
        "CELLIN DAYMAR YELA LYRIA WALA MAGDA ITA ARIAL ABERDEEN CLIO CALLIOPE EUTERPE MONOLITH \
         BLOOM STARLIGHT FUMAROLE",
    ),
    ("creature", "VANDUUL XIAN BANU KOPION MAROK STORMWAL"),
    (
        "mineral",
        "QUANTAINIUM BEXALITE LARANITE TARANITE AGRICIUM HEPHAESTANITE BORASE DIAMOND GOLD \
         TITANIUM COPPER CORUNDUM QUARTZ ALUMINUM BERYL AMETHYST SORENSEN DOLIVINE AMETRIN \
         JANOLITE HADALITE APHORITE",
    ),
    ("harvestable", "RANTA"),
    ("plant", "GOLDENROD PITIBU PROSTIS AMBY"),
    ("hud", "AMMUNITION DECOY NOISE"),
];

/// More words over a distance line that are not people - this port only
/// (the Python has [`NON_PLAYER_WORDS`] alone). IRIS 2.2.0's exclusion list
/// grew from 65 entries to 410, and 2.2's reader reads more of the labels
/// they name (over bright ground too). Taken: its entries no player would
/// plausibly choose as a handle - Lagrange stations, orbital markers, cities
/// and stations; Pyro's and Nyx's planets and moons; outposts, settlements
/// and derelicts (most of them codes: ARC-L1, HDMS-ANDERSON, BRK-127; those
/// shaped like a serial, OM-1 or NT-999-XV, were sorted as serials already);
/// the coined names IRIS lists beside them; minerals, creatures and a
/// plant; mission and HUD markers (HOSTILE, OBJECTIVE, the bounty tags ERT,
/// HRT, MRT, LRT) and the items a HUD labels (DATAPAD, CONTRABAND). Left
/// out, as words a player could choose, where a match would hide a real
/// player: Afterlife, ALT, Anvil, Ashland, Blade, Boondoggle, Buckets,
/// Burnout, Checkmate, Coven, Downlow, Drake, Drifters, Dusters, Elsewhere,
/// Endgame, Fetch, Frostbite, Gaslight, Gilly, Glaive, Gonzo, Hammerhead,
/// Headhunters, HOSPICE, Javelin, Kota, Lowdown, Ludlow, Mainline, Mauler,
/// Moka, Nevermind, Origin, Oshi, Outlaw, Oza, Rappel, Scrap, Scuttle,
/// Scythe, Shanks, Slicers, Smokestack, Stinger, Utopia, VIXEN, Wan,
/// WARLORD, Washout, Waste, Windfall, XenoThreat, Zephyr. As with the
/// Python's words, a handle on one of the user's own lists is a player
/// whatever it matches.
pub const IRIS_22_WORDS: [(&str, &str); 9] = [
    (
        "station",
        "ARC-L1 ARC-L2 ARC-L3 ARC-L4 ARC-L5 CRU-L1 CRU-L2 CRU-L3 CRU-L4 CRU-L5 HUR-L1 HUR-L2 \
         HUR-L3 HUR-L4 HUR-L5 MIC-L1 MIC-L2 MIC-L3 MIC-L4 MIC-L5 OM-1 OM-2 OM-3 OM-4 OM-5 OM-6 \
         LORVILLE LEVSKI ORISON AREA18 ORBITUARY JUMPTOWN",
    ),
    (
        "body",
        "ADIR FAIRO FUEGO IGNIS VATRA VUUR MONOX TERMINUS DELAMAR",
    ),
    (
        "outpost",
        "AREA04 AREA06 AREA07 AREA11 AREA17 AREA20 AREA26 AREA39 BGR-560 BRK-127 BRK-184 \
         BRK-204 BRK-235 BRK-267 BRK-284 BRK-304 BRK-320 BRK-425 BRK-437 BRK-521 BRK-542 \
         BRK-546 BRK-563 BRK-608 BRK-711 BRK-782 BRK-879 BRK-970 BRK-985 CAJ-445 DLO-486 \
         EMM-567 FSN-704 GRP-839 HJS-232 JWY-925 KKE-717 LHB-976 MNK-833 NBD-102 NDB-102 \
         PQE-291 RSC-340 SGL-693 SZA-178 TYS-098 TYS-908 VUP-613 WDH-387 YKA-011 ST1-02 ST1-13 \
         ST1-48 ST1-61 ST1-92 ST2-28 ST2-47 ST2-55 ST2-76 ST3-18 ST3-35 ST3-90 ST4-22 ST4-31 \
         ST4-59 ST4-64 HDES-CALTHROPE HDMO-CALTHROPE HDMO-DOBBS HDMS-ANDERSON HDMS-BEZDEK \
         HDMS-EDMOND HDMS-HADLEY HDMS-HAHN HDMS-LATHAN HDMS-NORGAARD HDMS-OPAREI HDMS-PERLMAN \
         HDMS-PINEWOOD HDMS-RYDER HDMS-STANHOPE HDMS-THEDUS HDMS-WOODRUFF HDPC-CASSILLO \
         HDPC-FARNESWAY HDRSO-BAIER HDRSO-BARDIE HDRSO-BERSCH HDRSO-BOWES HDRSO-BRAMEN \
         HDRSO-BREL HDRSO-CRONSHAW HDRSO-FOSTER HDRSO-FRANZ HDRSO-GIBLIN HDRSO-HOSLEY \
         HDRSO-MALLOY HDRSO-MARLING HDRSO-MCKUEN HDRSO-NEWMAN HDRSO-OLLIFF HDRSO-PEARCE \
         HDRSO-SHEPPARD HDRSO-SIMS HDRSO-STOTT HDRSO-TILLMAN HDRSO-WALKER HDRSO-WYATT \
         HDSF-ADLAI HDSF-BARNABAS HDSF-BRECKINRIDGE HDSF-COLFAX HDSF-DAMARIS HDSF-ELBRIDGE \
         HDSF-HENDRICKS HDSF-HIRAM HDSF-HOBART HDSF-ISHMAEL HDSF-MILLERAND HDSF-PALOMAR \
         HDSF-RUFUS HDSF-SHERMAN HDSF-TAMAR HDSF-TOMPKINS HDSF-ZACHARIAS PYAM-EXHANG-0-1 \
         PYAM-FARSTAT-1-2 PYAM-FARSTAT-1-3 PYAM-FARSTAT-1-5 PYAM-FARSTAT-2-0 PYAM-FARSTAT-2-3 \
         PYAM-FARSTAT-3-5 PYAM-FARSTAT-5-1 PYAM-FARSTAT-5-3 PYAM-FARSTAT-6-2 PYAM-SUPVISR-3-4 \
         PYAM-SUPVISR-3-5 RAB-ALPHA RAB-BRAVO RAB-CHARLIE RAB-COOK RAB-DELTA RAB-ECHO \
         RAB-FOXTROT RAB-GULF RAB-HELIO RAB-IGNITION RAB-ION RAB-JAK RAB-KILO RAB-LAMDA \
         RAB-LYNX RAB-MAT RAB-NOVEMBER RAB-OVER RAB-POINT RAB-QUAGMIRE RAB-ROTH RAB-SIERRA \
         RAB-TUNG RAB-ULTRA RAB-VICTORY RAB-WHISKEY RAB-XENO RAB-YORK RAB-ZETA NT-999-XV \
         NT-999-XVI NT-999-XX NT-999-XXII YW-2455-WS DUNBORO RUSTVILLE SHADOWFALL STONETREE",
    ),
    (
        "named",
        "ALOPRAT AWALA BIRBARI CHILAD CRISKA DIPUR GANDAN HASIK ITEKE IZLAAK KLIPRA LESPIN \
         MENARIK MOGOTE NALAGERD PAKOTE PESKA PROTA SAKTIGAR SHARGA SNIBLET THIMBLERIG TOKYAI \
         TREMONTE TRILO TRIOLET VINDEL WALVIS WIKELO",
    ),
    (
        "mineral",
        "ALUMINIUM ASLARITE BERADOM CARINITE FEYNMALINE GLACOSITE HADANITE IRON JACLIUM \
         JANALITE LINDINIUM OPAL OURATITE QUANTANIUM RICCITE SADARYX SALDYNIUM SAVRILIUM \
         SILICON STILERON TIN TORITE TUNGSTEN",
    ),
    ("creature", "VALAKKAR XIPHOPOD YORMANDI FLATCAT"),
    ("plant", "PITAMBU"),
    (
        "marker",
        "CRIMINAL DEFEND DELIVER DROPOFF FRIENDLY HOSTILE HOSTILE-TERRITORY NEUTRAL OBJECTIVE \
         TARGET PICK-UP ELEVATOR ERT HRT MRT LRT CDF TPF RSI CONSUMPTION",
    ),
    (
        "item",
        "CONTRABAND DATAPAD EVIDENCE MODULE SOUVENIRS STORAGE WRECKAGE RMC",
    ),
];

/// Labels neither list has, met in a player's session logs (twelve sessions,
/// 37,731 bursts) again and again, read whole and by two frames or three:
/// what a salvager's screen says beside the wrecks - this port only.
pub const LOGGED_WORDS: [(&str, &str); 2] = [
    ("item", "CONTAINER MATERIALS CONSTRUCTION"),
    ("place", "SITE"),
];

/// Labels the readers mostly read a part of: makers' names before a ship's
/// model (ORIGIN before M80), companies before a depot's name, WRECKAGE.
/// Words a player could choose - ANVIL and ORIGIN are left out of
/// [`IRIS_22_WORDS`] for that - so they say something only of a read one
/// frame made: see [`cut_label`]. In the logs one frame alone read them, or
/// their start, 145 times, and two frames together once; a player's name is
/// read by two frames or more in almost three bursts of four.
pub const DOUBTFUL_WORDS: &str = "ANVIL ORIGIN AEGIS KRUGER COVALEX SHUBIN RAYARI WRECKAGE";

/// A label that is not a person, by the port's words: the Python's, IRIS
/// 2.2's and those met in logs.
pub fn is_world_label(s: &str) -> bool {
    is_world_label_as_python(s) || words_hold(&IRIS_22_WORDS, s) || words_hold(&LOGGED_WORDS, s)
}

/// The label a read is a part of, when one frame alone read it so: the start
/// of one of the [`DOUBTFUL_WORDS`] (four letters or more, the whole word
/// too), a label of six letters or more without its last or its last two
/// (BEXALI), or a label between dashes and underscores that are not its own
/// (_WRECKAGE). Only for a read one frame made: a player called ANVIL is
/// read so by the next frame as well, and stays.
pub fn cut_label(read: &str) -> Option<&'static str> {
    let bare = read.trim_matches(['_', '-']);
    if bare.len() < MIN_PREFIX || !bare.is_ascii() {
        return None;
    }
    let doubtful = DOUBTFUL_WORDS.split(' ').find(|w| w.starts_with(bare));
    doubtful.or_else(|| {
        labels().find(|w| {
            w.len() >= 6
                && (*w == bare
                    || (bare.len() >= 5 && w.len() <= bare.len() + 2 && w.starts_with(bare)))
        })
    })
}

/// Is `read` the label `label` with letters lost at one end, or with one
/// strange sign before it? For a burst whose other frames read the label
/// itself on the same plate. Never when the label begins the read: a label
/// can be the start of a player's name, read short (DIAMOND of DIAMONDBACK).
pub fn part_of_label(read: &str, label: &str) -> bool {
    if read.len() < MIN_PREFIX || !read.is_ascii() || read == label {
        return false;
    }
    if read.len() < label.len() {
        return label.starts_with(read) || (label.ends_with(read) && label.len() <= read.len() + 2);
    }
    read.trim_matches(['_', '-']) == label
        || (label.len() >= 7 && read.len() == label.len() + 1 && read.ends_with(label))
}

/// Every label the port knows.
fn labels() -> impl Iterator<Item = &'static str> {
    NON_PLAYER_WORDS
        .iter()
        .chain(&IRIS_22_WORDS)
        .chain(&LOGGED_WORDS)
        .flat_map(|(_, words)| words.split(' '))
}

/// By the Python's words alone ([`NON_PLAYER_WORDS`]).
pub fn is_world_label_as_python(s: &str) -> bool {
    words_hold(&NON_PLAYER_WORDS, s)
}

fn words_hold(lists: &[(&str, &str)], s: &str) -> bool {
    lists
        .iter()
        .any(|(_, words)| words.split(' ').any(|w| w == s))
}

/// Python's `str.isspace()` for one character.
fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Punctuation trimmed off a read's ends: a recogniser's guess at glyphs it
/// lost, never part of a handle.
const END_PUNCTUATION: &str = ".,:;'\"`|/\\()[]{}*+=<>?!~^$%&";

/// Python's `\d` on the characters a reader can produce: ASCII digits, and
/// the fullwidth ones PP-OCRv3's character list holds (its only other
/// decimal digits; IRIS's letter model has none).
pub fn py_digit(c: char) -> bool {
    c.is_ascii_digit() || ('\u{ff10}'..='\u{ff19}').contains(&c)
}

/// `^[A-Z]{2}-\d{4}-[A-Z0-9]{2}$`: an abandoned ship's serial, SP-9695-PW.
fn ship_serial(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    c.len() == 10
        && c[..2].iter().all(char::is_ascii_uppercase)
        && c[2] == '-'
        && c[3..7].iter().all(|&d| py_digit(d))
        && c[7] == '-'
        && c[8..]
            .iter()
            .all(|&d| d.is_ascii_uppercase() || py_digit(d))
}

/// `^[A-Z]{2}-\d`: a serial read part-way (readers truncate at the end of a line).
fn partial_serial(s: &str) -> bool {
    let mut c = s.chars();
    matches!(
        (c.next(), c.next(), c.next(), c.next()),
        (Some(a), Some(b), Some('-'), Some(d))
            if a.is_ascii_uppercase() && b.is_ascii_uppercase() && py_digit(d)
    )
}

/// A serial as the HUD reader damages it - not in the Python, which lets
/// these through as players. Measured on a Linux session's 31 serial reads
/// that passed as names: a zero read as O or Q (23 and 4 of them), the
/// prefix's O read as a zero, the first hyphen lost (11 of 29). So: the
/// prefix's 0 taken as O; in the four-digit block, the letters a digit is
/// misread as taken as digits, at least two real digits still required;
/// the first hyphen optional; the `-XX` tail and the length kept. Caught 26
/// of the 31; across 1,596 handles in the user's databases it caught no
/// real player (the 11 it did catch were cached by RSI as not existing:
/// damaged serials, looked up for nothing).
fn damaged_serial(s: &[u8]) -> bool {
    let prefix = |p: &[u8]| p.iter().all(|&c| c.is_ascii_uppercase() || c == b'0');
    // A truncated serial whose prefix O was read as a zero.
    if s.len() >= 4 && prefix(&s[..2]) && s[2] == b'-' && s[3].is_ascii_digit() {
        return true;
    }
    let n = s.len();
    if !(9..=10).contains(&n)
        || s[n - 3] != b'-'
        || !s[n - 2..]
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return false;
    }
    let (head, mut block) = s[..n - 3].split_at(2);
    if block.first() == Some(&b'-') {
        block = &block[1..];
    }
    let digit_like = |c: &u8| c.is_ascii_digit() || b"OQDILZSGB".contains(c);
    block.len() == 4
        && prefix(head)
        && block.iter().filter(|c| c.is_ascii_digit()).count() >= 2
        && block.iter().all(digit_like)
}

/// A serial with something lost or added before its number - not in the
/// Python. The readers lose the first letter (P-9695-PW), both (9695-PW),
/// or put strange signs before it (_SP-9695-PW, HXSP-9695-PW). What is left
/// is the serial's second half, `-dddd-XX`, whole: four digits and nothing
/// read as a digit, at most four signs and a hyphen before it. Not two:
/// that is a serial's own length, nothing lost or added, and
/// [`damaged_serial`]'s to tell (A1-2345-CD is a player).
/// In twelve sessions' logs that is 32 spellings, 27 of them read by one
/// frame only; those RSI was asked about, it did not know; and no player's
/// name there has that shape.
fn stray_serial(s: &str) -> bool {
    let b = s.as_bytes();
    let Some(at) = b.len().checked_sub(7) else {
        return false;
    };
    let (head, tail) = b.split_at(at);
    s.is_ascii()
        && head.len() <= 5
        && head.len() != 3
        && head.last().is_none_or(|&c| c == b'-')
        && tail[..4].iter().all(u8::is_ascii_digit)
        && tail[4] == b'-'
        && tail[5..]
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// A turret's label, its code and the word run together: FOS-M6 TURRET.
fn turret(s: &str) -> bool {
    s.strip_suffix("TURRET").is_some_and(|code| {
        let c = code.as_bytes();
        (6..=8).contains(&c.len())
            && c[..3].iter().all(u8::is_ascii_uppercase)
            && c[3] == b'-'
            && c[4..].iter().all(u8::is_ascii_alphanumeric)
    })
}

/// `^[A-Za-z0-9_-]{3,40}$`.
fn handle(s: &str) -> bool {
    (3..=40).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// The game's UNKNOWN label, however badly read - length-bounded, because
/// [`vote::same_contact`] takes a prefix as a match and 'UNKNOWNSOLDIER' is
/// an ordinary handle. The label is seven characters; damaged reads seen
/// have been nine or fewer.
pub fn is_unknown_label(s: &str) -> bool {
    s.chars().count() <= 10 && vote::same_contact(s, "UNKNOWN")
}

/// Sorts a raw read into what it actually is: (kind, the cleaned text).
///
/// An internal space means an NPC crew name - tested BEFORE anything is
/// stripped, or "JOHN SMITH" would become the handle "JOHNSMITH".
pub fn classify_name(raw: &str) -> (NameKind, Option<String>) {
    classify(raw, true)
}

/// [`classify_name`] exactly as sc_detector.classify_name: without the
/// port's own serial rules and words. For checking the port against the
/// Python.
pub fn classify_name_as_python(raw: &str) -> (NameKind, Option<String>) {
    classify(raw, false)
}

/// `port`: the port's own rules - damaged serials, IRIS 2.2's words, and
/// what the logs showed: serials without their start, a few labels.
fn classify(raw: &str, port: bool) -> (NameKind, Option<String>) {
    let s = raw.trim_matches(is_space);
    if s.is_empty() {
        return (NameKind::Unreadable, None);
    }
    if s.chars().any(is_space) {
        return (NameKind::NpcCrew, Some(s.to_string()));
    }
    let upper = s.to_uppercase();
    let s = upper.trim_matches(|c| END_PUNCTUATION.contains(c));
    if ship_serial(s)
        || partial_serial(s)
        || (port && (damaged_serial(s.as_bytes()) || stray_serial(s)))
    {
        return (NameKind::ShipSerial, Some(s.to_string()));
    }
    if !handle(s) {
        return (NameKind::Unreadable, None);
    }
    if is_unknown_label(s) {
        return (NameKind::UnknownContact, Some(s.to_string()));
    }
    if is_world_label_as_python(s) || (port && (is_world_label(s) || turret(s))) {
        return (NameKind::WorldLabel, Some(s.to_string()));
    }
    (NameKind::Player, Some(s.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iris_22s_words_are_labels_to_the_port_only() {
        for raw in [
            "LORVILLE",
            "Area18",
            "arc-l1",
            "HDMS-Anderson",
            "BRK-127",
            "PYAM-FARSTAT-1-2",
            "HOSTILE",
            "OBJECTIVE",
            "Pick-up",
            "Datapad",
            "HRT",
            "Tungsten",
            "Valakkar",
            "Izlaak.",
        ] {
            let (kind, cleaned) = classify_name(raw);
            assert_eq!(kind, NameKind::WorldLabel, "{raw}");
            assert_eq!(
                cleaned.as_deref(),
                Some(raw.trim_end_matches('.').to_uppercase().as_str())
            );
            assert_eq!(classify_name_as_python(raw).0, NameKind::Player, "{raw}");
        }
        // Codes shaped like a serial (OM-1, NT-999-XV) were never players:
        // they are sorted as serials first, in the port as in the Python.
        assert_eq!(classify_name("OM-3").0, NameKind::ShipSerial);
        assert_eq!(classify_name("NT-999-XV").0, NameKind::ShipSerial);
        // The Python's own words are labels to both; words left out are
        // players to both; and only whole words count.
        assert_eq!(classify_name("GOLD").0, NameKind::WorldLabel);
        assert_eq!(classify_name_as_python("GOLD").0, NameKind::WorldLabel);
        for raw in [
            "GONZO",
            "BLADE",
            "CHECKMATE",
            "LORVILLE2",
            "IRONMAN",
            "XHOSTILE",
        ] {
            assert_eq!(classify_name(raw).0, NameKind::Player, "{raw}");
        }
        // Every word is upper case, one word, and none is in both lists.
        for (_, words) in IRIS_22_WORDS {
            for w in words.split(' ') {
                assert!(!w.is_empty() && w == w.to_uppercase(), "{w:?}");
                assert!(!is_world_label_as_python(w), "{w} is the Python's already");
            }
        }
        let n: usize = IRIS_22_WORDS
            .iter()
            .map(|(_, w)| w.split(' ').count())
            .sum();
        assert_eq!(n, 301);
    }

    #[test]
    fn a_label_read_in_part_is_told_by_its_letters() {
        for (read, label) in [
            ("ANVIL", "ANVIL"),
            ("ORIG", "ORIGIN"),
            ("COVA", "COVALEX"),
            ("WREC", "WRECKAGE"),
            ("_WRECKAGE", "WRECKAGE"),
            ("BEXALI", "BEXALITE"),
            ("TITANIU", "TITANIUM"),
            ("CONTAIN", "CONTAINER"),
        ] {
            assert_eq!(cut_label(read), Some(label), "{read}");
        }
        for read in [
            "ANVILHEAD", // more than the label
            "ORI",       // too short to say
            "BEXAL",     // three letters short
            "GOL",
            "LEVS",
            "STARWEAVER_9",
        ] {
            assert_eq!(cut_label(read), None, "{read}");
        }
        for w in DOUBTFUL_WORDS.split(' ') {
            assert_eq!(w, w.to_uppercase());
            assert!(
                !is_world_label(w) || w == "WRECKAGE",
                "{w} is a label anyway"
            );
        }
    }

    #[test]
    fn a_name_that_begins_with_a_label_is_no_part_of_it() {
        assert!(part_of_label("LORV", "LORVILLE"));
        assert!(part_of_label("ORVILLE", "LORVILLE"));
        assert!(part_of_label("_LORVILLE", "LORVILLE"));
        assert!(part_of_label("1LORVILLE", "LORVILLE"));
        assert!(!part_of_label("LORVILLE2", "LORVILLE"), "a name read short");
        assert!(!part_of_label("DIAMONDBACK", "DIAMOND"));
        assert!(!part_of_label("BGOLD", "GOLD"), "a short label says little");
        assert!(!part_of_label("VILLE", "LORVILLE"), "three letters gone");
        assert!(!part_of_label("LOR", "LORVILLE"));
        assert!(!part_of_label("LORVILLE", "LORVILLE"));
    }

    #[test]
    fn serials_take_the_ocrs_fullwidth_digits_as_python_does() {
        // re's \d is any decimal digit; PP-OCRv3 can read ０-９
        let serial = "SP-\u{ff19}\u{ff16}\u{ff19}\u{ff15}-PW";
        assert_eq!(
            classify_name_as_python(serial),
            (NameKind::ShipSerial, Some(serial.to_string()))
        );
        assert_eq!(
            classify_name_as_python("JR-\u{ff18}4").0,
            NameKind::ShipSerial
        );
        assert_eq!(classify_name_as_python("JR-X4").0, NameKind::Player);
    }
}
