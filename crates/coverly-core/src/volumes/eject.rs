//! Asking the system to eject a card (devices spec V32): it says when it can
//! be taken out, or which program does not let go of it. Nothing by force.

use std::ffi::OsString;
use std::io;
use std::path::Path;
#[cfg(any(target_os = "linux", test))]
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// What the system is given to do it.
const WAIT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EjectError {
    /// It is the disk of the system, or not one that is taken out.
    #[error("that disk is not ejected")]
    NotAllowed,
    /// Some program has it open; its name when the system tells it.
    #[error("a program is using the card")]
    InUse { by: Option<String> },
    /// The system lacks what ejects it.
    #[error("this system cannot eject it from here")]
    Unsupported,
    #[error("the system could not eject it")]
    Failed,
}

/// How a program that was run ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
    pub ok: bool,
    /// Both of its outputs.
    pub said: String,
}

/// Runs a program of the system; tests give their own.
pub type Run<'a> = &'a dyn Fn(&str, &[OsString]) -> io::Result<Ran>;

/// Ejects the volume mounted at `mount`, with the other ones of its disk.
/// It returns when it can be taken out.
pub fn eject(mount: &Path) -> Result<(), EjectError> {
    eject_with(mount, &run)
}

pub fn eject_with(mount: &Path, run: Run) -> Result<(), EjectError> {
    // The disk the system is on, whatever its name.
    if mount.parent().is_none() && !cfg!(windows) {
        return Err(EjectError::NotAllowed);
    }
    os_eject(mount, run)
}

pub(super) fn run(program: &str, args: &[OsString]) -> io::Result<Ran> {
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let since = Instant::now();
    // It says a line or two: its pipes hold them until it ends.
    while child.try_wait()?.is_none() {
        if since.elapsed() > WAIT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let done = child.wait_with_output()?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    Ok(Ran {
        ok: done.status.success(),
        said: format!("{}\n{}", text(&done.stdout), text(&done.stderr)),
    })
}

#[cfg_attr(windows, allow(dead_code))]
fn told(ran: io::Result<Ran>) -> Result<(), EjectError> {
    match ran {
        Ok(ran) if ran.ok => Ok(()),
        Ok(ran) => Err(why(&ran.said)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(EjectError::Unsupported),
        Err(_) => Err(EjectError::Failed),
    }
}

/// «dissented by PID 123 (/Applications/Some.app/Contents/MacOS/Some)».
#[cfg_attr(windows, allow(dead_code))]
fn why(said: &str) -> EjectError {
    let lower = said.to_lowercase();
    let by = said.split_once("dissented by PID").and_then(|(_, rest)| {
        let path = rest.split_once('(')?.1.split_once(')')?.0;
        let name = path.rsplit('/').next()?.trim();
        (!name.is_empty() && name != "kernel_task").then(|| name.to_string())
    });
    let busy = ["dissented", "busy", "in use", "couldn't be unmounted"];
    match by.is_some() || busy.iter().any(|b| lower.contains(b)) {
        true => EjectError::InUse { by },
        false => EjectError::Failed,
    }
}

#[cfg(target_os = "macos")]
fn os_eject(mount: &Path, run: Run) -> Result<(), EjectError> {
    told(run("/usr/sbin/diskutil", &["eject".into(), mount.into()]))
}

/// The others of its disk go first: a console's card has several.
#[cfg(target_os = "linux")]
fn os_eject(mount: &Path, run: Run) -> Result<(), EjectError> {
    let table = std::fs::read_to_string("/proc/self/mountinfo").map_err(|_| EjectError::Failed)?;
    let disk_of = |device: &str| {
        let name = Path::new(device).file_name()?;
        let real = std::fs::canonicalize(Path::new("/sys/class/block").join(name)).ok()?;
        // A disk without partitions is its own.
        match real.join("partition").exists() {
            true => real.parent().map(Path::to_path_buf),
            false => Some(real),
        }
    };
    let devices = devices_to_unmount(&table, mount, &disk_of).ok_or(EjectError::NotAllowed)?;
    for device in devices {
        let args = ["unmount", "--no-user-interaction", "-b", &device];
        told(run("udisksctl", &args.map(OsString::from)))?;
    }
    Ok(())
}

/// A field of the table of mounts as it is.
#[cfg(any(target_os = "linux", test))]
pub(super) fn plain(field: &str) -> String {
    (field.replace("\\040", " "))
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}

/// Every mounted device of the disk that `mount` is on, that one last.
/// `None`: nothing is mounted there, or the system is on that disk.
#[cfg(any(target_os = "linux", test))]
fn devices_to_unmount(
    table: &str,
    mount: &Path,
    disk_of: &dyn Fn(&str) -> Option<PathBuf>,
) -> Option<Vec<String>> {
    let mounts: Vec<(PathBuf, String)> = (table.lines())
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            let at = plain(left.split(' ').nth(4)?);
            let device = plain(right.split(' ').nth(1)?);
            (device.starts_with("/dev/")).then_some((PathBuf::from(at), device))
        })
        .collect();
    let own = mounts.iter().rfind(|(at, _)| at == mount)?.1.clone();
    let disk = disk_of(&own)?;
    let mut out: Vec<String> = Vec::new();
    for (at, device) in &mounts {
        if *device != own && disk_of(device).as_ref() != Some(&disk) {
            continue;
        }
        let of_system = ["/", "/boot", "/boot/efi", "/home", "/usr", "/var"];
        if of_system.iter().any(|s| at == Path::new(s)) {
            return None;
        }
        if *device != own && !out.contains(device) {
            out.push(device.clone());
        }
    }
    out.push(own);
    Some(out)
}

#[cfg(windows)]
fn os_eject(mount: &Path, _run: Run) -> Result<(), EjectError> {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
    use windows_sys::Win32::System::Ioctl::{
        FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    let text = mount.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let mut chars = text.chars();
    let (Some(letter), Some(':')) = (chars.next(), chars.next()) else {
        return Err(EjectError::Unsupported);
    };
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    if !letter.is_ascii_alphabetic()
        || system
            .to_uppercase()
            .starts_with(letter.to_ascii_uppercase())
    {
        return Err(EjectError::NotAllowed);
    }
    let volume = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(format!(r"\\.\{letter}:"))
        .map_err(|_| EjectError::Failed)?;
    let control = |code: u32| {
        let mut got = 0u32;
        // SAFETY: the handle is open while `volume` is, no buffer is given
        // and `got` lives across the call.
        let ok = unsafe {
            DeviceIoControl(
                volume.as_raw_handle(),
                code,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                &mut got,
                std::ptr::null_mut(),
            )
        };
        ok != 0
    };
    // It is refused while a program has a file of it open.
    let since = Instant::now();
    while !control(FSCTL_LOCK_VOLUME) {
        if since.elapsed() > Duration::from_secs(5) {
            return Err(EjectError::InUse { by: None });
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if !control(FSCTL_DISMOUNT_VOLUME) {
        return Err(EjectError::Failed);
    }
    // A reader that cannot push it out has let go of it all the same.
    let _ = control(IOCTL_STORAGE_EJECT_MEDIA);
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn os_eject(_: &Path, _: Run) -> Result<(), EjectError> {
    Err(EjectError::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::cell::RefCell;

    #[test]
    fn an_eject_refused_says_so() {
        let said = "Volume Untitled on disk4s1 failed to unmount: dissented by PID 812 \
                    (/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder)\n\
                    Dissenter parent PPID 1 (/sbin/launchd)";
        let by = |name: Option<&str>| EjectError::InUse {
            by: name.map(Into::into),
        };
        assert_eq!(why(said), by(Some("Finder")));
        assert_eq!(why("Error unmounting /dev/sdb1: target is busy"), by(None));
        assert_eq!(why("Unable to find disk for /x"), EjectError::Failed);
        let missing = || io::Error::from(io::ErrorKind::NotFound);
        assert_eq!(told(Err(missing())), Err(EjectError::Unsupported));
        let slow = io::Error::from(io::ErrorKind::TimedOut);
        assert_eq!(told(Err(slow)), Err(EjectError::Failed));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn it_asks_the_system_once_and_without_force() {
        let asked = RefCell::new(Vec::new());
        let run = |program: &str, args: &[OsString]| {
            (asked.borrow_mut()).push((program.to_string(), args.to_vec()));
            Ok(Ran {
                ok: true,
                said: String::new(),
            })
        };
        assert_eq!(eject_with(Path::new("/none/CARD A"), &run), Ok(()));
        let args = vec![OsString::from("eject"), "/none/CARD A".into()];
        assert_eq!(*asked.borrow(), [("/usr/sbin/diskutil".to_string(), args)]);
    }

    #[cfg(unix)]
    #[test]
    fn the_disk_of_the_system_is_never_ejected() {
        let asked = RefCell::new(0);
        let run = |_: &str, _: &[OsString]| {
            *asked.borrow_mut() += 1;
            Ok(Ran::default())
        };
        let refused = eject_with(Path::new("/"), &run);
        assert_eq!((refused, *asked.borrow()), (Err(EjectError::NotAllowed), 0));
    }

    #[test]
    fn every_partition_of_the_card_is_let_go() {
        let table = "22 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
                     30 22 0:5 / /proc rw - proc proc rw\n\
                     40 22 8:17 / /media/me/MISC rw - vfat /dev/sdb1 rw\n\
                     41 22 8:18 / /media/me/My\\040Roms rw - exfat /dev/sdb2 rw\n\
                     42 22 8:33 / /media/me/OTHER rw - vfat /dev/sdc1 rw\n";
        let disk_of = |device: &str| Some(PathBuf::from(&device[..device.len() - 1]));
        let of = |mount: &str| devices_to_unmount(table, Path::new(mount), &disk_of);
        assert_eq!(of("/media/me/My Roms").unwrap(), ["/dev/sdb1", "/dev/sdb2"]);
        assert_eq!(of("/media/me/OTHER").unwrap(), ["/dev/sdc1"]);
        assert_eq!(of("/"), None);
        assert_eq!(of("/not/mounted"), None);
    }
}
