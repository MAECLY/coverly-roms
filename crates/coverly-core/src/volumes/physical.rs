//! On which physical disks a path is. A card with several partitions, or a
//! container with several volumes, is taken out whole: what else is on it
//! goes too (devices spec V32).

use std::collections::BTreeSet;
use std::path::Path;

/// The disks by the names that the system gives them. None at all: it is on
/// another computer.
pub type Disks = BTreeSet<String>;

/// Why a disk is not taken out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shared {
    /// It also has a location of the library.
    Library,
    /// It also has the system, or what is of the user or of Coverly.
    System,
    /// The system does not say on which disk something of these is.
    Unknown,
}

impl Shared {
    pub fn key(self) -> &'static str {
        match self {
            Shared::Library => "library",
            Shared::System => "system",
            Shared::Unknown => "unknown",
        }
    }
}

/// Whether the disk of `mount` can be taken out without taking anything of
/// `library` or of `system` with it.
pub fn is_apart(
    mount: &Path,
    library: &[&Path],
    system: &[&Path],
    disks_of: &dyn Fn(&Path) -> Option<Disks>,
) -> Result<(), Shared> {
    let card = (disks_of(mount).filter(|d| !d.is_empty())).ok_or(Shared::Unknown)?;
    let mut unknown = false;
    for (paths, shared) in [(library, Shared::Library), (system, Shared::System)] {
        for path in paths {
            match disks_of(path) {
                Some(disks) if disks.is_disjoint(&card) => {}
                Some(_) => return Err(shared),
                None => unknown = true,
            }
        }
    }
    match unknown {
        true => Err(Shared::Unknown),
        false => Ok(()),
    }
}

/// The folder where the system is.
pub fn system_root() -> std::path::PathBuf {
    if !cfg!(windows) {
        return "/".into();
    }
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    format!("{drive}\\").into()
}

/// The physical disks that the volume of `path` is on. `None`: it cannot be
/// known.
pub fn disks_of(path: &Path) -> Option<Disks> {
    // One that is still to be made is where its folder is.
    platform::disks_of(path.ancestors().find(|p| p.exists())?)
}

/// «disk4» of «disk4s2», and of «/dev/disk4s2s1».
#[cfg(any(target_os = "macos", test))]
fn whole_of(device: &str) -> Option<String> {
    let digits = device.trim_start_matches("/dev/").strip_prefix("disk")?;
    let end = (digits.find(|c: char| !c.is_ascii_digit())).unwrap_or(digits.len());
    (end > 0).then(|| format!("disk{}", &digits[..end]))
}

/// What `diskutil info -plist` says of a volume: the disk it is on, or the
/// ones that hold its container.
#[cfg(any(target_os = "macos", test))]
fn disks_in(plist: &str) -> Option<Disks> {
    let after = |key: &str| {
        let (_, rest) = plist.split_once(&format!("<key>{key}</key>"))?;
        Some(rest.trim_start())
    };
    let string = |text: &str| {
        let (value, _) = text.strip_prefix("<string>")?.split_once("</string>")?;
        Some(value.to_string())
    };
    // One disk made of several: which ones is not said here.
    if after("RAIDMaster").is_some_and(|v| v.starts_with("<true/>")) {
        return None;
    }
    if let Some(stores) = after("APFSPhysicalStores") {
        let (stores, _) = stores.strip_prefix("<array>")?.split_once("</array>")?;
        let of = stores.split("<key>APFSPhysicalStore</key>").skip(1);
        let disks: Option<Disks> = of.map(|v| whole_of(&string(v.trim_start())?)).collect();
        return disks.filter(|d| !d.is_empty());
    }
    let whole = string(after("ParentWholeDisk")?)?;
    Some(Disks::from([whole_of(&whole)?]))
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::{CStr, CString, OsString};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use super::{disks_in, Disks};

    pub(super) fn disks_of(path: &Path) -> Option<Disks> {
        let path = CString::new(path.as_os_str().as_bytes()).ok()?;
        // SAFETY: zeroes are a value of it, that is plain data.
        let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
        // SAFETY: a path that ends in zero, and room for the answer.
        if unsafe { libc::statfs(path.as_ptr(), &mut fs) } != 0 {
            return None;
        }
        // SAFETY: the system ends it in zero.
        let from = unsafe { CStr::from_ptr(fs.f_mntfromname.as_ptr()) };
        let from = from.to_str().ok()?;
        if !from.starts_with("/dev/disk") {
            let is_local = fs.f_flags & (libc::MNT_LOCAL as u32) != 0;
            return (!is_local).then(Disks::new);
        }
        let args = ["info", "-plist", from].map(OsString::from);
        let ran = super::super::eject::run("/usr/sbin/diskutil", &args).ok()?;
        ran.ok.then(|| disks_in(&ran.said))?
    }
}

/// A line of the table of mounts.
#[cfg(any(target_os = "linux", test))]
struct Mount {
    /// «8:1»; the first one is 0 when it is of no device in particular.
    number: String,
    device: String,
    kind: String,
}

/// The mount that `path` is on.
#[cfg(any(target_os = "linux", test))]
fn mount_of(table: &str, path: &Path) -> Option<Mount> {
    let mounts = table.lines().filter_map(|line| {
        let (left, right) = line.split_once(" - ")?;
        let left: Vec<&str> = left.split(' ').collect();
        let at = super::eject::plain(left.get(4)?);
        let mut right = right.split(' ');
        let mount = Mount {
            number: left.get(2)?.to_string(),
            kind: right.next()?.to_string(),
            device: super::eject::plain(right.next()?),
        };
        (path.starts_with(&at)).then_some((at.len(), mount))
    });
    // Of two at the same place, the last one is the one that is seen.
    Some(mounts.max_by_key(|(len, _)| *len)?.1)
}

/// The disks under the block device at `device` of `/sys`: the ones that a
/// partition, an encrypted volume or a group of disks is made of.
#[cfg(unix)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) fn disks_under(device: &Path) -> Option<Disks> {
    fn go(device: &Path, depth: usize, into: &mut Disks) -> Option<()> {
        let real = std::fs::canonicalize(device).ok()?;
        if real.join("partition").exists() {
            return go(real.parent()?, depth.checked_sub(1)?, into);
        }
        let under: Vec<_> = match std::fs::read_dir(real.join("slaves")) {
            Ok(list) => list.collect::<Result<_, _>>().ok()?,
            Err(_) => Vec::new(),
        };
        if under.is_empty() {
            into.insert(real.file_name()?.to_str()?.to_string());
        }
        for part in under {
            go(&part.path(), depth.checked_sub(1)?, into)?;
        }
        Some(())
    }
    let mut out = Disks::new();
    go(device, 12, &mut out)?;
    Some(out)
}

#[cfg(target_os = "linux")]
mod platform {
    use std::path::Path;

    use super::{disks_under, mount_of, Disks};

    pub(super) fn disks_of(path: &Path) -> Option<Disks> {
        let table = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
        let mount = mount_of(&table, &std::fs::canonicalize(path).ok()?)?;
        // Its number, since a name as `/dev/root` may be of nothing.
        if !mount.number.starts_with("0:") {
            return disks_under(&Path::new("/sys/dev/block").join(&mount.number));
        }
        if !mount.device.starts_with("/dev/") {
            // Another computer has it, or it is in the memory of this one.
            let nowhere = ["nfs", "nfs4", "cifs", "smb3", "fuse.sshfs", "9p", "tmpfs"];
            return nowhere.contains(&&*mount.kind).then(Disks::new);
        }
        let name = std::fs::canonicalize(&mount.device).ok()?;
        disks_under(&Path::new("/sys/class/block").join(name.file_name()?))
    }
}

#[cfg(windows)]
mod platform {
    use std::fs::OpenOptions;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    use windows_sys::Win32::Storage::FileSystem::{
        GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW, FILE_SHARE_READ,
        FILE_SHARE_WRITE,
    };
    use windows_sys::Win32::System::Ioctl::{DISK_EXTENT, VOLUME_DISK_EXTENTS};
    use windows_sys::Win32::System::IO::DeviceIoControl;

    use super::Disks;

    /// `IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS`, that the crate lacks.
    const GET_DISK_EXTENTS: u32 = 0x0056_0000;
    /// `DRIVE_REMOTE`.
    const REMOTE: u32 = 4;
    /// More parts than any volume has.
    const PARTS: usize = 64;

    pub(super) fn disks_of(path: &Path) -> Option<Disks> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut mount = [0u16; 1024];
        // SAFETY: a path that ends in zero, and a buffer with its length.
        let ok =
            unsafe { GetVolumePathNameW(wide.as_ptr(), mount.as_mut_ptr(), mount.len() as u32) };
        if ok == 0 {
            return None;
        }
        // SAFETY: the system ended it in zero.
        if unsafe { GetDriveTypeW(mount.as_ptr()) } == REMOTE {
            return Some(Disks::new());
        }
        let mut volume = [0u16; 128];
        // SAFETY: the same.
        let ok = unsafe {
            GetVolumeNameForVolumeMountPointW(
                mount.as_ptr(),
                volume.as_mut_ptr(),
                volume.len() as u32,
            )
        };
        if ok == 0 {
            return None;
        }
        let end = volume.iter().position(|c| *c == 0)?;
        let volume = String::from_utf16(&volume[..end]).ok()?;
        // With the bar it would be its first folder. No access is asked for:
        // it does not need an administrator.
        let volume = OpenOptions::new()
            .access_mode(0)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(volume.trim_end_matches('\\'))
            .ok()?;
        #[repr(C)]
        struct Answer {
            first: VOLUME_DISK_EXTENTS,
            more: [DISK_EXTENT; PARTS],
        }
        // SAFETY: zeroes are a value of it, that is plain data.
        let mut answer: Answer = unsafe { std::mem::zeroed() };
        let mut got = 0u32;
        // SAFETY: the handle is open while `volume` is, and the buffer is
        // given with its length.
        let ok = unsafe {
            DeviceIoControl(
                volume.as_raw_handle(),
                GET_DISK_EXTENTS,
                std::ptr::null(),
                0,
                (&raw mut answer).cast(),
                std::mem::size_of::<Answer>() as u32,
                &mut got,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return None;
        }
        let n = answer.first.NumberOfDiskExtents as usize;
        let first = (&raw const answer.first.Extents).cast::<DISK_EXTENT>();
        // SAFETY: the system wrote `n` of them in the buffer, one after the
        // other, and it did not say that they did not fit.
        let parts = unsafe { std::slice::from_raw_parts(first, n.min(PARTS)) };
        let disks: Disks = parts.iter().map(|p| p.DiskNumber.to_string()).collect();
        (!disks.is_empty()).then_some(disks)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod platform {
    pub(super) fn disks_of(_: &std::path::Path) -> Option<super::Disks> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(names: &[&str]) -> Option<Disks> {
        Some(names.iter().map(|n| n.to_string()).collect())
    }

    #[test]
    fn what_shares_the_disk_of_the_card_keeps_it() {
        let disks = |path: &Path| match path.to_str().unwrap() {
            "/card" | "/library-on-card" | "/home-on-card" => some(&["disk4"]),
            "/library" => some(&["disk0"]),
            "/two" => some(&["disk0", "disk4"]),
            "/nas" => some(&[]),
            "/" => some(&["disk0"]),
            _ => None,
        };
        let of = |mount: &str, library: &[&str], system: &[&str]| {
            let library: Vec<&Path> = library.iter().map(Path::new).collect();
            let system: Vec<&Path> = system.iter().map(Path::new).collect();
            is_apart(Path::new(mount), &library, &system, &disks)
        };
        assert_eq!(of("/card", &["/library", "/nas"], &["/"]), Ok(()));
        let library = Err(Shared::Library);
        assert_eq!(
            of("/card", &["/library", "/library-on-card"], &["/"]),
            library
        );
        assert_eq!(of("/card", &["/two"], &["/"]), library);
        let system = Err(Shared::System);
        assert_eq!(of("/card", &["/library"], &["/", "/home-on-card"]), system);
        let unknown = Err(Shared::Unknown);
        assert_eq!(of("/card", &["/who-knows"], &["/"]), unknown);
        assert_eq!(of("/who-knows", &["/library"], &["/"]), unknown);
        // What is known to be shared is said first.
        assert_eq!(of("/card", &["/who-knows"], &["/home-on-card"]), system);
    }

    #[test]
    fn a_volume_of_a_container_is_on_the_disk_that_holds_it() {
        let of = |body: &str| disks_in(&format!("<plist><dict>{body}</dict></plist>"));
        let store = |name: &str| {
            format!("<dict><key>APFSPhysicalStore</key>\n<string>{name}</string></dict>")
        };
        let apfs = |stores: &str| {
            of(&format!(
                "<key>APFSPhysicalStores</key>\n\t<array>{stores}</array>
                 <key>ParentWholeDisk</key>\n\t<string>disk5</string>"
            ))
        };
        assert_eq!(apfs(&store("disk4s2")), some(&["disk4"]));
        let both = [store("disk0s2"), store("disk12s1")].concat();
        assert_eq!(apfs(&both), some(&["disk0", "disk12"]));
        assert_eq!(apfs(""), None);
        let plain = "<key>ParentWholeDisk</key>\n\t<string>disk4</string>";
        assert_eq!(of(plain), some(&["disk4"]));
        let raid = format!("{plain}<key>RAIDMaster</key>\n\t<true/>");
        assert_eq!(of(&raid), None);
        assert_eq!(of(""), None);
        assert_eq!(whole_of("/dev/disk3s1s1").as_deref(), Some("disk3"));
        assert_eq!(whole_of("disk10").as_deref(), Some("disk10"));
        assert_eq!(whole_of("/dev/sda1"), None);
    }

    #[test]
    fn a_path_is_on_its_innermost_mount() {
        let table = "22 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
                     41 22 8:18 / /media/me/My\\040Roms rw shared:3 - exfat /dev/sdb2 rw\n\
                     42 22 0:50 / /mnt/nas rw - nfs4 nas:/roms rw\n\
                     43 22 8:33 / /mnt/nas rw - vfat /dev/sdc1 rw\n";
        let of = |path: &str| mount_of(table, Path::new(path)).unwrap().device;
        assert_eq!(of("/home/me"), "/dev/sda1");
        assert_eq!(of("/media/me/My Roms/snes"), "/dev/sdb2");
        assert_eq!(of("/media/me/My Romset"), "/dev/sda1");
        assert_eq!(of("/mnt/nas/snes"), "/dev/sdc1");
        let nas = mount_of(&table[..table.rfind("43 ").unwrap()], Path::new("/mnt/nas"));
        assert!(nas.is_some_and(|m| m.number == "0:50" && m.kind == "nfs4"));
    }

    /// `/sys` as it is: a card with two partitions, one of them encrypted, and
    /// a group of two disks.
    #[cfg(unix)]
    #[test]
    fn what_is_on_top_of_a_disk_is_on_it() {
        let tmp = tempfile::tempdir().unwrap();
        let at = |rel: &str| tmp.path().join(rel);
        for dir in [
            "devices/sdb/slaves",
            "devices/sdb/sdb1",
            "devices/sdb/sdb2",
            "devices/sdc/slaves",
            "devices/dm-0/slaves",
            "devices/md0/slaves",
            "devices/md0/md0p1",
        ] {
            std::fs::create_dir_all(at(dir)).unwrap();
        }
        for part in ["sdb/sdb1", "sdb/sdb2", "md0/md0p1"] {
            std::fs::write(at("devices").join(part).join("partition"), "1").unwrap();
        }
        let link = |from: &str, to: &str| {
            std::os::unix::fs::symlink(at(to), at(from)).unwrap();
        };
        link("devices/dm-0/slaves/sdb2", "devices/sdb/sdb2");
        link("devices/md0/slaves/sdb1", "devices/sdb/sdb1");
        link("devices/md0/slaves/sdc", "devices/sdc");
        let of = |rel: &str| disks_under(&at(rel));
        assert_eq!(of("devices/sdb/sdb1"), some(&["sdb"]));
        assert_eq!(of("devices/sdb"), some(&["sdb"]));
        assert_eq!(of("devices/dm-0"), some(&["sdb"]));
        assert_eq!(of("devices/md0/md0p1"), some(&["sdb", "sdc"]));
        assert_eq!(of("devices/gone"), None);
    }

    /// The disk of the system of this computer: only looked at.
    #[test]
    fn the_disk_of_the_system_is_known() {
        // A container has it on top of others.
        #[cfg(target_os = "linux")]
        {
            let table = std::fs::read_to_string("/proc/self/mountinfo").unwrap();
            if mount_of(&table, Path::new("/")).is_some_and(|m| m.number.starts_with("0:")) {
                return;
            }
        }
        let disks = disks_of(&system_root());
        assert!(disks.is_some_and(|d| !d.is_empty()));
    }
}
