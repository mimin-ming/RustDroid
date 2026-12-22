//! Managed storage paths and integrity helpers for RustDroid.
//!
//! This crate owns filesystem layout decisions for imported Android images and
//! other managed data. It does not know about QEMU or Android image metadata;
//! those belong in higher-level crates.

#![forbid(unsafe_code)]

use std::fs;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Errors returned by storage operations.
#[derive(Debug, Error)]
pub enum StorageError {
    /// The requested storage root is invalid.
    #[error("invalid storage root {path}: {reason}")]
    InvalidRoot {
        /// The path that was rejected.
        path: PathBuf,
        /// Why the path was rejected.
        reason: &'static str,
    },
    /// A managed path contains traversal or an absolute component.
    #[error("unsafe managed path {path}: {reason}")]
    UnsafePath {
        /// The path that was rejected.
        path: PathBuf,
        /// Why the path was rejected.
        reason: &'static str,
    },
    /// A filesystem operation failed.
    #[error("storage I/O error for {path}: {source}")]
    Io {
        /// The path involved in the failed operation.
        path: PathBuf,
        /// The underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// The stored checksum did not match the file contents.
    #[error("checksum mismatch for {path}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        /// The file whose checksum was checked.
        path: PathBuf,
        /// The expected checksum.
        expected: String,
        /// The checksum calculated from the file.
        actual: String,
    },
    /// A managed directory already exists.
    #[error("managed entry already exists: {path}")]
    AlreadyExists {
        /// The conflicting path.
        path: PathBuf,
    },
}

/// A validated root directory for managed RustDroid data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageRoot {
    path: PathBuf,
}

impl StorageRoot {
    /// Creates a storage root from an absolute or relative path.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::InvalidRoot`] when the path is empty or contains
    /// parent-directory traversal.
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, StorageError> {
        let path = path.into();
        if path.as_os_str().is_empty() {
            return Err(StorageError::InvalidRoot {
                path,
                reason: "the path must not be empty",
            });
        }
        if path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        {
            return Err(StorageError::InvalidRoot {
                path,
                reason: "the path must not contain parent traversal",
            });
        }
        Ok(Self { path })
    }

    /// Returns the underlying path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Creates the root directory and all parents if they do not exist.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::Io`] when creation fails.
    pub fn create(&self) -> Result<(), StorageError> {
        fs::create_dir_all(&self.path).map_err(|source| StorageError::Io {
            path: self.path.clone(),
            source,
        })
    }
}

/// Paths used for one managed image inside a storage root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedImagePaths {
    /// Final published directory for the image.
    pub image_dir: PathBuf,
    /// Directory used while staging and verifying the image.
    pub staging_dir: PathBuf,
    /// Directory for mutable user data belonging to the image.
    pub data_dir: PathBuf,
}

impl ManagedImagePaths {
    /// Builds managed paths for `image_id` under `root`.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::UnsafePath`] when `image_id` is not a safe single
    /// path component.
    pub fn for_image(root: &StorageRoot, image_id: &str) -> Result<Self, StorageError> {
        validate_path_component(image_id)?;
        let base = root.path().join("images").join(image_id);
        Ok(Self {
            image_dir: base.clone(),
            staging_dir: base.with_extension("staging"),
            data_dir: root.path().join("data").join(image_id),
        })
    }
}

/// Validates that `value` is one safe path component.
///
/// On Windows, drive prefixes, alternate data streams, reserved device names,
/// and trailing dots or spaces are rejected.
///
/// # Errors
///
/// Returns [`StorageError::UnsafePath`] when the value is empty, is `.` or
/// `..`, contains separators, or uses a Windows-only path form.
pub fn validate_path_component(value: &str) -> Result<(), StorageError> {
    let reject = |reason| {
        Err(StorageError::UnsafePath {
            path: PathBuf::from(value),
            reason,
        })
    };
    if value.is_empty() {
        return reject("the value must not be empty");
    }
    if value == "." || value == ".." || value.contains('/') || value.contains('\\') {
        return reject("the value must be one normal path component");
    }
    if let Some(reason) = component_name_error(value) {
        return reject(reason);
    }
    Ok(())
}

/// Returns the reason a path component is unsafe on the current platform, if any.
fn component_name_error(component: &str) -> Option<&'static str> {
    #[cfg(windows)]
    {
        windows_component_reason(component)
    }
    #[cfg(not(windows))]
    {
        let _ = component;
        None
    }
}

/// Returns the reason a Windows path component is unsafe, if any.
///
/// Windows treats drive prefixes and alternate data streams as path syntax,
/// maps reserved device names such as `CON` to devices, and strips trailing
/// dots and spaces, which makes distinct names alias each other.
#[cfg(windows)]
fn windows_component_reason(component: &str) -> Option<&'static str> {
    if component.contains(':') {
        return Some("the path component must not contain ':'");
    }
    if component.ends_with('.') || component.ends_with(' ') {
        return Some("the path component must not end with a dot or space");
    }
    let stem = component
        .split('.')
        .next()
        .unwrap_or(component)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let bytes = stem.as_bytes();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (bytes.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(bytes[3], b'1'..=b'9'));
    if reserved {
        return Some("the path component must not be a Windows reserved device name");
    }
    None
}

/// Validates that a relative path inside an archive or manifest is safe.
///
/// # Errors
///
/// Returns [`StorageError::UnsafePath`] when the path is absolute, contains
/// parent traversal, or contains a drive prefix.
pub fn validate_relative_path(path: &Path) -> Result<(), StorageError> {
    if path.as_os_str().is_empty() {
        return Err(StorageError::UnsafePath {
            path: path.to_path_buf(),
            reason: "the path must not be empty",
        });
    }
    if path.is_absolute() {
        return Err(StorageError::UnsafePath {
            path: path.to_path_buf(),
            reason: "the path must be relative",
        });
    }
    for component in path.components() {
        let Component::Normal(name) = component else {
            return Err(StorageError::UnsafePath {
                path: path.to_path_buf(),
                reason: "the path must contain only normal components",
            });
        };
        if let Some(reason) = component_name_error(&name.to_string_lossy()) {
            return Err(StorageError::UnsafePath {
                path: path.to_path_buf(),
                reason,
            });
        }
    }
    Ok(())
}

/// Publishes a staging directory as the final image directory.
///
/// The staging directory is renamed into place. If the final directory already
/// exists, publishing fails and the staging directory is left untouched.
///
/// # Errors
///
/// Returns [`StorageError::AlreadyExists`] when the target exists and
/// [`StorageError::Io`] for other filesystem errors.
pub fn publish_staging(staging: &Path, target: &Path) -> Result<(), StorageError> {
    if target.exists() {
        return Err(StorageError::AlreadyExists {
            path: target.to_path_buf(),
        });
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|source| StorageError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::rename(staging, target).map_err(|source| StorageError::Io {
        path: target.to_path_buf(),
        source,
    })
}

/// Reports the number of bytes available on the filesystem that contains
/// `path`.
///
/// # Errors
///
/// Returns [`StorageError::Io`] when the platform query fails.
pub fn available_bytes(path: &Path) -> Result<u64, StorageError> {
    rustdroid_platform::available_bytes(path).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Acquires an exclusive, non-blocking lock on `file`.
///
/// # Errors
///
/// Returns [`StorageError::Io`] when the platform lock call fails. A file
/// that is already locked yields an error with kind
/// [`std::io::ErrorKind::WouldBlock`].
pub fn acquire_exclusive_lock<'a>(
    file: &'a File,
    path: &Path,
) -> Result<rustdroid_platform::ExclusiveLock<'a>, StorageError> {
    rustdroid_platform::lock_file_exclusive(file).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Publishes a staging file as the final file.
///
/// The staging file is renamed into place. If the final file already exists,
/// publishing fails and the staging file is left untouched.
///
/// This check-then-rename sequence is not atomic against concurrent creators.
/// Callers must serialize creation of the same target (for example by holding
/// the exclusive lock on the file) to avoid a race.
///
/// # Errors
///
/// Returns [`StorageError::AlreadyExists`] when the target exists and
/// [`StorageError::Io`] for other filesystem errors.
pub fn publish_file(staging: &Path, target: &Path) -> Result<(), StorageError> {
    if target.exists() {
        return Err(StorageError::AlreadyExists {
            path: target.to_path_buf(),
        });
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|source| StorageError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::rename(staging, target).map_err(|source| StorageError::Io {
        path: target.to_path_buf(),
        source,
    })
}

/// Removes a directory and all of its contents.
///
/// Missing directories are not an error.
///
/// # Errors
///
/// Returns [`StorageError::Io`] when removal fails for a present directory.
pub fn remove_dir_all_if_exists(path: &Path) -> Result<(), StorageError> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(StorageError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Computes the lowercase hexadecimal SHA-256 digest of a file.
///
/// # Errors
///
/// Returns [`StorageError::Io`] when the file cannot be read.
pub fn sha256_file(path: &Path) -> Result<String, StorageError> {
    let mut file = fs::File::open(path).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|source| StorageError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex_encode(&hasher.finalize()))
}

/// Verifies that a file matches the expected SHA-256 digest.
///
/// # Errors
///
/// Returns [`StorageError::ChecksumMismatch`] when the digests differ and
/// [`StorageError::Io`] when the file cannot be read.
pub fn verify_sha256(path: &Path, expected: &str) -> Result<(), StorageError> {
    let actual = sha256_file(path)?;
    if actual.eq_ignore_ascii_case(expected.trim()) {
        Ok(())
    } else {
        Err(StorageError::ChecksumMismatch {
            path: path.to_path_buf(),
            expected: expected.to_owned(),
            actual,
        })
    }
}

/// Creates a qcow2 overlay file that uses `base` as its backing file.
///
/// The overlay is written to a temporary path first and published into place
/// only after it is fully initialized, so an interrupted creation leaves no
/// partial overlay behind. The base file is only read; it is never modified.
///
/// # Errors
///
/// Returns [`StorageError::Io`] when a filesystem operation fails,
/// [`StorageError::AlreadyExists`] when `overlay` already exists, and
/// [`StorageError::InvalidRoot`]-style errors are not used here.
pub fn create_qcow2_overlay(base: &Path, overlay: &Path) -> Result<(), StorageError> {
    if !base.is_file() {
        return Err(StorageError::Io {
            path: base.to_path_buf(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "base image not found"),
        });
    }
    if overlay.exists() {
        return Err(StorageError::AlreadyExists {
            path: overlay.to_path_buf(),
        });
    }

    let base_size = fs::metadata(base)
        .map_err(|source| StorageError::Io {
            path: base.to_path_buf(),
            source,
        })?
        .len();

    let bytes = build_qcow2_overlay_bytes(base, base_size);

    // Free-space sanity check before writing anything. The overlay file is
    // small: it only holds qcow2 metadata and references the base by path.
    let required = (bytes.len() as u64).saturating_add(64 * 1024);
    let parent = overlay.parent().unwrap_or_else(|| Path::new("."));
    if let Ok(available) = available_bytes(parent) {
        if available < required {
            return Err(StorageError::Io {
                path: overlay.to_path_buf(),
                source: std::io::Error::new(
                    std::io::ErrorKind::StorageFull,
                    format!("insufficient free space: need {required}, have {available}"),
                ),
            });
        }
    }

    fs::create_dir_all(parent).map_err(|source| StorageError::Io {
        path: parent.to_path_buf(),
        source,
    })?;

    let temp = overlay.with_extension("qcow2-creating");
    fs::write(&temp, &bytes).map_err(|source| StorageError::Io {
        path: temp.clone(),
        source,
    })?;

    if let Err(error) = publish_file(&temp, overlay) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

/// Builds the bytes of a minimal qcow2 v3 image with `base` as backing file.
fn build_qcow2_overlay_bytes(base: &Path, size: u64) -> Vec<u8> {
    const CLUSTER_BITS: u32 = 12;
    let cluster_size: u64 = 1 << CLUSTER_BITS;
    let l2_bits: u32 = CLUSTER_BITS - 3;
    let l1_bits_shift: u32 = CLUSTER_BITS + l2_bits;
    let l1_size: u64 = if size == 0 {
        1
    } else {
        ((size + (1u64 << l1_bits_shift) - 1) >> l1_bits_shift).max(1)
    };

    // Number of clusters needed for the L1 table (8 bytes per entry).
    let l1_clusters: u64 = (l1_size * 8).div_ceil(cluster_size).max(1);

    let backing_name = base.to_string_lossy();
    let backing_bytes = backing_name.as_bytes();
    // Store the backing file name inside cluster 0, after the 104-byte header.
    let backing_offset: u64 = 256;

    let backing_format = if base
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.eq_ignore_ascii_case("qcow2"))
        .unwrap_or(false)
    {
        "qcow2"
    } else {
        "raw"
    };

    // Clusters: header (0), refcount table (1), refcount block (2), L1 table (3..).
    let total_clusters: u64 = 3 + l1_clusters;
    let file_size = (total_clusters * cluster_size) as usize;
    let mut data = vec![0u8; file_size];

    // Cluster 0: header.
    let magic: [u8; 4] = [b'Q', b'F', b'I', 0xfb];
    data[0..4].copy_from_slice(&magic);
    write_be_u32(&mut data, 4, 3); // version
    write_be_u64(&mut data, 8, backing_offset); // backing_file_offset
    write_be_u32(&mut data, 16, backing_bytes.len() as u32); // backing_file_size
    write_be_u32(&mut data, 20, CLUSTER_BITS); // cluster_bits
    write_be_u64(&mut data, 24, size); // size
    write_be_u32(&mut data, 32, 0); // crypt_method
    write_be_u32(&mut data, 36, l1_size as u32); // l1_size
    write_be_u64(&mut data, 40, 3 * cluster_size); // l1_table_offset (cluster 3)
    write_be_u64(&mut data, 48, cluster_size); // refcount_table_offset (cluster 1)
    write_be_u32(&mut data, 56, 1); // refcount_table_clusters
    write_be_u32(&mut data, 60, 0); // nb_snapshots
    write_be_u64(&mut data, 64, 0); // snapshots_offset
    // incompatible/compatible/autoclear features (8 bytes each) at 72,80,88.
    write_be_u32(&mut data, 96, 4); // refcount_order
    write_be_u32(&mut data, 100, 104); // header_length

    // Header extension: backing file format (type 0xE2792ACA). This tells QEMU
    // the format of the backing file without probing.
    let ext_off = 104usize;
    write_be_u32(&mut data, ext_off, 0xE2792ACA); // extension type
    write_be_u32(&mut data, ext_off + 4, backing_format.len() as u32); // length
    let fmt_bytes = backing_format.as_bytes();
    data[ext_off + 8..ext_off + 8 + fmt_bytes.len()].copy_from_slice(fmt_bytes);
    // Terminator extension.
    let term_off = ext_off + 8 + ((fmt_bytes.len() + 7) & !7);
    write_be_u32(&mut data, term_off, 0); // type 0 = end
    write_be_u32(&mut data, term_off + 4, 0); // length 0

    // Backing file name.
    let off = backing_offset as usize;
    data[off..off + backing_bytes.len()].copy_from_slice(backing_bytes);

    // Cluster 1: refcount table -> points cluster 2 as the refcount block.
    write_be_u64(&mut data, cluster_size as usize, 2 * cluster_size);

    // Cluster 2: refcount block. Refcounts for clusters 0..total_clusters = 1.
    let rb_off = (2 * cluster_size) as usize;
    for i in 0..total_clusters as usize {
        if rb_off + (i + 1) * 2 <= data.len() {
            write_be_u16(&mut data, rb_off + i * 2, 1);
        }
    }

    // Cluster 3: l1 table stays zero (no L2 tables; reads fall through to backing).
    data
}

fn write_be_u16(buf: &mut [u8], offset: usize, value: u16) {
    buf[offset..offset + 2].copy_from_slice(&value.to_be_bytes());
}

fn write_be_u32(buf: &mut [u8], offset: usize, value: u32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
}

fn write_be_u64(buf: &mut [u8], offset: usize, value: u64) {
    buf[offset..offset + 8].copy_from_slice(&value.to_be_bytes());
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use tempfile::tempdir;

    #[test]
    fn storage_root_rejects_parent_traversal() {
        let error = StorageRoot::new("data/../images").expect_err("traversal rejected");
        assert!(matches!(error, StorageError::InvalidRoot { .. }));
    }

    #[test]
    fn path_component_rejects_separators() {
        assert!(validate_path_component("safe-id").is_ok());
        assert!(validate_path_component("a/b").is_err());
        assert!(validate_path_component("..").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn path_component_rejects_windows_drive_prefixes_and_devices() {
        for value in ["C:", "C:foo", "C:foo\\bar", "CON", "NUL.img", "foo:bar"] {
            assert!(
                matches!(
                    validate_path_component(value),
                    Err(StorageError::UnsafePath { .. })
                ),
                "expected rejection for {value}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn managed_image_paths_rejects_windows_drive_prefixes_and_devices() {
        let root = StorageRoot::new("managed-root").expect("root");
        for value in ["C:", "C:foo", "C:foo\\bar", "CON", "foo:bar"] {
            assert!(
                matches!(
                    ManagedImagePaths::for_image(&root, value),
                    Err(StorageError::UnsafePath { .. })
                ),
                "expected rejection for {value}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn relative_path_rejects_windows_devices_and_streams() {
        for value in [
            "CON.img",
            "sub/NUL.img",
            "foo:bar.img",
            "trailing.",
            "trailing ",
        ] {
            assert!(
                matches!(
                    validate_relative_path(Path::new(value)),
                    Err(StorageError::UnsafePath { .. })
                ),
                "expected rejection for {value}"
            );
        }
    }

    #[test]
    fn relative_path_rejects_absolute_and_traversal() {
        assert!(validate_relative_path(Path::new("system.img")).is_ok());
        assert!(validate_relative_path(Path::new("parts/system.img")).is_ok());
        assert!(validate_relative_path(Path::new("../system.img")).is_err());
        assert!(validate_relative_path(Path::new("/system.img")).is_err());
        assert!(validate_relative_path(Path::new("./system.img")).is_err());
        assert!(validate_relative_path(Path::new(".")).is_err());
    }

    #[test]
    fn sha256_verification_detects_mismatch() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("file.bin");
        let mut file = fs::File::create(&path).expect("create");
        file.write_all(b"rustdroid").expect("write");
        let actual = sha256_file(&path).expect("hash");
        verify_sha256(&path, &actual).expect("match");
        let wrong = "0".repeat(64);
        assert!(matches!(
            verify_sha256(&path, &wrong),
            Err(StorageError::ChecksumMismatch { .. })
        ));
    }

    #[test]
    fn publish_staging_moves_directory() {
        let dir = tempdir().expect("tempdir");
        let staging = dir.path().join("staging");
        let target = dir.path().join("published");
        fs::create_dir_all(&staging).expect("staging");
        fs::write(staging.join("a.txt"), b"a").expect("write");
        publish_staging(&staging, &target).expect("publish");
        assert!(!staging.exists());
        assert!(target.join("a.txt").exists());
    }

    #[test]
    fn available_bytes_reports_nonzero() {
        let dir = tempdir().expect("tempdir");
        let bytes = available_bytes(dir.path()).expect("available bytes");
        assert!(bytes > 0);
    }

    #[test]
    fn publish_file_moves_file() {
        let dir = tempdir().expect("tempdir");
        let staging = dir.path().join("staging.bin");
        let target = dir.path().join("published.bin");
        fs::write(&staging, b"data").expect("write");
        publish_file(&staging, &target).expect("publish");
        assert!(!staging.exists());
        assert_eq!(fs::read(&target).expect("read"), b"data");
    }

    #[test]
    fn publish_file_refuses_existing_target() {
        let dir = tempdir().expect("tempdir");
        let staging = dir.path().join("staging.bin");
        let target = dir.path().join("published.bin");
        fs::write(&staging, b"data").expect("write");
        fs::write(&target, b"old").expect("write");
        assert!(matches!(
            publish_file(&staging, &target),
            Err(StorageError::AlreadyExists { .. })
        ));
    }

    #[test]
    fn create_qcow2_overlay_leaves_base_unchanged() {
        let dir = tempdir().expect("tempdir");
        let base = dir.path().join("userdata.img");
        let overlay = dir.path().join("overlay.qcow2");
        fs::write(&base, b"base image bytes").expect("write base");
        let before = sha256_file(&base).expect("hash before");

        create_qcow2_overlay(&base, &overlay).expect("create overlay");

        let after = sha256_file(&base).expect("hash after");
        assert_eq!(before, after, "base image must not change");
        assert!(overlay.exists(), "overlay must be created");
        let mut header = [0u8; 4];
        fs::File::open(&overlay)
            .expect("open overlay")
            .read_exact(&mut header)
            .expect("read header");
        assert_eq!(&header, b"QFI\xfb", "overlay must start with qcow2 magic");
    }

    #[test]
    fn create_qcow2_overlay_refuses_existing_target() {
        let dir = tempdir().expect("tempdir");
        let base = dir.path().join("userdata.img");
        let overlay = dir.path().join("overlay.qcow2");
        fs::write(&base, b"base").expect("write base");
        fs::write(&overlay, b"existing").expect("write existing");
        assert!(matches!(
            create_qcow2_overlay(&base, &overlay),
            Err(StorageError::AlreadyExists { .. })
        ));
    }

    #[test]
    fn acquire_exclusive_lock_blocks_second() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("lock.bin");
        fs::write(&path, b"").expect("write");
        let file_a = File::options()
            .read(true)
            .write(true)
            .open(&path)
            .expect("open a");
        let file_b = File::options()
            .read(true)
            .write(true)
            .open(&path)
            .expect("open b");
        let _lock = acquire_exclusive_lock(&file_a, &path).expect("first lock");
        let second = acquire_exclusive_lock(&file_b, &path);
        assert!(
            second.is_err(),
            "second lock should fail while first is held"
        );
    }
}
