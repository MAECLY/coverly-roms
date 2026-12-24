//! Coverly's own file on a card, as bytes (devices spec V45, V47): what is
//! written is read back, and nothing in it is trusted.

use std::io::Write;

use coverly_core::devices::card_format::{
    identity_bytes, index_bytes, parse_head, parse_identity, parse_index, CardId, CardIndex,
    Identity, IndexEntry, Parsed, ANCESTORS, COPY_MOST, HEAD,
};
use coverly_core::devices::evidence::Evidence;
use coverly_core::devices::Lineage;

const TODAY: i64 = 20_000;

fn entry(path: &str) -> IndexEntry {
    IndexEntry {
        path: path.into(),
        size: 1_000,
        mtime_ns: 1_704_110_400_000_000_000,
        day: TODAY,
        system: "gba".into(),
        folder: None,
        items: vec![Evidence::Prefix { crc32: 7 }, Evidence::Whole { yes: true }],
    }
}

fn index(files: &[IndexEntry]) -> Vec<u8> {
    index_bytes(&CardId::random(), None, files).0
}

fn ok(bytes: &[u8]) -> CardIndex {
    match parse_index(bytes, TODAY) {
        Parsed::Ok(index) => index,
        other => panic!("{other:?}"),
    }
}

fn damaged(bytes: &[u8]) -> bool {
    matches!(parse_index(bytes, TODAY), Parsed::Damaged)
}

/// An index with these lines, whatever they say, and a right SHA-1.
fn made(lines: &[u8], files: usize) -> Vec<u8> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(lines).unwrap();
    let body = z.finish().unwrap();
    let head = |sha1: &str| {
        format!(
            "{{\"coverly\":1,\"card\":\"{}\",\"no\":1,\"sha1\":\"{sha1}\",\"files\":{files},\
             \"body\":{},\"expanded\":{},\"from\":[]}}\n",
            "ab".repeat(16),
            body.len(),
            lines.len()
        )
    };
    let mut all = head("").into_bytes();
    all.extend(&body);
    let mut out = head(&coverly_core::write::sha1_hex(&all).to_lowercase()).into_bytes();
    out.extend(&body);
    out
}

fn line(path: &str) -> String {
    format!("{{\"p\":{path:?},\"s\":1,\"m\":1,\"d\":{TODAY},\"y\":\"gba\",\"e\":[]}}\n")
}

#[test]
fn what_is_written_is_read_back() {
    let identity = Identity {
        id: CardId::random(),
        total: Some(127_865_454_592),
        fat32: Some(true),
        os: "macos".into(),
    };
    let bytes = identity_bytes(&identity);
    assert!(bytes.len() < 512, "{}", bytes.len());
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.contains("Puedes borrarlo; no se pierde ningún juego."));
    assert!(text.contains("You can delete it; no game is lost."));
    assert!(text.ends_with("}\n"));
    assert!(matches!(parse_identity(&bytes), Parsed::Ok(i) if i == identity));

    let mut folder = entry("roms/wiiu/Pokémon/code/app.rpx");
    folder.folder = Some("roms/wiiu/Pokémon".into());
    let files = [entry("roms/gba/A.gba"), folder];
    let (bytes, line, left_out) = index_bytes(&identity.id, None, &files);
    let read = ok(&bytes);
    assert_eq!((read.files.as_slice(), left_out), (&files[..], 0));
    assert_eq!((&read.head.card, &read.head.line), (&identity.id, &line));
    assert_eq!((read.head.files, line.no), (2, 1));
    assert!(matches!(parse_head(&bytes), Parsed::Ok(h) if h == read.head));
}

#[test]
fn a_read_goes_as_a_day() {
    let mut e = entry("roms/gba/A.gba");
    e.items = vec![Evidence::Full {
        crc32: 1,
        read_at: TODAY * 86_400 + 4_321,
    }];
    let read = ok(&index(&[e]));
    assert_eq!(
        read.files[0].items,
        [Evidence::Full {
            crc32: 1,
            read_at: TODAY * 86_400
        }]
    );
}

#[test]
fn the_numbers_grow_and_carry_their_ancestors() {
    let id = CardId::random();
    let mut last: Option<Lineage> = None;
    let mut all = Vec::new();
    for i in 0..70 {
        let (bytes, line, _) = index_bytes(&id, last.as_ref(), &[entry(&format!("a/{i}.gba"))]);
        assert!(
            matches!(parse_head(&bytes[..bytes.len().min(HEAD)]), Parsed::Ok(h) if h.line == line)
        );
        all.push((line.no, line.sha1.clone()));
        last = Some(line);
    }
    let last = last.unwrap();
    assert_eq!((last.no, last.from.len()), (70, ANCESTORS));
    let before: Vec<_> = all.iter().rev().skip(1).take(ANCESTORS).cloned().collect();
    assert_eq!(last.from, before);
}

#[test]
fn any_changed_byte_is_damage() {
    let bytes = index(&[entry("roms/gba/A.gba"), entry("roms/gba/B.gba")]);
    ok(&bytes);
    for i in 0..bytes.len() {
        let mut bad = bytes.clone();
        bad[i] ^= 1;
        assert!(!matches!(parse_index(&bad, TODAY), Parsed::Ok(_)), "{i}");
    }
    let mut longer = bytes;
    longer.push(0);
    assert!(damaged(&longer));
}

#[test]
fn a_cut_or_empty_or_zeroed_file_is_damaged() {
    let bytes = index(&[entry("roms/gba/A.gba")]);
    let identity = identity_bytes(&Identity {
        id: CardId::random(),
        total: None,
        fat32: None,
        os: "linux".into(),
    });
    for n in [0, 1, 5, 12, bytes.len() / 2, bytes.len() - 1] {
        assert!(damaged(&bytes[..n]), "{n}");
    }
    for n in [0, 1, 5, 12, identity.len() / 2, identity.len() - 3] {
        assert!(
            matches!(parse_identity(&identity[..n]), Parsed::Damaged),
            "{n}"
        );
    }
    assert!(damaged(&[0; 4_096]));
    assert!(matches!(parse_identity(&[0; 4_096]), Parsed::Damaged));
}

#[test]
fn a_newer_format_is_newer() {
    let index = b"{\"coverly\":2,\"something\":{\"new\":[1,2]}}\nxyz";
    assert!(matches!(parse_index(index, TODAY), Parsed::Newer));
    assert!(matches!(parse_head(index), Parsed::Newer));
    let identity = b"{\n  \"coverly\": 12,\n  \"id\": 3\n}\n";
    assert!(matches!(parse_identity(identity), Parsed::Newer));
}

#[test]
fn a_file_that_is_not_ours_is_foreign() {
    for bytes in [
        &b"hola"[..],
        b"\x89PNG\r\n\x1a\n0000",
        b"{\"name\":\"x\"}",
        b"[1,2,3]",
    ] {
        assert!(matches!(parse_index(bytes, TODAY), Parsed::Foreign));
        assert!(matches!(parse_identity(bytes), Parsed::Foreign));
    }
}

#[test]
fn files_made_to_harm_are_refused() {
    ok(&made(line("roms/gba/A.gba").as_bytes(), 1));
    for path in [
        "..", "../a", "/a", "a/../b", "a/..", "", "a//b", "./a", "a/", "a\0b",
    ] {
        assert!(damaged(&made(line(path).as_bytes(), 1)), "{path:?}");
    }
    let twice = format!("{}{}", line("a/b"), line("a/b"));
    assert!(damaged(&made(twice.as_bytes(), 2)));
    // Two files where capitals count.
    let two = format!("{}{}", line("a/b"), line("a/B"));
    assert_eq!(ok(&made(two.as_bytes(), 2)).files.len(), 2);
    assert!(damaged(&made(line("a/b").as_bytes(), 2)), "a wrong count");
    let long = line(&"x".repeat(4_096));
    assert!(damaged(&made(long.as_bytes(), 1)));
    let many: String = (0..200_001).map(|i| line(&i.to_string())).collect();
    assert!(damaged(&made(many.as_bytes(), 200_001)));
    // 70 MB of nothing in a few KB.
    assert!(damaged(&made(&vec![b'\n'; 70_000_000], 1)));
    let card = "ab".repeat(16);
    let wrong = String::from_utf8_lossy(&index(&[])).replace("\"card\":\"", "\"card\":\"../");
    assert!(!wrong.contains(&card));
    assert!(matches!(parse_head(wrong.as_bytes()), Parsed::Damaged));
}

#[test]
fn entries_that_say_nothing_are_dropped() {
    let mut future = entry("roms/gba/future.gba");
    future.day = TODAY + 2;
    let mut tomorrow = entry("roms/gba/tomorrow.gba");
    tomorrow.day = TODAY + 1;
    let sheet = |path: &str, name: &str| IndexEntry {
        items: vec![Evidence::Sheet {
            names: vec![name.into()],
        }],
        ..entry(path)
    };
    let mut elsewhere = entry("roms/ps3/A/B.bin");
    elsewhere.folder = Some("roms/ps3/C".into());
    let read = ok(&index(&[
        future,
        tomorrow,
        sheet("roms/psx/1.cue", "../x.bin"),
        sheet("roms/psx/2.cue", "C:\\Users\\x\\x.bin"),
        sheet("roms/psx/3.cue", "/Users/x/x.bin"),
        sheet("roms/psx/4.cue", "x.bin"),
        elsewhere,
        entry("roms/switch/prod.keys"),
    ]));
    let left: Vec<&str> = read.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(left, ["roms/gba/tomorrow.gba", "roms/psx/4.cue"]);
}

/// Made-up games with what a read learns of each.
fn games(n: usize) -> Vec<IndexEntry> {
    let mut x = 0x2545_F491u32;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x
    };
    let words = [
        "Dragon", "Quest", "Super", "World", "Legend", "Star", "Racing", "Final", "Metal", "Ninja",
        "Castle", "Island", "Battle", "Magic", "Kingdom", "Shadow",
    ];
    (0..n)
        .map(|i| {
            let word = |v: u32| words[v as usize % words.len()];
            let (a, b, c) = (next(), next(), next());
            IndexEntry {
                path: format!(
                    "Roms/SYS{:02}/{} {} {} {i} (Europe).zip",
                    i * 20 / n,
                    word(a),
                    word(b),
                    word(c)
                ),
                size: u64::from(next() % 9_000_000),
                mtime_ns: 1_600_000_000_000_000_000 + i64::from(next() / 2) * 2_000_000_000 / 100,
                day: TODAY - i64::from(next() % 5),
                system: format!("sys{:02}", i * 20 / n),
                folder: None,
                items: vec![
                    Evidence::Prefix { crc32: next() },
                    Evidence::Listed {
                        crc32: next(),
                        size: u64::from(next() % 9_000_000),
                    },
                    Evidence::Whole { yes: true },
                ],
            }
        })
        .collect()
}

#[test]
fn it_fits_in_four_megabytes() {
    let id = CardId::random();
    let (bytes, _, left_out) = index_bytes(&id, None, &games(40_000));
    println!("40,000 files: {} bytes", bytes.len());
    assert!(
        (bytes.len() <= COPY_MOST, left_out) == (true, 0),
        "{left_out}"
    );
    let many = games(150_000);
    let (bytes, _, left_out) = index_bytes(&id, None, &many);
    assert!(bytes.len() <= COPY_MOST && left_out > 0, "{left_out}");
    assert_eq!(ok(&bytes).files.len(), 150_000 - left_out);
}

#[test]
fn an_entry_too_long_to_be_read_is_not_written() {
    let mut long = entry("roms/psx/Many.m3u");
    long.items = vec![Evidence::Sheet {
        names: (0..400).map(|i| format!("Disc {i}.chd")).collect(),
    }];
    let (bytes, _, left_out) =
        index_bytes(&CardId::random(), None, &[entry("roms/gba/A.gba"), long]);
    assert_eq!((ok(&bytes).files.len(), left_out), (1, 1));
}
