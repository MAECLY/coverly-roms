//! Reading whole files for a copy to a card: their two sums in one pass, and
//! what was just written from the card itself, not from the memory of the
//! computer (devices spec V32).

use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use sha1::{Digest, Sha1};

use crate::identify::hash::hex_upper;
#[cfg(not(windows))]
use crate::organize::extract::bypass_cache;

/// A whole number of blocks of any disk: Windows reads past its memory only
/// in those.
const CHUNK: usize = 1 << 20;
const BLOCK: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Sums {
    pub size: u64,
    pub crc32: String,
    pub sha1: String,
}

impl Sums {
    pub fn of(bytes: &[u8]) -> Sums {
        Sums {
            size: bytes.len() as u64,
            crc32: format!("{:08X}", crc32fast::hash(bytes)),
            sha1: hex_upper(&Sha1::digest(bytes)),
        }
    }
}

/// Which side failed, or that the user stopped it.
#[derive(Debug)]
pub(super) enum Broke {
    From(io::Error),
    To(io::Error),
    Stopped,
}

/// Room for a chunk at an address that the disk takes as it is.
struct Buffer {
    bytes: Vec<u8>,
    start: usize,
}

impl Buffer {
    fn new() -> Buffer {
        let bytes = vec![0; CHUNK + BLOCK];
        let start = bytes.as_ptr().align_offset(BLOCK).min(BLOCK);
        Buffer { bytes, start }
    }

    fn chunk(&mut self) -> &mut [u8] {
        &mut self.bytes[self.start..self.start + CHUNK]
    }
}

/// Copies `from` into `to`, telling each chunk that is through, and says what
/// was read.
pub(super) fn pour(
    from: &mut impl Read,
    mut to: Option<&mut File>,
    cancel: &AtomicBool,
    through: &mut dyn FnMut(u64) -> io::Result<()>,
) -> Result<Sums, Broke> {
    let (mut crc, mut sha1) = (crc32fast::Hasher::new(), Sha1::new());
    let (mut buffer, mut size) = (Buffer::new(), 0u64);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Broke::Stopped);
        }
        let n = match from.read(buffer.chunk()) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(Broke::From(e)),
        };
        let read = &buffer.chunk()[..n];
        crc.update(read);
        sha1.update(read);
        if let Some(to) = to.as_deref_mut() {
            to.write_all(read).map_err(Broke::To)?;
        }
        size += n as u64;
        through(n as u64).map_err(Broke::To)?;
    }
    Ok(Sums {
        size,
        crc32: format!("{:08X}", crc.finalize()),
        sha1: hex_upper(&sha1.finalize()),
    })
}

/// Opens the file at `path` so that its bytes come from the disk.
#[cfg(not(windows))]
pub(super) fn open_past_memory(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(path)?;
    bypass_cache(&file);
    Ok(file)
}

#[cfg(windows)]
pub(super) fn open_past_memory(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_NO_BUFFERING, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    let open = |flags| File::options().read(true).custom_flags(flags).open(path);
    // Some disks of the network refuse it.
    open(FILE_FLAG_NO_BUFFERING | FILE_FLAG_OPEN_REPARSE_POINT)
        .or_else(|_| open(FILE_FLAG_OPEN_REPARSE_POINT))
}

/// The sums of a file of a card, read from the card.
pub(super) fn read_back(path: &Path, cancel: &AtomicBool) -> Result<Sums, Broke> {
    let mut file = open_past_memory(path).map_err(Broke::From)?;
    pour(&mut file, None, cancel, &mut |_| Ok(()))
}

/// The sums of `len` bytes of a file from `at`, a whole number of
/// [`CHUNK`]s; `past_memory`: read from the disk.
pub(super) fn read_piece(
    path: &Path,
    at: u64,
    len: u64,
    past_memory: bool,
    cancel: &AtomicBool,
) -> Result<Sums, Broke> {
    let open = |path| match past_memory {
        true => open_past_memory(path),
        false => File::open(path),
    };
    let mut file = open(path).map_err(Broke::From)?;
    file.seek(io::SeekFrom::Start(at)).map_err(Broke::From)?;
    pour(
        &mut Piece { file, left: len },
        None,
        cancel,
        &mut |_| Ok(()),
    )
}

/// What is left to read of a piece. It always asks for whole blocks, also when
/// the file ends before the piece does: Windows refuses anything else.
struct Piece {
    file: File,
    left: u64,
}

impl Read for Piece {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let ask = self.left.next_multiple_of(BLOCK as u64);
        let most = ask.min(to.len() as u64) as usize;
        let n = self.file.read(&mut to[..most])? as u64;
        let of_piece = n.min(self.left);
        self.left -= of_piece;
        Ok(of_piece as usize)
    }
}

/// Makes a file that must not exist, and that is not kept in memory.
pub(super) fn create_new(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(path)?;
    // What is written with memory is read back from it on macOS.
    #[cfg(target_os = "macos")]
    bypass_cache(&file);
    Ok(file)
}

/// Saves the names of a folder. Windows and some file systems have no way.
pub(super) fn sync_names(dir: &Path) -> io::Result<()> {
    if cfg!(windows) {
        return Ok(());
    }
    match File::open(dir)?.sync_all() {
        Err(e) if matches!(e.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput) => Ok(()),
        done => done,
    }
}

/// Saves where a file or folder that was just renamed begins, and its size.
/// On a FAT of Linux its new name says neither until the file itself is saved:
/// a card pulled out before that has it empty. To be called after
/// [`sync_names`], so that the old name is not there with the same bytes.
pub(super) fn sync_renamed(path: &Path) -> io::Result<()> {
    match cfg!(target_os = "linux") {
        true => sync_names(path),
        false => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// More than a chunk, and not a whole number of blocks.
    #[test]
    fn what_is_read_back_is_what_was_poured() {
        let tmp = tempfile::tempdir().unwrap();
        let bytes: Vec<u8> = (0..CHUNK * 2 + 777).map(|i| (i % 251) as u8).collect();
        let go = AtomicBool::new(false);
        let path = tmp.path().join("a");
        let mut out = create_new(&path).unwrap();
        let mut told = 0;
        let poured = pour(&mut &bytes[..], Some(&mut out), &go, &mut |n| {
            told += n;
            Ok(())
        })
        .unwrap();
        out.sync_all().unwrap();
        drop(out);
        assert_eq!(read_back(&path, &go).unwrap(), poured);
        assert_eq!(
            (poured.size, told),
            (bytes.len() as u64, bytes.len() as u64)
        );
        assert_eq!(poured.sha1, crate::write::sha1_hex(&bytes));
        assert_eq!(poured.crc32, format!("{:08X}", crc32fast::hash(&bytes)));
        assert_eq!(
            create_new(&path).unwrap_err().kind(),
            ErrorKind::AlreadyExists
        );
        let stop = AtomicBool::new(true);
        assert!(matches!(read_back(&path, &stop), Err(Broke::Stopped)));
    }

    /// Windows refuses a read past its memory that is not of whole blocks.
    #[test]
    fn the_end_of_a_file_is_read_as_a_piece() {
        let tmp = tempfile::tempdir().unwrap();
        let (path, go) = (tmp.path().join("a"), AtomicBool::new(false));
        let piece = CHUNK * 4;
        for size in [74, CHUNK, CHUNK * 3 + 777, piece - 1, piece, piece + 777] {
            let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            std::fs::write(&path, &bytes).unwrap();
            for at in (0..size).step_by(piece) {
                let own = Sums::of(&bytes[at..size.min(at + piece)]);
                for past_memory in [true, false] {
                    let read = read_piece(&path, at as u64, piece as u64, past_memory, &go);
                    assert_eq!(read.unwrap(), own, "{size} from {at}");
                }
            }
        }
    }
}
