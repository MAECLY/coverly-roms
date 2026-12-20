//! The RetroAchievements hash, ported from rcheevos (tanda D spec §4, T1).
//! Expected values are copied from rcheevos `test/hash/test_rc_hash_rom.c`
//! at commit `5af87f64` (MIT, Copyright (c) 2018 RetroAchievements.org).

#[path = "rahash_data/mod.rs"]
mod rahash_data;

use std::io::Write;

use coverly_core::identify::rahash::{
    algo_of, arcade_hash, hash_buffer, hash_path, ra_console, RaAlgo, RaConsole, RaHash,
    RA_UNSUPPORTED,
};
use coverly_core::systems::SystemDb;
use md5::{Digest, Md5};
use rahash_data::*;

fn hashed(s: &str) -> RaHash {
    RaHash::Hashed(s.to_string())
}

fn md5_hex(bytes: &[u8]) -> String {
    Md5::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn temp_file(bytes: &[u8], name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join(name);
    std::fs::File::create(&p).unwrap().write_all(bytes).unwrap();
    (dir, p)
}

#[test]
fn nes_32k() {
    let want = hashed("6a2305a2b6675a97ff792709be1ca857");
    assert_eq!(hash_buffer(RaAlgo::Nes, &nes(32, false)), want);
    assert_eq!(hash_buffer(RaAlgo::Nes, &nes(32, true)), want);
    let (_d, p) = temp_file(&nes(32, true), "test.nes");
    assert_eq!(hash_path(RaAlgo::Nes, &p).unwrap(), want);
}

#[test]
fn nes_256k() {
    assert_eq!(
        hash_buffer(RaAlgo::Nes, &nes(256, false)),
        hashed("545d527301b8ae148153988d6c4fcb84")
    );
}

#[test]
fn fds_two_sides() {
    let want = hashed("fd770d4d34c00760fabda6ad294a8f0b");
    assert_eq!(hash_buffer(RaAlgo::Nes, &fds(2, false)), want);
    assert_eq!(hash_buffer(RaAlgo::Nes, &fds(2, true)), want);
}

#[test]
fn full_file_vectors() {
    for (size, md5) in [
        (2048, "02c3f2fa186388ba8eede9147fb431c4"),
        (4096, "572686c3a073162e4ec6eff86e6f6e3a"),
        (16384, "455f07d8500f3fabc54906737866167f"),
        (131072, "a0f425b23200568132ba76b2405e3933"),
        (1048576, "da9461b3b0f74becc3ccf6c2a094c516"),
        (53654, "a9aab505e92edc034d3c732869159789"),
    ] {
        assert_eq!(
            hash_buffer(RaAlgo::Full, &generic(size)),
            hashed(md5),
            "{size}"
        );
    }
    let (_d, p) = temp_file(&generic(131072), "test.gb");
    assert_eq!(
        hash_path(RaAlgo::Full, &p).unwrap(),
        hashed("a0f425b23200568132ba76b2405e3933")
    );
}

#[test]
fn empty_full_file_is_md5_of_nothing() {
    assert_eq!(
        hash_buffer(RaAlgo::Full, &[]),
        hashed("d41d8cd98f00b204e9800998ecf8427e")
    );
}

#[test]
fn nds_and_nds_supercard() {
    let want = hashed("56b30c276cba4affa886bd38e8e34d7e");
    let image = nds(2, 1_234_567, 654_321);
    assert_eq!(hash_buffer(RaAlgo::Nds, &image), want);
    let (_d, p) = temp_file(&image, "game.nds");
    assert_eq!(hash_path(RaAlgo::Nds, &p).unwrap(), want);
    let mut sc = vec![0u8; 512];
    sc[0] = 0x2E;
    sc[3] = 0xEA;
    sc[0xB0] = 0x44;
    sc[0xB1] = 0x46;
    sc[0xB2] = 0x96;
    sc.extend_from_slice(&image);
    let (_d2, p2) = temp_file(&sc, "game.nds");
    assert_eq!(hash_path(RaAlgo::Nds, &p2).unwrap(), want);
}

#[test]
fn nds_hostile_sizes_are_unsupported() {
    // ARM9 + ARM7 above 16 MiB.
    let image = nds(1, 9 * 1024 * 1024, 9 * 1024 * 1024);
    assert_eq!(hash_buffer(RaAlgo::Nds, &image), RaHash::Unsupported);
    // Shorter than a header.
    assert_eq!(hash_buffer(RaAlgo::Nds, &[0u8; 100]), RaHash::Unsupported);
    // Offsets past the end of the file never panic: rcheevos hashes what it
    // reads (nothing) plus the zero-padded icon block.
    let mut image = nds(1, 1000, 1000);
    image[0x20..0x24].copy_from_slice(&0x7FFF_0000u32.to_le_bytes());
    image[0x68..0x6C].copy_from_slice(&0x7FFF_FFF0u32.to_le_bytes());
    let (_d, p) = temp_file(&image, "x.nds");
    assert!(matches!(
        hash_path(RaAlgo::Nds, &p).unwrap(),
        RaHash::Hashed(_)
    ));
}

#[test]
fn atari_7800_with_header() {
    let want = hashed("455f07d8500f3fabc54906737866167f");
    assert_eq!(hash_buffer(RaAlgo::A7800, &a7800(16, false)), want);
    assert_eq!(hash_buffer(RaAlgo::A7800, &a7800(16, true)), want);
}

#[test]
fn lynx_with_header() {
    let body = generic(131072);
    let mut with = b"LYNX\0".to_vec();
    with.resize(64, 0);
    with.extend_from_slice(&body);
    assert_eq!(hash_buffer(RaAlgo::Lynx, &with), hashed(&md5_hex(&body)));
    // «LYNX» followed by anything but a NUL is not the header.
    let mut not = b"LYNXA".to_vec();
    not.resize(64, 0);
    not.extend_from_slice(&body);
    assert_eq!(hash_buffer(RaAlgo::Lynx, &not), hashed(&md5_hex(&not)));
}

#[test]
fn n64_three_orders_same_hash() {
    let want = hashed("06096d7ce21cb6bcde38391534c4eb91");
    for image in [&N64_Z64[..], &N64_V64[..], &N64_N64[..]] {
        assert_eq!(hash_buffer(RaAlgo::N64, image), want);
        let (_d, p) = temp_file(image, "game.n64");
        assert_eq!(hash_path(RaAlgo::N64, &p).unwrap(), want);
    }
    assert_eq!(
        hash_buffer(RaAlgo::N64, &N64_NDD),
        hashed("a698b32a52970d8a52a5a52c83acc2a9")
    );
    let mut bad = N64_Z64;
    bad[0] = 0x12;
    assert_eq!(hash_buffer(RaAlgo::N64, &bad), RaHash::NotConsoleRom);
    // A big byte-swapped file streams in chunks with the same result as
    // its z64 form.
    let z64 = generic(200_000 * 4);
    let mut z = z64.clone();
    z[0] = 0x80;
    z[1] = 0x37;
    let v64: Vec<u8> = z.chunks(2).flat_map(|c| [c[1], c[0]]).collect();
    let (_d, p) = temp_file(&v64, "big.v64");
    assert_eq!(hash_path(RaAlgo::N64, &p).unwrap(), hashed(&md5_hex(&z)));
}

#[test]
fn snes_header_rule_is_rcheevos_not_coverly() {
    assert_eq!(
        hash_buffer(RaAlgo::Snes, &generic(524288)),
        hashed("68f0f13b598e0b66461bc578375c3888")
    );
    assert_eq!(
        hash_buffer(RaAlgo::Snes, &generic(524288 + 512)),
        hashed("258c93ebaca1c3f488ab48218e5e8d38")
    );
    // 1 049 088 = 1 MiB + 512: stripped.
    let mut big = vec![0xAAu8; 512];
    let body = generic(1_048_576);
    big.extend_from_slice(&body);
    assert_eq!(hash_buffer(RaAlgo::Snes, &big), hashed(&md5_hex(&body)));
    // 1 536 = 1 024 + 512: Coverly's copier rule would strip it; rcheevos
    // (size % 0x2000 == 512) does not.
    let small = generic(1536);
    assert_eq!(hash_buffer(RaAlgo::Snes, &small), hashed(&md5_hex(&small)));
}

#[test]
fn pce_header_by_size_bit() {
    assert_eq!(
        hash_buffer(RaAlgo::Pce, &generic(524288 + 512)),
        hashed("258c93ebaca1c3f488ab48218e5e8d38")
    );
    assert_eq!(
        hash_buffer(RaAlgo::Pce, &generic(491520 + 512)),
        hashed("ebb565a7f964ccdfaecdce0d6ed540af")
    );
    let mut with = vec![0u8; 512];
    let body = generic(1_048_576);
    with.extend_from_slice(&body);
    assert_eq!(hash_buffer(RaAlgo::Pce, &with), hashed(&md5_hex(&body)));
}

#[test]
fn scv_header() {
    let mut image = generic(32768 + 32);
    image[..32].copy_from_slice(b"EmuSCV....CART..................");
    assert_eq!(
        hash_buffer(RaAlgo::Scv, &image),
        hashed("4309c9844b44f9ff8256dfc04687b8fd")
    );
}

#[test]
fn full_file_caps_at_64_mib() {
    let mut big = vec![0x11u8; 64 * 1024 * 1024 + 1];
    *big.last_mut().unwrap() = 0x22;
    let want = md5_hex(&big[..64 * 1024 * 1024]);
    assert_eq!(hash_buffer(RaAlgo::Full, &big), hashed(&want));
    let (_d, p) = temp_file(&big, "big.bin");
    assert_eq!(hash_path(RaAlgo::Full, &p).unwrap(), hashed(&want));
}

#[test]
fn arcade_names() {
    let plain = "c8d46d341bea4fd5bff866a65ff8aea9";
    let nes_game = "9b7aad36b365712fc93728088de4c209";
    assert_eq!(arcade_hash("game.zip", None), plain);
    assert_eq!(arcade_hash("game.7z", Some("roms")), plain);
    assert_eq!(arcade_hash("game", Some("games")), plain);
    assert_eq!(arcade_hash("game.zip", Some("nes")), nes_game);
    assert_eq!(arcade_hash("game.zip", Some("NES")), nes_game);
    assert_eq!(arcade_hash("game.zip", Some("snes")), plain);
    assert_eq!(arcade_hash("game.zip", Some("nes2")), plain);
    for (folder, md5) in [
        ("chf", "6ef57f16562ea0c7f49d93853b313e32"),
        ("channelf", "7b6506637a0cc79bd1d24a43a34fa3b9"),
        ("coleco", "c546f63ae7de98add4b9f221a4749260"),
        ("colecovision", "47279207b94dbf2a45cb13efa56d685e"),
        ("msx", "59ab85f6b56324fd81b4e324b804c29f"),
        ("msx1", "33328d832dcb0854383cdd4a4565c459"),
        ("pce", "c414a783f3983bbe2e9e01d9d5320c7e"),
        ("pcengine", "49370c3cbe98bdcdce545c68379487db"),
        ("sgx", "db545ab29694bfda1010317d4bac83b8"),
        ("supergrafx", "5665c9ef4c2f6609d8e420c4d86ba692"),
        ("tg16", "8b6c5c2e54915be2cdba63973862e143"),
        ("fds", "c0c135a97e8c577cfdf9204823ff211f"),
        ("gamegear", "f6f471e952b8103032b723f57bdbe767"),
        ("mastersystem", "f4805afe0ff5647140a26bd0a1057373"),
        ("sms", "43f35f575dead94dd2f42f9caf69fe5a"),
        ("megadriv", "f99d0aaf12ba3eb6ced9878c76692c63"),
        ("megadrive", "73eb5d7034b382093b1d36414d9e84e4"),
        ("genesis", "b62f810c63e1cba7f5b7569643bec236"),
        ("sg1000", "e8f6c711c4371f09537b4f2a7a304d6c"),
        ("spectrum", "a5f62157b2617bd728c4b1bc885c29e9"),
        ("ngp", "d4133b74c4e57274ca514e27a370dcb6"),
    ] {
        assert_eq!(arcade_hash("game.zip", Some(folder)), md5, "{folder}");
    }
    assert_eq!(arcade_hash("1942.zip", Some("roms")), md5_hex(b"1942"));
    // Multi-byte folder and file names never panic.
    let _ = arcade_hash("ゲーム.zip", Some("ñandú日本"));
    let _ = arcade_hash("é", Some("é"));
    let (_d, p) = temp_file(b"x", "smb.zip");
    let nes_dir = p.parent().unwrap().join("nes");
    std::fs::create_dir_all(&nes_dir).unwrap();
    std::fs::write(nes_dir.join("smb.zip"), b"x").unwrap();
    assert_eq!(
        hash_path(RaAlgo::Arcade, &nes_dir.join("smb.zip")).unwrap(),
        hashed(&md5_hex(b"nes_smb"))
    );
}

#[test]
fn console_map_covers_every_system() {
    let db = SystemDb::builtin();
    for system in db.all() {
        let mapped = ra_console(&system.id).is_some();
        let listed = RA_UNSUPPORTED.contains(&system.id.as_str());
        assert!(
            mapped != listed,
            "{} must either map to a console or be listed unsupported",
            system.id
        );
    }
    assert_eq!(ra_console("nes"), Some(RaConsole(7)));
    assert_eq!(ra_console("snes"), Some(RaConsole(3)));
    assert_eq!(ra_console("mame"), Some(RaConsole(27)));
    assert_eq!(ra_console("fds"), Some(RaConsole(81)));
    assert_eq!(ra_console("psx"), Some(RaConsole(12)));
    assert_eq!(ra_console("not-a-system"), None);
}

#[test]
fn algo_of_cases() {
    assert_eq!(algo_of(RaConsole(7), "nes"), Some(RaAlgo::Nes));
    assert_eq!(algo_of(RaConsole(7), "zip"), Some(RaAlgo::Nes));
    assert_eq!(algo_of(RaConsole(7), "7z"), None);
    assert_eq!(algo_of(RaConsole(3), "sfc"), Some(RaAlgo::Snes));
    assert_eq!(algo_of(RaConsole(4), "gb"), Some(RaAlgo::Full));
    assert_eq!(algo_of(RaConsole(27), "zip"), Some(RaAlgo::Arcade));
    assert_eq!(algo_of(RaConsole(27), "neo"), None);
    assert_eq!(algo_of(RaConsole(71), "hex"), None);
    assert_eq!(algo_of(RaConsole(12), "cue"), Some(RaAlgo::Psx));
    assert_eq!(algo_of(RaConsole(12), "chd"), None);
    assert_eq!(algo_of(RaConsole(40), "gdi"), None);
    assert_eq!(algo_of(RaConsole(4), "cue"), None);
}
