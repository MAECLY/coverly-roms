//! An archive of a disc system that cannot be opened.
#![cfg(unix)]

#[path = "library_fx/mod.rs"]
mod library_fx;

use std::io::Write;
use std::os::unix::fs::PermissionsExt;

use library_fx::{fx, rescan, write_file, Fx};

fn zipped() -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let plain = zip::write::SimpleFileOptions::default();
    w.start_file("Packed.chd", plain).unwrap();
    w.write_all(b"a disc").unwrap();
    w.finish().unwrap().into_inner()
}

fn there(f: &Fx) -> Vec<String> {
    let sql = "SELECT rel_path FROM games WHERE missing_since IS NULL ORDER BY rel_path";
    let mut q = f.db.conn().prepare(sql).unwrap();
    let rows = q.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

/// It is kept as it was, and the game deleted beside it is gone.
#[test]
fn it_protects_itself_and_not_its_folder() {
    let mut f = fx();
    let root = f.card.join("R");
    write_file(&root, "PS1/Gone.chd", "one");
    write_file(&root, "PS1/Stays.chd", "two");
    let zip = root.join("PS1/Packed.zip");
    std::fs::write(&zip, zipped()).unwrap();
    rescan(&mut f, 1);
    let all = ["PS1/Gone.chd", "PS1/Packed.zip", "PS1/Stays.chd"];
    assert_eq!(there(&f), all);

    std::fs::set_permissions(&zip, std::fs::Permissions::from_mode(0o000)).unwrap();
    std::fs::remove_file(root.join("PS1/Gone.chd")).unwrap();
    let as_root = std::fs::File::open(&zip).is_ok();
    rescan(&mut f, 2);
    std::fs::set_permissions(&zip, std::fs::Permissions::from_mode(0o644)).unwrap();
    if !as_root {
        assert_eq!(there(&f), all[1..]);
    }
}
