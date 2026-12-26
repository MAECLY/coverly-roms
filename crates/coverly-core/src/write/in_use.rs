//! Whether a program has a file open. One that keeps it open for as long as
//! a game runs goes on writing in it after it was renamed, and also after it
//! was deleted: what it writes then is lost, and nothing about the file says
//! so. Only the system knows who has it.
//!
//! What this cannot see: the programs of other users (and of the system), a
//! file of a network share that another computer has open, one that a
//! program mapped in memory and closed (macOS and Linux; Windows refuses to
//! delete it), and on Linux what runs in another process namespace. A file
//! that cannot be asked about counts as not open.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// A file is only open when it still is after these: an indexer, an
/// antivirus or a preview reads it and lets it go.
const WAITS: [Duration; 3] = [
    Duration::from_millis(30),
    Duration::from_millis(70),
    Duration::from_millis(100),
];

/// The files of `paths` that a program has open, asked once for all.
pub(super) fn open_among<'p>(paths: impl IntoIterator<Item = &'p Path>) -> Vec<PathBuf> {
    let mut open: Vec<PathBuf> = paths.into_iter().map(Path::to_path_buf).collect();
    for wait in WAITS {
        platform::keep_open(&mut open);
        if open.is_empty() {
            return open;
        }
        std::thread::sleep(wait);
    }
    platform::keep_open(&mut open);
    open
}

/// Whether a program has any of `paths` open.
pub(crate) fn any_open<'p>(paths: impl IntoIterator<Item = &'p Path>) -> bool {
    !open_among(paths).is_empty()
}

/// [`open_among`] of one file.
pub(super) fn is_open(path: &Path) -> bool {
    !open_among([path]).is_empty()
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod platform {
    use std::collections::HashSet;
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::path::PathBuf;

    /// The volume and the number of a file. The volume as macOS gives it to
    /// `libproc`: in 32 bits.
    type FileId = (u32, u64);

    fn id(m: &fs::Metadata) -> FileId {
        (m.dev() as u32, m.ino())
    }

    /// Leaves in `paths` the files that are open now.
    pub(super) fn keep_open(paths: &mut Vec<PathBuf>) {
        let of = |p: &PathBuf| {
            let m = fs::symlink_metadata(p).ok()?;
            m.file_type().is_file().then(|| id(&m))
        };
        let wanted: HashSet<FileId> = paths.iter().filter_map(of).collect();
        let mut open = HashSet::new();
        if !wanted.is_empty() {
            each_open(|file| {
                if wanted.contains(&file) {
                    open.insert(file);
                }
            });
        }
        paths.retain(|p| of(p).is_some_and(|file| open.contains(&file)));
    }

    /// Tells `f` every file that a process of this user has open. What this
    /// process only reads (a scan, a hash) is left out: it writes nothing.
    #[cfg(target_os = "macos")]
    fn each_open(mut f: impl FnMut(FileId)) {
        use std::mem::{size_of, MaybeUninit};

        /// `PROC_PIDFDVNODEINFO` of `<sys/proc_info.h>`.
        const FD_VNODE_INFO: libc::c_int = 1;
        /// `struct proc_fileinfo`.
        #[repr(C)]
        struct FileInfo {
            openflags: u32,
            status: u32,
            offset: i64,
            kind: i32,
            guardflags: u32,
        }
        /// `struct vnode_fdinfo`.
        #[repr(C)]
        struct VnodeFdInfo {
            file: FileInfo,
            vnode: libc::vnode_info,
        }
        const FD: usize = size_of::<libc::proc_fdinfo>();
        const WRITES: u32 = 2; // FWRITE

        let mut pids: Vec<libc::pid_t> = Vec::new();
        loop {
            pids.resize(pids.len() + 4096, 0);
            let room = (pids.len() * size_of::<libc::pid_t>()) as libc::c_int;
            // SAFETY: the buffer has `room` bytes.
            let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), room) };
            let n = usize::try_from(n).unwrap_or(0);
            if n < pids.len() {
                pids.truncate(n);
                break;
            }
        }
        let own = std::process::id();
        let mut fds: Vec<libc::proc_fdinfo> = Vec::new();
        for pid in pids {
            let own = u32::try_from(pid) == Ok(own);
            // Until the list does not fill its room: it is whole then. A
            // process of another user says nothing.
            loop {
                let room = fds.capacity().max(256);
                fds.clear();
                fds.reserve(room);
                let bytes = (room * FD) as libc::c_int;
                // SAFETY: the buffer has room for `bytes` bytes, and the
                // system fills whole entries of plain numbers.
                let n = unsafe {
                    let to = fds.as_mut_ptr().cast();
                    libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, to, bytes)
                };
                let n = usize::try_from(n).unwrap_or(0) / FD;
                if n < room {
                    // SAFETY: the first `n` entries were filled.
                    unsafe { fds.set_len(n) };
                    break;
                }
                fds.reserve(room * 2);
            }
            for fd in &fds {
                if fd.proc_fdtype != libc::PROX_FDTYPE_VNODE as u32 {
                    continue;
                }
                let mut info = MaybeUninit::<VnodeFdInfo>::uninit();
                let size = size_of::<VnodeFdInfo>() as libc::c_int;
                // SAFETY: the buffer has `size` bytes.
                let n = unsafe {
                    let to = info.as_mut_ptr().cast();
                    libc::proc_pidfdinfo(pid, fd.proc_fd, FD_VNODE_INFO, to, size)
                };
                if n != size {
                    continue;
                }
                // SAFETY: filled whole.
                let info = unsafe { info.assume_init() };
                // Who only waits for changes (Finder) has it open in name.
                let watches = info.file.openflags & libc::O_EVTONLY as u32 != 0;
                if !watches && !(own && info.file.openflags & WRITES == 0) {
                    let stat = &info.vnode.vi_stat;
                    f((stat.vst_dev, stat.vst_ino));
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn each_open(mut f: impl FnMut(FileId)) {
        /// The octal `flags:` line of `/proc/<pid>/fdinfo/<fd>`.
        fn only_reads(info: &str) -> bool {
            let flags = info.lines().find_map(|l| l.strip_prefix("flags:"));
            flags
                .and_then(|l| i32::from_str_radix(l.trim(), 8).ok())
                .is_some_and(|flags| flags & libc::O_ACCMODE == libc::O_RDONLY)
        }
        let own = std::process::id().to_string();
        for process in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let name = process.file_name();
            let Some(pid) = name.to_str().filter(|n| n.parse::<u32>().is_ok()) else {
                continue;
            };
            // A process of another user says nothing.
            let fds = fs::read_dir(process.path().join("fd"));
            for fd in fds.into_iter().flatten().flatten() {
                // Follows it to the file, whatever its name is by now.
                let Ok(meta) = fs::metadata(fd.path()) else {
                    continue;
                };
                let reads = || {
                    let info = process.path().join("fdinfo").join(fd.file_name());
                    fs::read_to_string(info).is_ok_and(|i| only_reads(&i))
                };
                if meta.is_file() && !(pid == own && reads()) {
                    f(id(&meta));
                }
            }
        }
    }
}

/// Opened for this moment with no one else allowed: Windows refuses it while
/// any other handle is there, of whatever user, also one that lets the file
/// be renamed and deleted.
#[cfg(windows)]
mod platform {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::PathBuf;

    const SHARING_VIOLATION: i32 = 32;

    pub(super) fn keep_open(paths: &mut Vec<PathBuf>) {
        paths.retain(|p| {
            let alone = OpenOptions::new().read(true).share_mode(0).open(p);
            alone.is_err_and(|e| e.raw_os_error() == Some(SHARING_VIOLATION))
        });
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod platform {
    pub(super) fn keep_open(paths: &mut Vec<std::path::PathBuf>) {
        paths.clear();
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux", windows)))]
mod tests {
    use super::*;
    use std::fs::{self, File};

    #[test]
    fn a_file_is_open_until_it_is_closed_whatever_its_name() {
        let tmp = tempfile::TempDir::new().unwrap();
        let [a, b, c] = ["a.sav", "b.sav", "c.sav"].map(|n| tmp.path().join(n));
        for p in [&a, &b] {
            fs::write(p, b"save").unwrap();
        }
        assert!(open_among([a.as_path(), &b, &c]).is_empty());
        let file = File::options().write(true).open(&a).unwrap();
        assert_eq!(open_among([a.as_path(), &b, &c]), [&*a]);
        fs::rename(&a, &c).unwrap();
        assert_eq!(open_among([a.as_path(), &b, &c]), [&*c]);
        assert!(is_open(&c) && !is_open(&b));
        drop(file);
        assert!(!is_open(&c));
    }

    /// The hashes and the scans of Coverly read while a job moves.
    #[cfg(unix)]
    #[test]
    fn what_coverly_itself_only_reads_is_not_in_use() {
        let tmp = tempfile::TempDir::new().unwrap();
        let rom = tmp.path().join("a.iso");
        fs::write(&rom, b"rom").unwrap();
        let _reads = File::open(&rom).unwrap();
        assert!(!is_open(&rom));
    }

    /// More files open than the first list has room for.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_process_with_many_files_open_is_read_whole() {
        let tmp = tempfile::TempDir::new().unwrap();
        // The usual limit of a process is 256: raised as far as it goes.
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: plain calls with a valid struct.
        unsafe {
            libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit);
            limit.rlim_cur = limit.rlim_max.min(4096);
            libc::setrlimit(libc::RLIMIT_NOFILE, &limit);
        }
        let other = tmp.path().join("other");
        fs::write(&other, b"x").unwrap();
        let _many: Vec<File> = (0..600).map(|_| File::open(&other).unwrap()).collect();
        let last = tmp.path().join("last.sav");
        let _open = File::create(&last).unwrap();
        assert!(is_open(&last));
    }
}
