//! Android image metadata, import, verification, and compatibility for RustDroid.
//!
//! This crate treats image manifests as untrusted input. An image enters the
//! catalog only after every declared file has been checked for size and
//! checksum.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use rustdroid_core::{AndroidVersion, CpuArchitecture};
use rustdroid_storage::{
    ManagedImagePaths, StorageError, StorageRoot, publish_staging, remove_dir_all_if_exists,
    verify_sha256,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned by Android image operations.
#[derive(Debug, Error)]
pub enum AndroidError {
    /// The image identifier is invalid.
    #[error("invalid image id {value}: {reason}")]
    InvalidImageId {
        /// The rejected value.
        value: String,
        /// Why it was rejected.
        reason: &'static str,
    },
    /// Image metadata failed validation.
    #[error("invalid image metadata: {reason}")]
    InvalidMetadata {
        /// The validation failure.
        reason: &'static str,
    },
    /// A required file is missing.
    #[error("missing image file: {path}")]
    MissingFile {
        /// The missing relative path.
        path: PathBuf,
    },
    /// A file is not a regular file.
    #[error("not a regular file: {path}")]
    NotAFile {
        /// The rejected path.
        path: PathBuf,
    },
    /// A file size does not match its manifest entry.
    #[error("size mismatch for {path}: expected {expected}, got {actual}")]
    SizeMismatch {
        /// The relative path.
        path: PathBuf,
        /// The declared size.
        expected: u64,
        /// The actual file size.
        actual: u64,
    },
    /// The total image size exceeds the configured limit.
    #[error("image size {actual} bytes exceeds limit {limit} bytes")]
    SizeLimitExceeded {
        /// The actual total size.
        actual: u64,
        /// The configured limit.
        limit: u64,
    },
    /// The total size does not match the sum of file sizes.
    #[error("total size {declared} does not match file sum {actual}")]
    TotalSizeMismatch {
        /// The declared total size.
        declared: u64,
        /// The sum of file sizes.
        actual: u64,
    },
    /// A manifest checksum did not match.
    #[error(transparent)]
    Checksum(StorageError),
    /// A storage operation failed.
    #[error(transparent)]
    Storage(StorageError),
    /// A path inside a manifest is unsafe.
    #[error("unsafe image path: {0}")]
    UnsafePath(PathBuf),
    /// An image with this identifier already exists.
    #[error("image already exists: {0}")]
    AlreadyExists(String),
    /// The image architecture is incompatible with the host.
    #[error("image architecture {guest} is not compatible with host architecture {host}")]
    IncompatibleArchitecture {
        /// The image guest architecture.
        guest: CpuArchitecture,
        /// The host architecture.
        host: CpuArchitecture,
    },
    /// The catalog already contains this image.
    #[error("image already in catalog: {0}")]
    CatalogDuplicate(String),
    /// A filesystem operation failed.
    #[error("image I/O error for {path}: {source}")]
    Io {
        /// The path involved.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
    /// Manifest JSON could not be read or parsed.
    #[error("invalid image manifest: {0}")]
    Manifest(String),
    /// An unsupported image file extension.
    #[error("unsupported image file type: {0}")]
    UnsupportedFileType(String),
    /// An image archive is invalid or contains a rejected entry.
    #[error("invalid image archive: {0}")]
    Archive(String),
    /// The image is missing a file required for boot.
    #[error("image is missing a required boot file: {role}")]
    MissingBootFile {
        /// The missing file role.
        role: ImageFileRole,
    },
}

/// A validated image identifier.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ImageId(String);

impl ImageId {
    /// Creates a validated image identifier.
    ///
    /// # Errors
    ///
    /// Returns [`AndroidError::InvalidImageId`] when the value is not a safe,
    /// single path component.
    pub fn new(value: impl Into<String>) -> Result<Self, AndroidError> {
        let value = value.into();
        rustdroid_storage::validate_path_component(&value).map_err(|_error| {
            AndroidError::InvalidImageId {
                value: value.clone(),
                reason: "the image id must be one safe path component",
            }
        })?;
        Ok(Self(value))
    }

    /// Returns the identifier as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ImageId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The supported on-disk image formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFormat {
    /// A raw disk image.
    Raw,
    /// A sparse Android image.
    Sparse,
    /// A QEMU qcow2 image.
    Qcow2,
}

impl ImageFormat {
    /// Parses a format name.
    ///
    /// # Errors
    ///
    /// Returns [`AndroidError::InvalidMetadata`] for unknown formats.
    pub fn parse(value: &str) -> Result<Self, AndroidError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "raw" => Ok(Self::Raw),
            "sparse" => Ok(Self::Sparse),
            "qcow2" => Ok(Self::Qcow2),
            _ => Err(AndroidError::InvalidMetadata {
                reason: "image format must be raw, sparse, or qcow2",
            }),
        }
    }
}

/// The role of a file inside an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFileRole {
    /// Kernel image.
    Kernel,
    /// Initial ramdisk.
    Ramdisk,
    /// System partition.
    System,
    /// Vendor partition.
    Vendor,
    /// User data partition.
    Data,
    /// Any supporting file.
    Other,
}

impl ImageFileRole {
    /// Parses a role name.
    ///
    /// # Errors
    ///
    /// Returns [`AndroidError::InvalidMetadata`] for unknown roles.
    pub fn parse(value: &str) -> Result<Self, AndroidError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "kernel" => Ok(Self::Kernel),
            "ramdisk" => Ok(Self::Ramdisk),
            "system" => Ok(Self::System),
            "vendor" => Ok(Self::Vendor),
            "data" => Ok(Self::Data),
            "other" | "" => Ok(Self::Other),
            _ => Err(AndroidError::InvalidMetadata {
                reason: "file role must be kernel, ramdisk, system, vendor, data, or other",
            }),
        }
    }

    /// The roles required to boot an image.
    pub const REQUIRED_BOOT_ROLES: &'static [Self] =
        &[Self::Kernel, Self::Ramdisk, Self::System, Self::Data];

    /// Reports whether this role is required to boot an image.
    #[must_use]
    pub fn is_required_for_boot(&self) -> bool {
        Self::REQUIRED_BOOT_ROLES.contains(self)
    }
}

impl std::fmt::Display for ImageFileRole {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Kernel => "kernel",
            Self::Ramdisk => "ramdisk",
            Self::System => "system",
            Self::Vendor => "vendor",
            Self::Data => "data",
            Self::Other => "other",
        };
        formatter.write_str(name)
    }
}

/// One file that belongs to an image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageFile {
    /// Path relative to the image directory.
    pub path: PathBuf,
    /// File size in bytes.
    pub size: u64,
    /// Lowercase hexadecimal SHA-256 digest.
    pub sha256: String,
    /// The role of this file.
    pub role: ImageFileRole,
}

impl ImageFile {
    /// Validates this file entry.
    ///
    /// # Errors
    ///
    /// Returns [`AndroidError::InvalidMetadata`], [`AndroidError::UnsafePath`],
    /// or [`AndroidError::UnsupportedFileType`] when validation fails.
    pub fn validate(&self) -> Result<(), AndroidError> {
        rustdroid_storage::validate_relative_path(&self.path)?;
        if self.size == 0 {
            return Err(AndroidError::InvalidMetadata {
                reason: "image file size must be greater than zero",
            });
        }
        if self.sha256.len() != 64 || !self.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(AndroidError::InvalidMetadata {
                reason: "image file checksum must be a 64-character hexadecimal SHA-256 digest",
            });
        }
        let extension = self
            .path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        const ALLOWED: &[&str] = &["img", "raw", "bin", "qcow2", "sparse"];
        if !ALLOWED.contains(&extension.as_str()) {
            return Err(AndroidError::UnsupportedFileType(extension));
        }
        Ok(())
    }
}

impl From<StorageError> for AndroidError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::UnsafePath { path, .. } => Self::UnsafePath(path),
            StorageError::Io { path, source } => Self::Io { path, source },
            StorageError::AlreadyExists { path } => Self::AlreadyExists(path.display().to_string()),
            StorageError::ChecksumMismatch { .. } => Self::Checksum(error),
            StorageError::InvalidRoot { .. } => Self::Storage(error),
        }
    }
}

/// Metadata for one verified Android image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageMetadata {
    /// Stable image identifier.
    pub id: ImageId,
    /// Human-readable image name.
    pub name: String,
    /// Android major version.
    pub android_version: AndroidVersion,
    /// Guest CPU architecture.
    pub arch: CpuArchitecture,
    /// Image format.
    pub format: ImageFormat,
    /// Image source description.
    pub source: String,
    /// Files that make up the image.
    pub files: Vec<ImageFile>,
    /// Total size in bytes.
    pub total_size: u64,
}

impl ImageMetadata {
    /// Validates metadata and cross-field invariants.
    ///
    /// # Errors
    ///
    /// Returns [`AndroidError`] when a field or invariant is invalid.
    pub fn validate(&self) -> Result<(), AndroidError> {
        if self.name.is_empty() || self.name.len() > 128 {
            return Err(AndroidError::InvalidMetadata {
                reason: "image name must be 1 to 128 bytes long",
            });
        }
        if self.source.is_empty() || self.source.len() > 256 {
            return Err(AndroidError::InvalidMetadata {
                reason: "image source must be 1 to 256 bytes long",
            });
        }
        if self.files.is_empty() {
            return Err(AndroidError::InvalidMetadata {
                reason: "an image must contain at least one file",
            });
        }
        for file in &self.files {
            file.validate()?;
        }
        // Duplicate relative paths are not allowed.
        let mut seen = BTreeSet::new();
        for file in &self.files {
            if !seen.insert(file.path.clone()) {
                return Err(AndroidError::InvalidMetadata {
                    reason: "duplicate image file path",
                });
            }
        }
        let sum: u64 = self.files.iter().map(|file| file.size).sum();
        if sum != self.total_size {
            return Err(AndroidError::TotalSizeMismatch {
                declared: self.total_size,
                actual: sum,
            });
        }
        Ok(())
    }

    /// Reports whether this image can run on the given host architecture.
    #[must_use]
    pub fn compatible_with_host(&self, host_arch: CpuArchitecture) -> bool {
        self.arch == host_arch
    }

    /// Checks image compatibility with a host architecture.
    ///
    /// # Errors
    ///
    /// Returns [`AndroidError::IncompatibleArchitecture`] when they differ.
    pub fn require_compatible_host(&self, host_arch: CpuArchitecture) -> Result<(), AndroidError> {
        if self.compatible_with_host(host_arch) {
            Ok(())
        } else {
            Err(AndroidError::IncompatibleArchitecture {
                guest: self.arch,
                host: host_arch,
            })
        }
    }

    /// API level derived from the Android version.
    #[must_use]
    pub fn api_level(&self) -> u32 {
        self.android_version.api_level()
    }

    /// The file roles required to boot an image.
    #[must_use]
    pub fn required_boot_roles() -> &'static [ImageFileRole] {
        ImageFileRole::REQUIRED_BOOT_ROLES
    }

    /// Returns the first file with the given role, if any.
    ///
    /// Duplicate roles are allowed in metadata; this returns the first one.
    /// QEMU arg mapping uses the first file for each role.
    #[must_use]
    pub fn file_for_role(&self, role: ImageFileRole) -> Option<&ImageFile> {
        self.files.iter().find(|file| file.role == role)
    }

    /// Returns the required boot roles that this image is missing.
    #[must_use]
    pub fn missing_boot_roles(&self) -> Vec<ImageFileRole> {
        Self::required_boot_roles()
            .iter()
            .copied()
            .filter(|role| self.file_for_role(*role).is_none())
            .collect()
    }

    /// Reports whether this image has every file required to boot.
    #[must_use]
    pub fn has_required_boot_roles(&self) -> bool {
        self.missing_boot_roles().is_empty()
    }

    /// Validates that this image has every file required to boot.
    ///
    /// # Errors
    ///
    /// Returns [`AndroidError::MissingBootFile`] for the first missing role.
    pub fn validate_boot_layout(&self) -> Result<(), AndroidError> {
        if let Some(role) = self.missing_boot_roles().first() {
            return Err(AndroidError::MissingBootFile { role: *role });
        }
        Ok(())
    }
}

/// A manifest as read from an image directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageManifest {
    /// Human-readable image name.
    pub name: String,
    /// Android major version.
    pub android_version: u8,
    /// Guest architecture name.
    pub architecture: String,
    /// Image format name.
    pub format: String,
    /// Image source description.
    pub source: String,
    /// Image files.
    pub files: Vec<ImageManifestFile>,
    /// Total size in bytes.
    pub total_size: u64,
}

/// One file entry in an image manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageManifestFile {
    /// Relative file path.
    pub path: String,
    /// File size in bytes.
    pub size: u64,
    /// Lowercase hexadecimal SHA-256 digest.
    pub sha256: String,
    /// File role.
    pub role: String,
}

impl ImageManifest {
    /// Converts an untrusted manifest into validated metadata.
    ///
    /// # Errors
    ///
    /// Returns [`AndroidError`] when any field is invalid.
    pub fn into_metadata(self, id: ImageId) -> Result<ImageMetadata, AndroidError> {
        let android_version = AndroidVersion::new(self.android_version).map_err(|_| {
            AndroidError::InvalidMetadata {
                reason: "android_version must be between 10 and 16",
            }
        })?;
        let arch = match self.architecture.trim().to_ascii_lowercase().as_str() {
            "x86_64" | "x86-64" | "amd64" => CpuArchitecture::X86_64,
            "aarch64" | "arm64" => CpuArchitecture::Aarch64,
            _ => {
                return Err(AndroidError::InvalidMetadata {
                    reason: "architecture must be x86_64 or aarch64",
                });
            }
        };
        let format = ImageFormat::parse(&self.format)?;
        let mut files = Vec::with_capacity(self.files.len());
        for entry in self.files {
            files.push(ImageFile {
                path: PathBuf::from(entry.path),
                size: entry.size,
                sha256: entry.sha256,
                role: ImageFileRole::parse(&entry.role)?,
            });
        }
        let metadata = ImageMetadata {
            id,
            name: self.name,
            android_version,
            arch,
            format,
            source: self.source,
            files,
            total_size: self.total_size,
        };
        metadata.validate()?;
        Ok(metadata)
    }
}

/// An in-memory catalog of verified images.
#[derive(Debug, Default, Clone)]
pub struct ImageCatalog {
    images: BTreeMap<ImageId, ImageMetadata>,
}

impl ImageCatalog {
    /// Creates an empty catalog.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an image to the catalog.
    ///
    /// # Errors
    ///
    /// Returns [`AndroidError::CatalogDuplicate`] when the id already exists.
    pub fn add(&mut self, image: ImageMetadata) -> Result<(), AndroidError> {
        if self.images.contains_key(&image.id) {
            return Err(AndroidError::CatalogDuplicate(image.id.to_string()));
        }
        self.images.insert(image.id.clone(), image);
        Ok(())
    }

    /// Returns the image with the given id.
    #[must_use]
    pub fn get(&self, id: &ImageId) -> Option<&ImageMetadata> {
        self.images.get(id)
    }

    /// Removes an image from the catalog.
    pub fn remove(&mut self, id: &ImageId) -> Option<ImageMetadata> {
        self.images.remove(id)
    }

    /// Returns all cataloged images.
    #[must_use]
    pub fn all(&self) -> Vec<&ImageMetadata> {
        self.images.values().collect()
    }

    /// Loads a catalog from a storage root.
    ///
    /// Reads `catalog.json` when it exists; otherwise scans the managed image
    /// directories for `metadata.json` files. Every loaded image is validated,
    /// and duplicate entries are rejected. Only directories whose name matches
    /// the image id are scanned, which excludes staging directories.
    ///
    /// # Errors
    ///
    /// Returns [`AndroidError`] when a catalog or metadata file cannot be read
    /// or parsed, or when an entry fails validation.
    pub fn load(root: &StorageRoot) -> Result<Self, AndroidError> {
        let catalog_path = root.path().join("catalog.json");
        if catalog_path.is_file() {
            let text = fs::read_to_string(&catalog_path).map_err(|source| AndroidError::Io {
                path: catalog_path.clone(),
                source,
            })?;
            let images: Vec<ImageMetadata> = serde_json::from_str(&text)
                .map_err(|error| AndroidError::Manifest(error.to_string()))?;
            let mut catalog = Self::new();
            for image in images {
                ImageId::new(image.id.as_str())?;
                image.validate()?;
                catalog.add(image)?;
            }
            return Ok(catalog);
        }

        let mut catalog = Self::new();
        let images_dir = root.path().join("images");
        if !images_dir.is_dir() {
            return Ok(catalog);
        }
        let entries = fs::read_dir(&images_dir).map_err(|source| AndroidError::Io {
            path: images_dir.clone(),
            source,
        })?;
        for entry in entries {
            let entry = entry.map_err(|source| AndroidError::Io {
                path: images_dir.clone(),
                source,
            })?;
            let dir_name = entry.file_name().to_string_lossy().to_string();
            let metadata_path = entry.path().join("metadata.json");
            if !metadata_path.is_file() {
                continue;
            }
            let text = fs::read_to_string(&metadata_path).map_err(|source| AndroidError::Io {
                path: metadata_path.clone(),
                source,
            })?;
            let metadata: ImageMetadata = serde_json::from_str(&text)
                .map_err(|error| AndroidError::Manifest(error.to_string()))?;
            ImageId::new(metadata.id.as_str())?;
            metadata.validate()?;
            if dir_name != metadata.id.as_str() {
                continue;
            }
            catalog.add(metadata)?;
        }
        Ok(catalog)
    }

    /// Saves this catalog to `catalog.json` in the given storage root.
    ///
    /// The file is written through a temporary file and renamed into place.
    ///
    /// # Errors
    ///
    /// Returns [`AndroidError`] when the file cannot be written.
    pub fn save(&self, root: &StorageRoot) -> Result<(), AndroidError> {
        let path = root.path().join("catalog.json");
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| AndroidError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let images = self.all();
        let json = serde_json::to_string_pretty(&images)
            .map_err(|error| AndroidError::Manifest(error.to_string()))?;
        let temp_path = root.path().join("catalog.json.tmp");
        if let Err(source) = fs::write(&temp_path, json) {
            let _ = fs::remove_file(&temp_path);
            return Err(AndroidError::Io {
                path: temp_path,
                source,
            });
        }
        if let Err(source) = fs::rename(&temp_path, &path) {
            let _ = fs::remove_file(&temp_path);
            return Err(AndroidError::Io { path, source });
        }
        Ok(())
    }

    /// Returns the number of cataloged images.
    #[must_use]
    pub fn len(&self) -> usize {
        self.images.len()
    }

    /// Reports whether the catalog is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
    }
}

/// Imports an image from a directory into managed storage.
///
/// The directory must contain `manifest.json`. Every declared file is checked
/// for relative path safety, size, and SHA-256 before it is copied into the
/// managed location. The image is published only after all checks pass.
///
/// # Errors
///
/// Returns [`AndroidError`] when validation, verification, copying, or
/// publishing fails. A failed import removes its staging directory.
pub fn import_image(
    source_dir: &Path,
    managed_root: &StorageRoot,
    image_id: ImageId,
    max_total_bytes: u64,
    catalog: &mut ImageCatalog,
) -> Result<ImageMetadata, AndroidError> {
    let manifest_path = source_dir.join("manifest.json");
    let manifest_text = fs::read_to_string(&manifest_path).map_err(|source| {
        if source.kind() == std::io::ErrorKind::NotFound {
            AndroidError::MissingFile {
                path: PathBuf::from("manifest.json"),
            }
        } else {
            AndroidError::Io {
                path: manifest_path.clone(),
                source,
            }
        }
    })?;
    let manifest: ImageManifest = serde_json::from_str(&manifest_text)
        .map_err(|error| AndroidError::Manifest(error.to_string()))?;
    let metadata = manifest.into_metadata(image_id)?;

    if metadata.total_size > max_total_bytes {
        return Err(AndroidError::SizeLimitExceeded {
            actual: metadata.total_size,
            limit: max_total_bytes,
        });
    }

    // Verify every declared file before touching managed storage.
    for file in &metadata.files {
        let source_path = source_dir.join(&file.path);
        let entry_metadata = fs::metadata(&source_path).map_err(|source| {
            if source.kind() == std::io::ErrorKind::NotFound {
                AndroidError::MissingFile {
                    path: file.path.clone(),
                }
            } else {
                AndroidError::Io {
                    path: source_path.clone(),
                    source,
                }
            }
        })?;
        if !entry_metadata.is_file() {
            return Err(AndroidError::NotAFile { path: source_path });
        }
        let actual_size = entry_metadata.len();
        if actual_size != file.size {
            return Err(AndroidError::SizeMismatch {
                path: file.path.clone(),
                expected: file.size,
                actual: actual_size,
            });
        }
        verify_sha256(&source_path, &file.sha256).map_err(AndroidError::Checksum)?;
    }

    let paths = ManagedImagePaths::for_image(managed_root, metadata.id.as_str())?;
    if paths.image_dir.exists() {
        return Err(AndroidError::AlreadyExists(metadata.id.to_string()));
    }
    remove_dir_all_if_exists(&paths.staging_dir)?;
    fs::create_dir_all(&paths.staging_dir).map_err(|source| AndroidError::Io {
        path: paths.staging_dir.clone(),
        source,
    })?;

    for file in &metadata.files {
        let source_path = source_dir.join(&file.path);
        let target_path = paths.staging_dir.join(&file.path);
        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent).map_err(|source| AndroidError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        fs::copy(&source_path, &target_path).map_err(|source| AndroidError::Io {
            path: target_path.clone(),
            source,
        })?;
    }

    let metadata_path = paths.staging_dir.join("metadata.json");
    let metadata_json = serde_json::to_string_pretty(&metadata)
        .map_err(|error| AndroidError::Manifest(error.to_string()))?;
    fs::write(&metadata_path, metadata_json).map_err(|source| AndroidError::Io {
        path: metadata_path,
        source,
    })?;

    if let Err(error) = publish_staging(&paths.staging_dir, &paths.image_dir) {
        let _ = remove_dir_all_if_exists(&paths.staging_dir);
        return Err(AndroidError::from(error));
    }

    if let Err(error) = catalog.add(metadata.clone()) {
        let _ = remove_dir_all_if_exists(&paths.image_dir);
        return Err(error);
    }

    Ok(metadata)
}

/// Maximum accepted size of `manifest.json` inside an image archive.
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

fn validate_archive_entry(entry: &zip::read::ZipFile<'_>) -> Result<PathBuf, AndroidError> {
    let path = PathBuf::from(entry.name());
    rustdroid_storage::validate_relative_path(&path)?;
    if let Some(mode) = entry.unix_mode() {
        let kind = mode & 0o170000;
        if !matches!(kind, 0 | 0o040000 | 0o100000) {
            return Err(AndroidError::Archive(format!(
                "unsupported archive entry type: {}",
                entry.name()
            )));
        }
    }
    Ok(path)
}

fn zip_error(error: zip::result::ZipError) -> AndroidError {
    AndroidError::Archive(error.to_string())
}

/// Imports an image from a zip archive into managed storage.
///
/// The archive must contain `manifest.json` at its root. Entry paths and
/// types, declared sizes, and the total size limit are checked before any
/// entry is extracted. Extraction uses a temporary directory, and the image
/// is published only after [`import_image`] verifies every file.
///
/// # Errors
///
/// Returns [`AndroidError`] when the archive is invalid, an entry is unsafe
/// or unexpected, a size limit is exceeded, or verification or publishing
/// fails.
pub fn import_image_archive(
    archive_path: &Path,
    managed_root: &StorageRoot,
    image_id: ImageId,
    max_total_bytes: u64,
    catalog: &mut ImageCatalog,
) -> Result<ImageMetadata, AndroidError> {
    let extension = archive_path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if extension != "zip" {
        return Err(AndroidError::UnsupportedFileType(extension));
    }
    let file = fs::File::open(archive_path).map_err(|source| AndroidError::Io {
        path: archive_path.to_path_buf(),
        source,
    })?;
    let mut archive = zip::ZipArchive::new(file).map_err(zip_error)?;

    let mut names = BTreeSet::new();
    let mut manifest_text = None;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(zip_error)?;
        let path = validate_archive_entry(&entry)?;
        if !names.insert(entry.name().to_owned()) {
            return Err(AndroidError::Archive(format!(
                "duplicate archive entry: {}",
                entry.name()
            )));
        }
        if path == Path::new("manifest.json") {
            if entry.is_dir() {
                return Err(AndroidError::Archive(
                    "manifest.json must be a regular file".to_owned(),
                ));
            }
            let mut text = String::new();
            (&mut entry)
                .take(MAX_MANIFEST_BYTES + 1)
                .read_to_string(&mut text)
                .map_err(|error| AndroidError::Manifest(error.to_string()))?;
            if text.len() as u64 > MAX_MANIFEST_BYTES {
                return Err(AndroidError::Archive(
                    "manifest.json exceeds the size limit".to_owned(),
                ));
            }
            manifest_text = Some(text);
        }
    }
    let manifest_text = manifest_text.ok_or_else(|| AndroidError::MissingFile {
        path: PathBuf::from("manifest.json"),
    })?;
    let manifest: ImageManifest = serde_json::from_str(&manifest_text)
        .map_err(|error| AndroidError::Manifest(error.to_string()))?;
    let metadata = manifest.into_metadata(image_id.clone())?;
    if metadata.total_size > max_total_bytes {
        return Err(AndroidError::SizeLimitExceeded {
            actual: metadata.total_size,
            limit: max_total_bytes,
        });
    }

    let mut present = BTreeSet::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(zip_error)?;
        if entry.is_dir() {
            continue;
        }
        let path = PathBuf::from(entry.name());
        if path == Path::new("manifest.json") {
            continue;
        }
        let file = metadata
            .files
            .iter()
            .find(|file| file.path == path)
            .ok_or_else(|| {
                AndroidError::Archive(format!("unexpected archive entry: {}", entry.name()))
            })?;
        if entry.size() != file.size {
            return Err(AndroidError::SizeMismatch {
                path: file.path.clone(),
                expected: file.size,
                actual: entry.size(),
            });
        }
        present.insert(file.path.clone());
    }
    for file in &metadata.files {
        if !present.contains(&file.path) {
            return Err(AndroidError::MissingFile {
                path: file.path.clone(),
            });
        }
    }

    let extraction = tempfile::tempdir().map_err(|source| AndroidError::Io {
        path: std::env::temp_dir(),
        source,
    })?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(zip_error)?;
        if entry.is_dir() {
            continue;
        }
        let target = extraction.path().join(entry.name());
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|source| AndroidError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let declared_size = entry.size();
        let mut output = fs::File::create(&target).map_err(|source| AndroidError::Io {
            path: target.clone(),
            source,
        })?;
        let limit = declared_size.saturating_add(1);
        let copied =
            std::io::copy(&mut (&mut entry).take(limit), &mut output).map_err(|source| {
                AndroidError::Io {
                    path: target.clone(),
                    source,
                }
            })?;
        if copied != declared_size {
            return Err(AndroidError::Archive(format!(
                "archive entry size changed during extraction: {}",
                entry.name()
            )));
        }
    }

    import_image(
        extraction.path(),
        managed_root,
        image_id,
        max_total_bytes,
        catalog,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustdroid_storage::StorageRoot;
    use tempfile::tempdir;

    fn write_manifest(dir: &Path, content: &str) {
        fs::write(dir.join("manifest.json"), content).expect("manifest");
    }

    #[test]
    fn import_verifies_and_publishes_image() {
        let source = tempdir().expect("source");
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let data = b"system image data";
        fs::write(source.path().join("system.img"), data).expect("write");
        let hash = rustdroid_storage::sha256_file(&source.path().join("system.img")).expect("hash");
        write_manifest(
            source.path(),
            &format!(
                r#"{{
  "name": "test image",
  "android_version": 13,
  "architecture": "x86_64",
  "format": "raw",
  "source": "user",
  "files": [
    {{"path": "system.img", "size": {}, "sha256": "{}", "role": "system"}}
  ],
  "total_size": {}
}}"#,
                data.len(),
                hash,
                data.len()
            ),
        );

        let mut catalog = ImageCatalog::new();
        let id = ImageId::new("test-image").expect("id");
        let metadata = import_image(source.path(), &root, id.clone(), 1024 * 1024, &mut catalog)
            .expect("import");
        assert_eq!(metadata.name, "test image");
        assert_eq!(catalog.len(), 1);
        assert!(
            root.path()
                .join("images")
                .join("test-image")
                .join("system.img")
                .exists()
        );
        assert!(
            root.path()
                .join("images")
                .join("test-image")
                .join("metadata.json")
                .exists()
        );
    }

    #[test]
    fn import_rejects_checksum_mismatch() {
        let source = tempdir().expect("source");
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        fs::write(source.path().join("system.img"), b"data").expect("write");
        write_manifest(
            source.path(),
            r#"{
  "name": "bad image",
  "android_version": 13,
  "architecture": "x86_64",
  "format": "raw",
  "source": "user",
  "files": [
    {"path": "system.img", "size": 4, "sha256": "0000000000000000000000000000000000000000000000000000000000000000", "role": "system"}
  ],
  "total_size": 4
}"#,
        );

        let mut catalog = ImageCatalog::new();
        let id = ImageId::new("bad-image").expect("id");
        let result = import_image(source.path(), &root, id, 1024 * 1024, &mut catalog);
        assert!(matches!(result, Err(AndroidError::Checksum(_))));
        assert!(!root.path().join("images").join("bad-image").exists());
        assert!(catalog.is_empty());
    }

    #[test]
    fn import_rejects_path_traversal() {
        let source = tempdir().expect("source");
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        fs::write(source.path().join("system.img"), b"data").expect("write");
        write_manifest(
            source.path(),
            r#"{
  "name": "traversal image",
  "android_version": 13,
  "architecture": "x86_64",
  "format": "raw",
  "source": "user",
  "files": [
    {"path": "../escape.img", "size": 4, "sha256": "0000000000000000000000000000000000000000000000000000000000000000", "role": "system"}
  ],
  "total_size": 4
}"#,
        );

        let mut catalog = ImageCatalog::new();
        let id = ImageId::new("traversal-image").expect("id");
        let result = import_image(source.path(), &root, id, 1024 * 1024, &mut catalog);
        assert!(matches!(result, Err(AndroidError::UnsafePath(_))));
        assert!(catalog.is_empty());
    }

    #[test]
    fn import_rejects_size_limit() {
        let source = tempdir().expect("source");
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let data = b"data";
        fs::write(source.path().join("system.img"), data).expect("write");
        let hash = rustdroid_storage::sha256_file(&source.path().join("system.img")).expect("hash");
        write_manifest(
            source.path(),
            &format!(
                r#"{{
  "name": "large image",
  "android_version": 13,
  "architecture": "x86_64",
  "format": "raw",
  "source": "user",
  "files": [
    {{"path": "system.img", "size": {}, "sha256": "{}", "role": "system"}}
  ],
  "total_size": {}
}}"#,
                data.len(),
                hash,
                data.len()
            ),
        );

        let mut catalog = ImageCatalog::new();
        let id = ImageId::new("large-image").expect("id");
        let result = import_image(source.path(), &root, id, 3, &mut catalog);
        assert!(matches!(
            result,
            Err(AndroidError::SizeLimitExceeded {
                actual: 4,
                limit: 3
            })
        ));
        assert!(!root.path().join("images").join("large-image").exists());
        assert!(catalog.is_empty());
    }

    #[test]
    fn import_rejects_duplicate_image_id() {
        let source = tempdir().expect("source");
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let data = b"data";
        fs::write(source.path().join("system.img"), data).expect("write");
        let hash = rustdroid_storage::sha256_file(&source.path().join("system.img")).expect("hash");
        write_manifest(
            source.path(),
            &format!(
                r#"{{
  "name": "duplicate image",
  "android_version": 13,
  "architecture": "x86_64",
  "format": "raw",
  "source": "user",
  "files": [
    {{"path": "system.img", "size": {}, "sha256": "{}", "role": "system"}}
  ],
  "total_size": {}
}}"#,
                data.len(),
                hash,
                data.len()
            ),
        );

        let mut catalog = ImageCatalog::new();
        let id = ImageId::new("duplicate-image").expect("id");
        import_image(source.path(), &root, id.clone(), 1024 * 1024, &mut catalog)
            .expect("first import");
        let result = import_image(source.path(), &root, id, 1024 * 1024, &mut catalog);
        assert!(matches!(result, Err(AndroidError::AlreadyExists(_))));
        assert_eq!(catalog.len(), 1);
    }

    #[test]
    fn import_rejects_missing_file() {
        let source = tempdir().expect("source");
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        write_manifest(
            source.path(),
            &format!(
                r#"{{
  "name": "missing file image",
  "android_version": 13,
  "architecture": "x86_64",
  "format": "raw",
  "source": "user",
  "files": [
    {{"path": "missing.img", "size": 4, "sha256": "{}", "role": "system"}}
  ],
  "total_size": 4
}}"#,
                "0".repeat(64)
            ),
        );

        let mut catalog = ImageCatalog::new();
        let id = ImageId::new("missing-image").expect("id");
        let result = import_image(source.path(), &root, id, 1024 * 1024, &mut catalog);
        match result {
            Err(AndroidError::MissingFile { path }) => {
                assert_eq!(path, PathBuf::from("missing.img"));
            }
            other => panic!("unexpected result: {other:?}"),
        }
        assert!(!root.path().join("images").join("missing-image").exists());
        assert!(catalog.is_empty());
    }

    #[test]
    fn import_rejects_unsupported_file_type_before_io() {
        let source = tempdir().expect("source");
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        write_manifest(
            source.path(),
            &format!(
                r#"{{
  "name": "wrong type image",
  "android_version": 13,
  "architecture": "x86_64",
  "format": "raw",
  "source": "user",
  "files": [
    {{"path": "missing.txt", "size": 4, "sha256": "{}", "role": "system"}}
  ],
  "total_size": 4
}}"#,
                "0".repeat(64)
            ),
        );

        let mut catalog = ImageCatalog::new();
        let id = ImageId::new("wrong-type-image").expect("id");
        let result = import_image(source.path(), &root, id, 1024 * 1024, &mut catalog);
        assert!(matches!(result, Err(AndroidError::UnsupportedFileType(_))));
        assert!(catalog.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn image_id_rejects_windows_drive_prefixes_and_devices() {
        for value in ["C:", "C:foo", "C:foo\\bar", "CON", "foo:bar"] {
            assert!(
                matches!(
                    ImageId::new(value),
                    Err(AndroidError::InvalidImageId { .. })
                ),
                "expected rejection for {value}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn archive_import_rejects_windows_device_and_stream_entry() {
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let data = b"data";
        for entry in ["CON.img", "foo:bar.img"] {
            let source = tempdir().expect("source");
            let manifest = manifest_for("device name", "x86_64", &[(entry, data)]);
            let archive_path = source.path().join("image.zip");
            write_zip(
                &archive_path,
                &[("manifest.json", manifest.as_bytes()), (entry, data)],
            );
            let mut catalog = ImageCatalog::new();
            let id = ImageId::new("archive-device").expect("id");
            let result = import_image_archive(&archive_path, &root, id, 1024 * 1024, &mut catalog);
            assert!(
                matches!(result, Err(AndroidError::UnsafePath(_))),
                "expected unsafe path for {entry}"
            );
            assert!(catalog.is_empty());
            assert!(!managed.path().join("images").exists());
        }
    }

    #[test]
    fn catalog_save_load_roundtrip() {
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let image = ImageMetadata {
            id: ImageId::new("persisted-image").expect("id"),
            name: "persisted image".to_owned(),
            android_version: AndroidVersion::new(13).expect("version"),
            arch: CpuArchitecture::X86_64,
            format: ImageFormat::Raw,
            source: "user".to_owned(),
            files: vec![ImageFile {
                path: PathBuf::from("system.img"),
                size: 4,
                sha256: "0".repeat(64),
                role: ImageFileRole::System,
            }],
            total_size: 4,
        };
        let mut catalog = ImageCatalog::new();
        catalog.add(image.clone()).expect("add");
        catalog.save(&root).expect("save");
        assert!(root.path().join("catalog.json").is_file());
        assert!(!root.path().join("catalog.json.tmp").exists());

        let loaded = ImageCatalog::load(&root).expect("load");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded.get(&image.id).expect("get").name, "persisted image");
    }

    #[test]
    fn catalog_accumulates_across_saves() {
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        for name in ["first-image", "second-image"] {
            let image = ImageMetadata {
                id: ImageId::new(name).expect("id"),
                name: name.to_owned(),
                android_version: AndroidVersion::new(13).expect("version"),
                arch: CpuArchitecture::X86_64,
                format: ImageFormat::Raw,
                source: "user".to_owned(),
                files: vec![ImageFile {
                    path: PathBuf::from("system.img"),
                    size: 4,
                    sha256: "0".repeat(64),
                    role: ImageFileRole::System,
                }],
                total_size: 4,
            };
            let mut catalog = ImageCatalog::load(&root).expect("load");
            catalog.add(image).expect("add");
            catalog.save(&root).expect("save");
        }
        let loaded = ImageCatalog::load(&root).expect("load");
        assert_eq!(loaded.len(), 2);
    }

    #[test]
    fn catalog_load_skips_staging_dirs() {
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        // A valid published image.
        let image_dir = root.path().join("images").join("good-image");
        fs::create_dir_all(&image_dir).expect("dir");
        let image = ImageMetadata {
            id: ImageId::new("good-image").expect("id"),
            name: "good image".to_owned(),
            android_version: AndroidVersion::new(13).expect("version"),
            arch: CpuArchitecture::X86_64,
            format: ImageFormat::Raw,
            source: "user".to_owned(),
            files: vec![ImageFile {
                path: PathBuf::from("system.img"),
                size: 4,
                sha256: "0".repeat(64),
                role: ImageFileRole::System,
            }],
            total_size: 4,
        };
        let json = serde_json::to_string_pretty(&image).expect("json");
        fs::write(image_dir.join("metadata.json"), &json).expect("write");
        // A staging dir with a mismatched directory name.
        let staging_dir = root.path().join("images").join("bad-image.staging");
        fs::create_dir_all(&staging_dir).expect("dir");
        fs::write(staging_dir.join("metadata.json"), &json).expect("write");

        let loaded = ImageCatalog::load(&root).expect("load");
        assert_eq!(loaded.len(), 1);
        assert!(loaded.get(&image.id).is_some());
    }

    #[test]
    fn catalog_load_rejects_invalid_metadata() {
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let image_dir = root.path().join("images").join("bad-image");
        fs::create_dir_all(&image_dir).expect("dir");
        let image = ImageMetadata {
            id: ImageId::new("bad-image").expect("id"),
            name: "bad image".to_owned(),
            android_version: AndroidVersion::new(13).expect("version"),
            arch: CpuArchitecture::X86_64,
            format: ImageFormat::Raw,
            source: "user".to_owned(),
            files: vec![ImageFile {
                path: PathBuf::from("system.img"),
                size: 4,
                sha256: "0".repeat(64),
                role: ImageFileRole::System,
            }],
            total_size: 999, // mismatched total
        };
        let json = serde_json::to_string_pretty(&image).expect("json");
        fs::write(image_dir.join("metadata.json"), json).expect("write");

        let result = ImageCatalog::load(&root);
        assert!(result.is_err());
    }

    #[test]
    fn catalog_load_rejects_duplicate_entries() {
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let image = ImageMetadata {
            id: ImageId::new("dup-image").expect("id"),
            name: "dup image".to_owned(),
            android_version: AndroidVersion::new(13).expect("version"),
            arch: CpuArchitecture::X86_64,
            format: ImageFormat::Raw,
            source: "user".to_owned(),
            files: vec![ImageFile {
                path: PathBuf::from("system.img"),
                size: 4,
                sha256: "0".repeat(64),
                role: ImageFileRole::System,
            }],
            total_size: 4,
        };
        let json = serde_json::to_string_pretty(&vec![image.clone(), image]).expect("json");
        fs::create_dir_all(root.path()).expect("root");
        fs::write(root.path().join("catalog.json"), json).expect("write");

        let result = ImageCatalog::load(&root);
        assert!(matches!(result, Err(AndroidError::CatalogDuplicate(_))));
    }

    #[test]
    fn catalog_loads_from_metadata_scan() {
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let image_dir = root.path().join("images").join("scanned-image");
        fs::create_dir_all(&image_dir).expect("dir");
        let image = ImageMetadata {
            id: ImageId::new("scanned-image").expect("id"),
            name: "scanned image".to_owned(),
            android_version: AndroidVersion::new(13).expect("version"),
            arch: CpuArchitecture::X86_64,
            format: ImageFormat::Raw,
            source: "user".to_owned(),
            files: vec![ImageFile {
                path: PathBuf::from("system.img"),
                size: 4,
                sha256: "0".repeat(64),
                role: ImageFileRole::System,
            }],
            total_size: 4,
        };
        let json = serde_json::to_string_pretty(&image).expect("json");
        fs::write(image_dir.join("metadata.json"), json).expect("write");

        let loaded = ImageCatalog::load(&root).expect("load");
        assert_eq!(loaded.len(), 1);
        assert!(loaded.get(&image.id).is_some());
    }

    #[test]
    fn catalog_rejects_duplicate_image_id() {
        let mut catalog = ImageCatalog::new();
        let image = ImageMetadata {
            id: ImageId::new("catalog-image").expect("id"),
            name: "catalog image".to_owned(),
            android_version: AndroidVersion::new(13).expect("version"),
            arch: CpuArchitecture::X86_64,
            format: ImageFormat::Raw,
            source: "user".to_owned(),
            files: vec![ImageFile {
                path: PathBuf::from("system.img"),
                size: 4,
                sha256: "0".repeat(64),
                role: ImageFileRole::System,
            }],
            total_size: 4,
        };
        catalog.add(image.clone()).expect("first add");
        let result = catalog.add(image);
        assert!(matches!(result, Err(AndroidError::CatalogDuplicate(_))));
        assert_eq!(catalog.len(), 1);
    }

    fn manifest_for(name: &str, arch: &str, files: &[(&str, &[u8])]) -> String {
        let entries: Vec<String> = files
            .iter()
            .map(|(path, data)| {
                let hash = {
                    use sha2::Digest;
                    let digest = sha2::Sha256::digest(data);
                    digest
                        .iter()
                        .map(|byte| format!("{byte:02x}"))
                        .collect::<String>()
                };
                format!(
                    r#"{{"path": "{path}", "size": {}, "sha256": "{hash}", "role": "system"}}"#,
                    data.len()
                )
            })
            .collect();
        let total: usize = files.iter().map(|(_, data)| data.len()).sum();
        format!(
            r#"{{
  "name": "{name}",
  "android_version": 13,
  "architecture": "{arch}",
  "format": "raw",
  "source": "user",
  "files": [{}],
  "total_size": {total}
}}"#,
            entries.join(", ")
        )
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        use std::io::Write;
        let file = fs::File::create(path).expect("create zip");
        let mut writer = zip::ZipWriter::new(file);
        for (name, data) in entries {
            writer
                .start_file(*name, zip::write::FileOptions::default())
                .expect("zip entry");
            writer.write_all(data).expect("zip data");
        }
        writer.finish().expect("finish zip");
    }

    #[test]
    fn archive_import_verifies_and_publishes_image() {
        let source = tempdir().expect("source");
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let data = b"system image data";
        let manifest = manifest_for("archive image", "x86_64", &[("system.img", data)]);
        let archive_path = source.path().join("image.zip");
        write_zip(
            &archive_path,
            &[("manifest.json", manifest.as_bytes()), ("system.img", data)],
        );

        let mut catalog = ImageCatalog::new();
        let id = ImageId::new("archive-image").expect("id");
        let metadata = import_image_archive(&archive_path, &root, id, 1024 * 1024, &mut catalog)
            .expect("archive import");
        assert_eq!(metadata.name, "archive image");
        assert_eq!(catalog.len(), 1);
        assert!(
            root.path()
                .join("images")
                .join("archive-image")
                .join("system.img")
                .exists()
        );
    }

    #[test]
    fn archive_import_rejects_unsafe_entry_path() {
        let source = tempdir().expect("source");
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let data = b"data";
        let manifest = manifest_for("traversal", "x86_64", &[("system.img", data)]);
        let archive_path = source.path().join("image.zip");
        write_zip(
            &archive_path,
            &[
                ("manifest.json", manifest.as_bytes()),
                ("system.img", data),
                ("../escape.img", data),
            ],
        );

        let mut catalog = ImageCatalog::new();
        let id = ImageId::new("archive-traversal").expect("id");
        let result = import_image_archive(&archive_path, &root, id, 1024 * 1024, &mut catalog);
        assert!(matches!(result, Err(AndroidError::UnsafePath(_))));
        assert!(catalog.is_empty());
        assert!(!managed.path().join("images").exists());
    }

    #[test]
    fn archive_import_rejects_unexpected_entry() {
        let source = tempdir().expect("source");
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let data = b"data";
        let manifest = manifest_for("unexpected", "x86_64", &[("system.img", data)]);
        let archive_path = source.path().join("image.zip");
        write_zip(
            &archive_path,
            &[
                ("manifest.json", manifest.as_bytes()),
                ("system.img", data),
                ("extra.img", data),
            ],
        );

        let mut catalog = ImageCatalog::new();
        let id = ImageId::new("archive-unexpected").expect("id");
        let result = import_image_archive(&archive_path, &root, id, 1024 * 1024, &mut catalog);
        assert!(matches!(result, Err(AndroidError::Archive(_))));
        assert!(catalog.is_empty());
    }

    #[test]
    fn archive_import_rejects_entry_size_mismatch() {
        let source = tempdir().expect("source");
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let data = b"data";
        let manifest = manifest_for("size mismatch", "x86_64", &[("system.img", data)]);
        let archive_path = source.path().join("image.zip");
        write_zip(
            &archive_path,
            &[
                ("manifest.json", manifest.as_bytes()),
                ("system.img", b"larger data"),
            ],
        );

        let mut catalog = ImageCatalog::new();
        let id = ImageId::new("archive-size").expect("id");
        let result = import_image_archive(&archive_path, &root, id, 1024 * 1024, &mut catalog);
        assert!(matches!(result, Err(AndroidError::SizeMismatch { .. })));
        assert!(!root.path().join("images").join("archive-size").exists());
        assert!(catalog.is_empty());
    }

    #[test]
    fn archive_import_rejects_missing_entry() {
        let source = tempdir().expect("source");
        let managed = tempdir().expect("managed");
        let root = StorageRoot::new(managed.path()).expect("root");
        let data = b"data";
        let manifest = manifest_for("missing", "x86_64", &[("system.img", data)]);
        let archive_path = source.path().join("image.zip");
        write_zip(&archive_path, &[("manifest.json", manifest.as_bytes())]);

        let mut catalog = ImageCatalog::new();
        let id = ImageId::new("archive-missing").expect("id");
        let result = import_image_archive(&archive_path, &root, id, 1024 * 1024, &mut catalog);
        assert!(matches!(result, Err(AndroidError::MissingFile { .. })));
        assert!(catalog.is_empty());
    }

    #[test]
    fn compatibility_rejects_cross_architecture() {
        let image = ImageMetadata {
            id: ImageId::new("arch-image").expect("id"),
            name: "arch image".to_owned(),
            android_version: AndroidVersion::new(13).expect("version"),
            arch: CpuArchitecture::Aarch64,
            format: ImageFormat::Raw,
            source: "user".to_owned(),
            files: vec![ImageFile {
                path: PathBuf::from("system.img"),
                size: 4,
                sha256: "0".repeat(64),
                role: ImageFileRole::System,
            }],
            total_size: 4,
        };
        assert!(!image.compatible_with_host(CpuArchitecture::X86_64));
        assert!(
            image
                .require_compatible_host(CpuArchitecture::Aarch64)
                .is_ok()
        );
    }

    fn boot_image(files: &[ImageFileRole]) -> ImageMetadata {
        ImageMetadata {
            id: ImageId::new("boot-image").expect("id"),
            name: "boot image".to_owned(),
            android_version: AndroidVersion::new(13).expect("version"),
            arch: CpuArchitecture::X86_64,
            format: ImageFormat::Raw,
            source: "user".to_owned(),
            files: files
                .iter()
                .map(|role| ImageFile {
                    path: PathBuf::from(format!("{}.img", role)),
                    size: 4,
                    sha256: "0".repeat(64),
                    role: *role,
                })
                .collect(),
            total_size: (files.len() as u64) * 4,
        }
    }

    #[test]
    fn required_boot_roles_are_kernel_ramdisk_system_data() {
        assert_eq!(
            ImageMetadata::required_boot_roles(),
            &[
                ImageFileRole::Kernel,
                ImageFileRole::Ramdisk,
                ImageFileRole::System,
                ImageFileRole::Data,
            ]
        );
    }

    #[test]
    fn image_with_all_boot_roles_passes() {
        let image = boot_image(&[
            ImageFileRole::Kernel,
            ImageFileRole::Ramdisk,
            ImageFileRole::System,
            ImageFileRole::Data,
        ]);
        assert!(image.has_required_boot_roles());
        assert!(image.validate_boot_layout().is_ok());
        assert!(image.missing_boot_roles().is_empty());
        assert!(image.file_for_role(ImageFileRole::Kernel).is_some());
    }

    #[test]
    fn image_missing_boot_role_is_reported() {
        let image = boot_image(&[
            ImageFileRole::Kernel,
            ImageFileRole::System,
            ImageFileRole::Data,
        ]);
        assert!(!image.has_required_boot_roles());
        assert_eq!(image.missing_boot_roles(), vec![ImageFileRole::Ramdisk]);
        match image.validate_boot_layout() {
            Err(AndroidError::MissingBootFile { role }) => {
                assert_eq!(role, ImageFileRole::Ramdisk);
            }
            other => panic!("unexpected result: {other:?}"),
        }
    }

    #[test]
    fn image_file_role_display_and_required_flag() {
        assert_eq!(ImageFileRole::Kernel.to_string(), "kernel");
        assert!(ImageFileRole::Kernel.is_required_for_boot());
        assert!(!ImageFileRole::Vendor.is_required_for_boot());
        assert!(!ImageFileRole::Other.is_required_for_boot());
    }

    #[test]
    fn required_boot_flag_matches_required_roles_for_all_roles() {
        for role in [
            ImageFileRole::Kernel,
            ImageFileRole::Ramdisk,
            ImageFileRole::System,
            ImageFileRole::Vendor,
            ImageFileRole::Data,
            ImageFileRole::Other,
        ] {
            assert_eq!(
                role.is_required_for_boot(),
                ImageMetadata::required_boot_roles().contains(&role)
            );
        }
        assert_eq!(
            ImageFileRole::REQUIRED_BOOT_ROLES,
            ImageMetadata::required_boot_roles()
        );
    }
}
