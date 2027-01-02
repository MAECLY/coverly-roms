//! Connected drives for the Start screen (spec §8, M3-06). Only lists
//! folders: never opens, writes or mounts anything.

pub mod eject;
pub mod physical;
pub mod watch;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// A mounted drive or SD card the user can open as a library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Volume {
    pub path: String,
    pub name: String,
}

/// Folders whose children are mount points on this OS: macOS `/Volumes`;
/// Linux `/media/$USER`, `/run/media/$USER` and `/media`; none on Windows.
pub fn mount_parents() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        vec![PathBuf::from("/Volumes")]
    }
    #[cfg(target_os = "linux")]
    {
        let mut out = Vec::new();
        if let Ok(user) = std::env::var("USER") {
            if !user.is_empty() && !user.contains('/') {
                out.push(Path::new("/media").join(&user));
                out.push(Path::new("/run/media").join(&user));
            }
        }
        out.push(PathBuf::from("/media"));
        out
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        Vec::new()
    }
}

/// Names macOS mounts for itself (APFS system volumes, snapshots, firmware
/// helpers); never a drive a person plugged in.
const MACOS_SYSTEM_NAMES: [&str; 7] = [
    "Recovery",
    "Preboot",
    "VM",
    "Update",
    "xarts",
    "iSCPreboot",
    "Hardware",
];

/// Whether a mount named `name` (resolving to `real`) belongs to the system
/// rather than to the user, on this OS ([`is_system_mount_on`]).
pub fn is_system_mount(name: &str, real: &Path) -> bool {
    is_system_mount_on(cfg!(target_os = "macos"), name, real)
}

/// [`is_system_mount`] for a given OS. Everywhere: hidden names and
/// `com.apple.*` (Time Machine local snapshots). On macOS only: the APFS
/// helper volumes in [`MACOS_SYSTEM_NAMES`] and anything under
/// `/System/Volumes`, so a Linux or Windows drive labelled `Update` or `VM`
/// is still listed.
pub fn is_system_mount_on(macos: bool, name: &str, real: &Path) -> bool {
    name.starts_with('.')
        || name.starts_with("com.apple.")
        || (macos && (MACOS_SYSTEM_NAMES.contains(&name) || real.starts_with("/System/Volumes")))
}

/// The child folders of `parents`: system mounts ([`is_system_mount`]),
/// files, missing parents and anything that resolves to `/` (macOS lists the
/// boot disk in `/Volumes`) are skipped; the same folder reached twice is
/// listed once; sorted by name, ignoring case.
pub fn list_volumes(parents: &[PathBuf]) -> Vec<Volume> {
    let root = std::fs::canonicalize("/").ok();
    let mut found: BTreeMap<PathBuf, Volume> = BTreeMap::new();
    for parent in parents {
        let Ok(entries) = std::fs::read_dir(parent) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_system_mount(&name, Path::new("")) {
                continue;
            }
            let path = entry.path();
            let Ok(real) = path.canonicalize() else {
                continue;
            };
            if !real.is_dir() || Some(&real) == root.as_ref() || is_system_mount(&name, &real) {
                continue;
            }
            found.entry(real).or_insert(Volume {
                path: path.display().to_string(),
                name,
            });
        }
    }
    let mut out: Vec<Volume> = found.into_values().collect();
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    out
}

/// The drives connected now. Windows: every existing `D:\`…`Z:\` except
/// the system drive; elsewhere the children of [`mount_parents`].
pub fn mounted_volumes() -> Vec<Volume> {
    #[cfg(windows)]
    {
        let system = std::env::var("SystemDrive")
            .unwrap_or_else(|_| "C:".into())
            .to_uppercase();
        (b'D'..=b'Z')
            .map(|c| format!("{}:\\", c as char))
            .filter(|d| !d.starts_with(&system) && std::path::Path::new(d).is_dir())
            .map(|d| Volume {
                name: d.trim_end_matches('\\').to_string(),
                path: d,
            })
            .collect()
    }
    #[cfg(not(windows))]
    {
        list_volumes(&mount_parents())
    }
}

/// A stable identity for the volume that holds `path`, for cache keys
/// that must survive a card being ejected and reinserted (spec §10;
/// `dev_t` changes on every mount). The file system's UUID where the OS
/// gives one (macOS `ATTR_VOL_UUID`, Linux `/dev/disk/by-uuid`), else
/// `path:<mount point>`. `None` only when `path` cannot be resolved.
pub fn volume_uuid(path: &Path) -> Option<String> {
    let real = std::fs::canonicalize(path).ok()?;
    let mount = mount_point(&real);
    Some(os_volume_uuid(&mount).unwrap_or_else(|| format!("path:{}", mount.display())))
}

/// The identity of the volume holding a library root (library spec §5.3,
/// D5, D6): `uuid:<UUID>` on macOS and Linux (the same OS call as
/// [`volume_uuid`]), `guid:\\?\Volume{…}\` on Windows, and `path:<mount>`
/// marked `weak` when the OS gives neither.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeIdentity {
    pub id: String,
    pub weak: bool,
    /// Where the volume is mounted now (`/Volumes/Card`, `E:\`).
    pub mount: PathBuf,
    /// The volume's name, for display only.
    pub label: Option<String>,
}

/// [`VolumeIdentity`] of the volume holding `path`; `None` only when `path`
/// cannot be resolved. [`volume_uuid`] is unchanged: its strings are cache
/// keys.
pub fn volume_identity(path: &Path) -> Option<VolumeIdentity> {
    let real = std::fs::canonicalize(path).ok()?;
    os_volume_identity(&real)
}

#[cfg(not(windows))]
fn os_volume_identity(real: &Path) -> Option<VolumeIdentity> {
    let mount = mount_point(real);
    let label = if cfg!(target_os = "macos") && !mount.starts_with("/Volumes") {
        // The boot disk and its data volume (`/`, `/Users`…): the name
        // Finder shows, from the `/Volumes` entry that resolves to `/`.
        boot_volume_name().or_else(|| mount_label(&mount))
    } else {
        mount_label(&mount)
    };
    Some(match os_volume_uuid(&mount) {
        Some(uuid) => VolumeIdentity {
            id: format!("uuid:{uuid}"),
            weak: false,
            mount,
            label,
        },
        None => VolumeIdentity {
            id: format!("path:{}", mount.display()),
            weak: true,
            mount,
            label,
        },
    })
}

#[cfg(windows)]
fn os_volume_identity(real: &Path) -> Option<VolumeIdentity> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::{
        GetVolumeInformationW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
    };
    let wide: Vec<u16> = real.as_os_str().encode_wide().chain([0]).collect();
    let mut root = [0u16; 1024];
    // SAFETY: `wide` is NUL-terminated and `root` is writable for its length.
    let ok = unsafe { GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) };
    let mount = if ok != 0 {
        let end = root.iter().position(|&c| c == 0).unwrap_or(root.len());
        PathBuf::from(std::ffi::OsString::from_wide(&root[..end]))
    } else {
        mount_point(real)
    };
    let mount_wide: Vec<u16> = mount.as_os_str().encode_wide().chain([0]).collect();
    let mut name = [0u16; 64];
    // SAFETY: `mount_wide` ends with a NUL and a backslash (GetVolumePathNameW
    // returns it so); `name` is 64 wide characters, more than the 50 needed.
    let ok = unsafe {
        GetVolumeNameForVolumeMountPointW(mount_wide.as_ptr(), name.as_mut_ptr(), name.len() as u32)
    };
    let mut label_buf = [0u16; 261];
    // SAFETY: only the label buffer is requested; every other out pointer is null.
    let has_label = unsafe {
        GetVolumeInformationW(
            mount_wide.as_ptr(),
            label_buf.as_mut_ptr(),
            label_buf.len() as u32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        )
    } != 0;
    let label = if has_label {
        let end = label_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(label_buf.len());
        let text = String::from_utf16_lossy(&label_buf[..end]);
        (!text.is_empty()).then_some(text)
    } else {
        None
    }
    .or_else(|| mount_label(&mount));
    let guid = if ok != 0 { format_guid(&name) } else { None };
    Some(match guid {
        Some(id) => VolumeIdentity {
            id,
            weak: false,
            mount,
            label,
        },
        None => VolumeIdentity {
            id: format!("path:{}", mount.display()),
            weak: true,
            mount,
            label,
        },
    })
}

/// The name of the `/Volumes` entry that is the boot disk (`Macintosh HD`).
#[cfg(not(windows))]
fn boot_volume_name() -> Option<String> {
    let root = std::fs::canonicalize("/").ok()?;
    std::fs::read_dir("/Volumes")
        .ok()?
        .flatten()
        .find(|e| std::fs::canonicalize(e.path()).is_ok_and(|p| p == root))
        .map(|e| e.file_name().to_string_lossy().into_owned())
}

/// `path` as the user knows it. On Windows a canonical path begins with
/// `\\\\?\\` (`\\\\?\\E:\\roms`, `\\\\?\\UNC\\server\\share`), and the lists of drives
/// do not have it: the same drive would be two. What only works with it, as
/// a very long path, stays as it is. Nothing is changed on other systems.
pub fn shown_path(path: &Path) -> String {
    let text = path.display().to_string();
    match cfg!(windows) {
        true => without_verbatim(&text).unwrap_or(text),
        false => text,
    }
}

/// [`shown_path`] of a text, as the name of a drive that was saved. `None`:
/// it stays. Pure, so it is tested on every OS.
fn without_verbatim(text: &str) -> Option<String> {
    /// `MAX_PATH`, with its NUL.
    const LONGEST: usize = 259;
    let rest = text.strip_prefix(r"\\?\")?;
    let (out, names) = match rest.strip_prefix(r"UNC\") {
        Some(share) => (format!(r"\\{share}"), share),
        None => {
            let drive = rest.as_bytes();
            let is_drive = drive.first().is_some_and(u8::is_ascii_alphabetic)
                && drive.get(1) == Some(&b':')
                && drive.get(2).is_none_or(|c| *c == b'\\');
            (is_drive).then(|| (rest.to_string(), &rest[2..]))?
        }
    };
    // Windows would read these in another way without the prefix.
    let same = |name: &str| {
        !name.ends_with(['.', ' '])
            && !name.contains('/')
            && !crate::write::is_dos_device_name(name)
    };
    (out.encode_utf16().count() <= LONGEST && names.split('\\').all(same)).then_some(out)
}

/// The display name of a mount: its last component (`/Volumes/Card` →
/// `Card`, `E:\` → `E:`); `None` for `/`.
fn mount_label(mount: &Path) -> Option<String> {
    match mount.file_name() {
        Some(name) => Some(name.to_string_lossy().into_owned()),
        None => {
            let text = shown_path(mount);
            let trimmed = text.trim_end_matches(['\\', '/']);
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
    }
}

/// `guid:<volume name>` from the NUL-terminated UTF-16 buffer
/// `GetVolumeNameForVolumeMountPointW` fills (`\\?\Volume{…}\`); `None`
/// when it is empty. Pure, so it is tested on every OS.
pub fn format_guid(volume_name: &[u16]) -> Option<String> {
    let end = volume_name
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(volume_name.len());
    if end == 0 {
        return None;
    }
    Some(format!(
        "guid:{}",
        String::from_utf16_lossy(&volume_name[..end])
    ))
}

/// What a volume holds and what this user may still write on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct DiskSpace {
    pub total: u64,
    pub free: u64,
}

/// The size of the volume holding `path` (or its nearest existing parent)
/// and the bytes this user may still write there: `statvfs` `f_bavail ×
/// f_frsize` (blocks reserved for root are not counted), Windows
/// `GetDiskFreeSpaceExW`'s caller quota. `None` when it cannot be told.
pub fn disk_space(path: &Path) -> Option<DiskSpace> {
    os_disk_space(existing_ancestor(path)?)
}

pub(crate) fn existing_ancestor(path: &Path) -> Option<&Path> {
    path.ancestors()
        .find(|p| !p.as_os_str().is_empty() && p.exists())
}

#[cfg(unix)]
pub(crate) fn statvfs_of(path: &Path) -> Option<libc::statvfs> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `statvfs` is plain old data; all zeroes is a valid value.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a NUL-terminated path and `st` a valid out pointer.
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    Some(st)
}

#[cfg(unix)]
fn os_disk_space(path: &Path) -> Option<DiskSpace> {
    let st = statvfs_of(path)?;
    // The field types differ between platforms.
    #[allow(clippy::unnecessary_cast, clippy::useless_conversion)]
    let (blocks, avail, frsize) = (
        u64::from(st.f_blocks),
        u64::from(st.f_bavail),
        st.f_frsize as u64,
    );
    Some(DiskSpace {
        total: blocks.saturating_mul(frsize),
        free: avail.saturating_mul(frsize),
    })
}

#[cfg(unix)]
fn os_read_only(path: &Path) -> Option<bool> {
    // The field types differ between platforms.
    #[allow(clippy::unnecessary_cast)]
    Some(statvfs_of(path)?.f_flag as u64 & libc::ST_RDONLY as u64 != 0)
}

#[cfg(windows)]
fn os_read_only(path: &Path) -> Option<bool> {
    use windows_sys::Win32::Storage::FileSystem::{GetVolumeInformationW, GetVolumePathNameW};
    // `FILE_READ_ONLY_VOLUME`, from `winnt.h`.
    const READ_ONLY: u32 = 0x0008_0000;
    let wide = wide_path(path);
    let mut root = [0u16; 1024];
    let mut flags = 0u32;
    // SAFETY: `wide` is NUL-terminated and `root` holds `len` u16s; the
    // second call reads the path the first one ended with a NUL, writes
    // `flags` and skips every null output.
    let ok = unsafe {
        GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) != 0
            && GetVolumeInformationW(
                root.as_ptr(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut flags,
                std::ptr::null_mut(),
                0,
            ) != 0
    };
    ok.then_some(flags & READ_ONLY != 0)
}

#[cfg(not(any(unix, windows)))]
fn os_read_only(_: &Path) -> Option<bool> {
    None
}

#[cfg(windows)]
pub(crate) fn wide_path(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

#[cfg(windows)]
fn os_disk_space(path: &Path) -> Option<DiskSpace> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide = wide_path(path);
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `wide` is NUL-terminated; the null pointer is an optional
    // output the call skips. The first two outputs are the caller's quota
    // and the size of the volume for that caller.
    let ok =
        unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
    (ok != 0).then_some(DiskSpace { total, free })
}

#[cfg(not(any(unix, windows)))]
fn os_disk_space(_: &Path) -> Option<DiskSpace> {
    None
}

/// A volume mounted now, with its identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountedVolume {
    pub mount: PathBuf,
    pub identity: VolumeIdentity,
}

/// Where library roots are looked for (D5): the OS, or a fake in tests.
pub trait VolumeResolver: Send + Sync {
    /// Every volume a root may live on now.
    fn mounted(&self) -> Vec<MountedVolume>;
    /// The identity of the volume holding `path`.
    fn identity(&self, path: &Path) -> Option<VolumeIdentity>;
    /// The serial number the volume holding `path` got when it was
    /// formatted, where the system says it (Windows): its identity there
    /// may be the one of the slot, the same for every card.
    fn serial(&self, _path: &Path) -> Option<u32> {
        None
    }
    /// Whether the volume holding `path` is of this computer and not on the
    /// network. `None`: it cannot be told.
    fn is_local(&self, _path: &Path) -> Option<bool> {
        None
    }
    /// Whether nothing can be written on the volume holding `path`: a card
    /// with its tab down. `None`: it cannot be told.
    fn read_only(&self, _path: &Path) -> Option<bool> {
        None
    }
    /// How big the volume holding `path` is and what is free on it.
    fn space(&self, path: &Path) -> Option<DiskSpace> {
        disk_space(path)
    }
}

/// [`VolumeResolver`] over the real file systems.
#[derive(Clone, Copy, Debug, Default)]
pub struct OsVolumeResolver;

/// Test builds only: a folder whose own folders are the mounted volumes,
/// without an id of their own. End-to-end tests of devices need no card,
/// and look at none of this computer's.
#[cfg(feature = "test-util")]
pub const VOLUMES_ENV: &str = "COVERLY_TEST_VOLUMES";

#[cfg(feature = "test-util")]
fn test_volumes() -> Option<Vec<MountedVolume>> {
    let base = std::fs::canonicalize(std::env::var_os(VOLUMES_ENV)?).ok()?;
    let volumes = std::fs::read_dir(base).into_iter().flatten().flatten();
    Some(
        volumes
            .filter(|e| e.path().is_dir())
            .map(|e| MountedVolume {
                identity: VolumeIdentity {
                    id: format!("path:{}", e.path().display()),
                    weak: true,
                    mount: e.path(),
                    label: Some(e.file_name().to_string_lossy().into_owned()),
                },
                mount: e.path(),
            })
            .collect(),
    )
}

impl VolumeResolver for OsVolumeResolver {
    fn mounted(&self) -> Vec<MountedVolume> {
        #[cfg(feature = "test-util")]
        if let Some(volumes) = test_volumes() {
            return volumes;
        }
        let mut paths: Vec<PathBuf> = Vec::new();
        #[cfg(windows)]
        {
            paths.extend(
                (b'A'..=b'Z')
                    .map(|c| PathBuf::from(format!("{}:\\", c as char)))
                    .filter(|d| d.is_dir()),
            );
        }
        #[cfg(not(windows))]
        {
            paths.extend(mounted_volumes().into_iter().map(|v| PathBuf::from(v.path)));
            if let Some(home) = std::env::var_os("HOME") {
                paths.push(PathBuf::from(home));
            }
        }
        let mut out: Vec<MountedVolume> = Vec::new();
        for path in paths {
            let Some(identity) = volume_identity(&path) else {
                continue;
            };
            if out.iter().any(|m| m.mount == identity.mount) {
                continue;
            }
            out.push(MountedVolume {
                mount: identity.mount.clone(),
                identity,
            });
        }
        out
    }

    fn identity(&self, path: &Path) -> Option<VolumeIdentity> {
        #[cfg(feature = "test-util")]
        if let Some(volumes) = test_volumes() {
            let real = std::fs::canonicalize(path).ok()?;
            let held = volumes.into_iter().find(|v| real.starts_with(&v.mount));
            if let Some(v) = held {
                return Some(v.identity);
            }
        }
        volume_identity(path)
    }

    fn is_local(&self, path: &Path) -> Option<bool> {
        os_is_local(path)
    }

    fn read_only(&self, path: &Path) -> Option<bool> {
        os_read_only(path)
    }

    #[cfg(windows)]
    fn serial(&self, path: &Path) -> Option<u32> {
        // The made-up volumes are all on one disk, whose number is not theirs.
        #[cfg(feature = "test-util")]
        if test_volumes().is_some() {
            return None;
        }
        crate::write::serial_number(path)
    }
}

/// A [`VolumeResolver`] with made-up volumes, for tests of root resolution.
#[cfg(any(test, feature = "test-util"))]
pub mod testing {
    use super::{
        disk_space, mount_label, DiskSpace, MountedVolume, VolumeIdentity, VolumeResolver,
    };
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;
    use std::sync::Mutex;

    /// Volumes given by `(mount, id)`; `path:` ids are weak. `identity`
    /// answers with the volume whose mount is the longest prefix of the path
    /// (no file system access).
    #[derive(Debug, Default)]
    pub struct FakeResolver {
        pub volumes: Mutex<Vec<MountedVolume>>,
        serials: Mutex<BTreeMap<String, u32>>,
        /// Made-up sizes by volume id; the others answer for the real disk.
        pub spaces: Mutex<BTreeMap<String, DiskSpace>>,
        /// The volume ids that are on the network.
        pub remote: Mutex<BTreeSet<String>>,
        /// The volume ids that nothing can be written on.
        pub locked: Mutex<BTreeSet<String>>,
    }

    impl FakeResolver {
        pub fn new<P: AsRef<Path>>(volumes: impl IntoIterator<Item = (P, &'static str)>) -> Self {
            let fake = FakeResolver::default();
            for (mount, id) in volumes {
                fake.mount(mount.as_ref(), id);
            }
            fake
        }

        /// Mounts a volume `id` at `mount` (a volume may be mounted twice:
        /// a cloned card).
        pub fn mount(&self, mount: &Path, id: &str) {
            let mount = mount.to_path_buf();
            self.volumes.lock().unwrap().push(MountedVolume {
                mount: mount.clone(),
                identity: VolumeIdentity {
                    id: id.to_string(),
                    weak: id.starts_with("path:"),
                    label: mount_label(&mount),
                    mount,
                },
            });
        }

        /// Makes volume `id` that big.
        pub fn set_space(&self, id: &str, total: u64, free: u64) {
            self.spaces
                .lock()
                .unwrap()
                .insert(id.to_string(), DiskSpace { total, free });
        }

        /// The serial number of what is in volume `id` now.
        pub fn set_serial(&self, id: &str, serial: u32) {
            let mut serials = self.serials.lock().unwrap();
            serials.insert(id.to_string(), serial);
        }

        /// Unplugs every volume mounted at `mount`.
        pub fn unmount(&self, mount: &Path) {
            self.volumes.lock().unwrap().retain(|v| v.mount != mount);
        }
    }

    impl VolumeResolver for FakeResolver {
        fn mounted(&self) -> Vec<MountedVolume> {
            self.volumes.lock().unwrap().clone()
        }

        fn identity(&self, path: &Path) -> Option<VolumeIdentity> {
            let volumes = self.volumes.lock().unwrap();
            volumes
                .iter()
                .filter(|v| path.starts_with(&v.mount))
                .max_by_key(|v| v.mount.components().count())
                .map(|v| v.identity.clone())
        }

        fn serial(&self, path: &Path) -> Option<u32> {
            let id = self.identity(path)?.id;
            self.serials.lock().unwrap().get(&id).copied()
        }

        fn is_local(&self, path: &Path) -> Option<bool> {
            let id = self.identity(path)?.id;
            Some(!self.remote.lock().unwrap().contains(&id))
        }

        fn read_only(&self, path: &Path) -> Option<bool> {
            let id = self.identity(path)?.id;
            Some(self.locked.lock().unwrap().contains(&id))
        }

        fn space(&self, path: &Path) -> Option<DiskSpace> {
            let id = self.identity(path)?.id;
            let made_up = self.spaces.lock().unwrap().get(&id).copied();
            made_up.or_else(|| disk_space(path))
        }
    }
}

#[cfg(target_os = "macos")]
fn os_is_local(path: &Path) -> Option<bool> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `statfs` is plain old data; all zeroes is a valid value.
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a NUL-terminated path and `st` a valid out pointer.
    let ok = unsafe { libc::statfs(c.as_ptr(), &mut st) } == 0;
    ok.then_some(st.f_flags & libc::MNT_LOCAL as u32 != 0)
}

#[cfg(target_os = "linux")]
fn os_is_local(path: &Path) -> Option<bool> {
    fs_type_is_local(&crate::organize::target::file_system_name(path)?)
}

/// Whether a file system of this Linux type is on this computer; `None` for
/// the ones that may be either.
#[cfg(any(target_os = "linux", test))]
fn fs_type_is_local(kind: &str) -> Option<bool> {
    const REMOTE: [&str; 9] = [
        "nfs", "nfs4", "cifs", "smb2", "smb3", "smbfs", "afs", "ceph", "9p",
    ];
    // exFAT and NTFS cards may be mounted through FUSE, as sshfs is.
    if kind.starts_with("fuse.") || kind == "fuse" {
        return None;
    }
    Some(!REMOTE.contains(&kind))
}

#[cfg(windows)]
fn os_is_local(path: &Path) -> Option<bool> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumePathNameW};
    // `GetDriveTypeW` answers, from `winbase.h`.
    const UNKNOWN: u32 = 0;
    const NO_ROOT: u32 = 1;
    const REMOTE: u32 = 4;
    let wide = wide_path(path);
    let mut root = [0u16; 1024];
    // SAFETY: `wide` is NUL-terminated and `root` holds `len` u16s.
    if unsafe { GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
        return None;
    }
    // SAFETY: `root` was NUL-terminated by the call above.
    match unsafe { GetDriveTypeW(root.as_ptr()) } {
        UNKNOWN | NO_ROOT => None,
        kind => Some(kind != REMOTE),
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn os_is_local(_: &Path) -> Option<bool> {
    None
}

/// The top folder of the file system holding `real` (a canonical path).
#[cfg(unix)]
fn mount_point(real: &Path) -> PathBuf {
    use std::os::unix::fs::MetadataExt;
    let Ok(dev) = std::fs::metadata(real).map(|m| m.dev()) else {
        return real.to_path_buf();
    };
    let mut mount = real;
    while let Some(parent) = mount.parent() {
        match std::fs::metadata(parent) {
            Ok(m) if m.dev() == dev => mount = parent,
            _ => break,
        }
    }
    mount.to_path_buf()
}

/// The drive root of `real` (`C:\`, `\\server\share\`).
#[cfg(not(unix))]
fn mount_point(real: &Path) -> PathBuf {
    real.ancestors()
        .last()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| real.to_path_buf())
}

/// The volume UUID macOS reports for the file system mounted at `mount`.
#[cfg(target_os = "macos")]
fn os_volume_uuid(mount: &Path) -> Option<String> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    #[repr(C, packed(4))]
    struct Reply {
        len: u32,
        uuid: [u8; 16],
    }
    let c_path = CString::new(mount.as_os_str().as_bytes()).ok()?;
    // SAFETY: `attrlist` is a plain C struct, valid when zeroed.
    let mut list: libc::attrlist = unsafe { std::mem::zeroed() };
    list.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
    list.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID;
    let mut reply = Reply {
        len: 0,
        uuid: [0; 16],
    };
    // SAFETY: the path is NUL-terminated, `list` and `reply` live across the
    // call and the size given is the size of `reply`.
    let rc = unsafe {
        libc::getattrlist(
            c_path.as_ptr(),
            (&mut list as *mut libc::attrlist).cast(),
            (&mut reply as *mut Reply).cast(),
            std::mem::size_of::<Reply>(),
            libc::FSOPT_NOFOLLOW,
        )
    };
    let (len, uuid) = (reply.len, reply.uuid);
    if rc != 0 || (len as usize) < std::mem::size_of::<Reply>() || uuid == [0; 16] {
        return None;
    }
    // Two cards alike in the Mac at once (a clone, or two that a console
    // formatted without a serial): the second one gets a number made up for
    // this time only. The ones of FAT and exFAT come from their serial.
    (!is_made_up(&uuid) || !is_fat(&c_path)).then(|| format_uuid(&uuid))
}

/// A random UUID (version 4), not one computed from something.
#[cfg(any(target_os = "macos", test))]
fn is_made_up(uuid: &[u8; 16]) -> bool {
    uuid[6] >> 4 == 4
}

/// Whether the volume mounted at `mount` is FAT or exFAT.
#[cfg(target_os = "macos")]
fn is_fat(mount: &std::ffi::CStr) -> bool {
    let mut stat = std::mem::MaybeUninit::<libc::statfs>::zeroed();
    // SAFETY: `mount` is a C string and `stat` writable memory of its type,
    // read only on success; its name ends in a zero byte.
    unsafe {
        libc::statfs(mount.as_ptr(), stat.as_mut_ptr()) == 0 && {
            let stat = stat.assume_init();
            let name = std::ffi::CStr::from_ptr(stat.f_fstypename.as_ptr());
            matches!(name.to_bytes(), b"msdos" | b"exfat")
        }
    }
}

/// The UUID under `/dev/disk/by-uuid` whose device is mounted at `mount`.
#[cfg(target_os = "linux")]
fn os_volume_uuid(mount: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let dev = std::fs::metadata(mount).ok()?.dev();
    std::fs::read_dir("/dev/disk/by-uuid")
        .ok()?
        .flatten()
        .find(|e| std::fs::metadata(e.path()).is_ok_and(|m| m.rdev() == dev))
        .map(|e| e.file_name().to_string_lossy().into_owned())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn os_volume_uuid(_mount: &Path) -> Option<String> {
    None
}

/// `uuid` in the upper-case hyphenated form `diskutil` prints.
#[cfg(any(target_os = "macos", test))]
fn format_uuid(uuid: &[u8; 16]) -> String {
    let hex: String = uuid.iter().map(|b| format!("{b:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_path_is_shown_without_its_prefix() {
        let shown = |p: &str| without_verbatim(p);
        for (path, as_known) in [
            (r"\\?\V:\", r"V:\"),
            (r"\\?\C:", "C:"),
            (r"\\?\C:\Mis juegos\gba", r"C:\Mis juegos\gba"),
            (r"\\?\UNC\nas\roms\", r"\\nas\roms\"),
        ] {
            assert_eq!(shown(path).as_deref(), Some(as_known), "{path}");
        }
        // They are right as they are, or would be other files without it.
        for path in [
            r"V:\",
            "/Volumes/Card",
            "Card",
            r"\\?\Volume{0a1b}\",
            r"\\?\C:\roms\con.gba",
            r"\\?\C:\roms\Pack.",
            r"\\?\C:\roms\Pack \a.gba",
        ] {
            assert_eq!(shown(path), None, "{path}");
        }
        let long = format!(r"\\?\C:\{}", "a".repeat(300));
        assert_eq!(shown(&long), None);
    }

    /// The list of drives and the drive of a folder name it the same.
    #[cfg(windows)]
    #[test]
    fn a_drive_has_one_name() {
        let dir = tempfile::tempdir().unwrap();
        let id = volume_identity(dir.path()).unwrap();
        let drive = dir.path().to_string_lossy()[..3].to_string();
        assert_eq!(shown_path(&id.mount).to_uppercase(), drive.to_uppercase());
        assert!(!id.label.unwrap().starts_with(r"\\?\"));
    }

    #[test]
    fn a_fuse_mount_may_be_a_card_or_the_network() {
        assert_eq!(fs_type_is_local("vfat"), Some(true));
        assert_eq!(fs_type_is_local("nfs4"), Some(false));
        assert_eq!(fs_type_is_local("cifs"), Some(false));
        assert_eq!(fs_type_is_local("fuseblk"), Some(true));
        assert_eq!(fs_type_is_local("fuse.sshfs"), None);
    }

    #[test]
    fn mount_parents_match_the_os() {
        let parents = mount_parents();
        if cfg!(target_os = "macos") {
            assert_eq!(parents, [PathBuf::from("/Volumes")]);
        } else if cfg!(target_os = "linux") {
            assert_eq!(parents.last(), Some(&PathBuf::from("/media")));
        } else {
            assert!(parents.is_empty());
        }
    }

    #[test]
    fn a_random_uuid_is_told_from_a_computed_one() {
        let mut uuid = [0x11; 16];
        uuid[6] = 0x3B;
        assert!(!is_made_up(&uuid));
        uuid[6] = 0x4E;
        assert!(is_made_up(&uuid));
    }

    #[test]
    fn uuids_print_like_diskutil() {
        let uuid = [
            0x8b, 0x1e, 0x2d, 0x3c, 0x4b, 0x5a, 0x69, 0x78, 0x87, 0x96, 0xa5, 0xb4, 0xc3, 0xd2,
            0xe1, 0xf0,
        ];
        assert_eq!(format_uuid(&uuid), "8B1E2D3C-4B5A-6978-8796-A5B4C3D2E1F0");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_boot_volume_has_a_real_uuid() {
        let id = volume_uuid(Path::new("/")).unwrap();
        assert!(!id.starts_with("path:"), "{id}");
        assert_eq!(id.len(), 36, "{id}");
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn identity_of_temp_dir_is_strong_on_unix() {
        let dir = tempfile::tempdir().unwrap();
        let id = volume_identity(dir.path()).unwrap();
        assert!(id.id.starts_with("uuid:"), "{}", id.id);
        assert!(!id.weak);
        let real = dir.path().canonicalize().unwrap();
        assert!(real.starts_with(&id.mount), "{real:?} {:?}", id.mount);
    }

    #[test]
    fn identity_matches_volume_uuid() {
        let dir = tempfile::tempdir().unwrap();
        let uuid = volume_uuid(dir.path()).unwrap();
        let id = volume_identity(dir.path()).unwrap();
        // Windows names a volume by its GUID path, which is strong even
        // when `volume_uuid` (the file system serial) has nothing.
        if id.id.starts_with("guid:") {
            assert!(!id.weak, "{}", id.id);
        } else if uuid.starts_with("path:") {
            assert!(id.weak);
        } else {
            assert_eq!(id.id, format!("uuid:{uuid}"));
        }
    }

    #[test]
    fn format_guid_wraps_volume_name() {
        let name = r"\\?\Volume{1b3a5c7e-0000-0000-0000-100000000000}\";
        let mut wide: Vec<u16> = name.encode_utf16().collect();
        wide.push(0);
        wide.extend([0u16; 8]);
        assert_eq!(format_guid(&wide), Some(format!("guid:{name}")));
        assert_eq!(format_guid(&[0, 0]), None);
        assert_eq!(format_guid(&[]), None);
    }

    #[test]
    fn fake_resolver_picks_longest_mount() {
        use testing::FakeResolver;
        let fake = FakeResolver::new([("/", "uuid:BOOT"), ("/Volumes/Card", "uuid:CARD")]);
        let id = fake.identity(Path::new("/Volumes/Card/ROMS")).unwrap();
        assert_eq!(id.id, "uuid:CARD");
        assert_eq!(id.mount, PathBuf::from("/Volumes/Card"));
        assert_eq!(id.label.as_deref(), Some("Card"));
        assert_eq!(
            fake.identity(Path::new("/Users/x")).unwrap().id,
            "uuid:BOOT"
        );
        assert_eq!(fake.mounted().len(), 2);
    }
}
