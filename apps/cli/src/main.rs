//! Command-line interface for RustDroid.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow};

use clap::{Parser, Subcommand, ValueEnum};
use rustdroid_android::{ImageCatalog, ImageId, import_image, import_image_archive};
use rustdroid_cli::boot_config::{BootConfigOptions, build_qemu_backend_config};
use rustdroid_core::{
    CpuArchitecture, DiagnosticSnapshot, HostPlatform, LogLevel, LoggingSettings, VmId, VmState,
    init_logging,
};
use rustdroid_device::{DeviceCatalog, DeviceProfile};
use rustdroid_hypervisor::CompatibilityReport;
use rustdroid_qemu::{DisplayMode, QemuBackend};
use rustdroid_storage::{ManagedImagePaths, StorageRoot, remove_dir_all_if_exists};
use rustdroid_vm::{
    VmController, VmLaunch,
    boot::{BootDetectionConfig, BootOutcome, ConsoleLogChannel, detect_boot},
};
use std::time::Duration;

/// Default maximum total image size: 16 GiB.
const DEFAULT_MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024 * 1024;

/// Exit code for a successful command or an available host.
const EXIT_OK: u8 = 0;
/// Exit code for a completed probe that found the backend unavailable, or for
/// a boot that did not complete.
const EXIT_UNAVAILABLE: u8 = 1;
/// Exit code for a boot that did not complete.
const EXIT_BOOT_FAILED: u8 = 1;
/// Exit code for invalid usage or an internal error.
const EXIT_ERROR: u8 = 2;

#[derive(Debug, Parser)]
#[command(
    name = "rustdroid",
    version,
    about = "RustDroid command-line interface",
    long_about = None
)]
struct Cli {
    /// Maximum log level: trace, debug, info, warn, or error.
    #[arg(long, global = true, value_name = "LEVEL", default_value = "info")]
    log_level: LogLevel,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print host, build, and expected virtualization backend diagnostics.
    Diagnostics {
        /// Print one JSON object instead of human-readable text.
        #[arg(long)]
        json: bool,
    },
    /// Check whether this host can run an accelerated virtual machine.
    Doctor {
        /// Print one JSON object instead of human-readable text.
        #[arg(long)]
        json: bool,
    },
    /// Import and inspect Android images.
    Images {
        #[command(subcommand)]
        command: ImagesCommand,
    },
    /// Inspect device profiles.
    Devices {
        #[command(subcommand)]
        command: DevicesCommand,
    },
    /// Boot one imported image under QEMU (M5).
    Boot {
        #[command(flatten)]
        command: BootCommand,
    },
}

#[derive(Debug, Subcommand)]
enum ImagesCommand {
    /// List imported images in a storage root.
    List {
        /// Managed storage root directory.
        #[arg(long, value_name = "DIR")]
        store: PathBuf,
        /// Print images as a JSON array.
        #[arg(long)]
        json: bool,
    },
    /// Import an image from a directory or zip archive.
    Import {
        /// Image directory or .zip archive.
        source: PathBuf,
        /// Stable image identifier.
        #[arg(long)]
        id: String,
        /// Managed storage root directory.
        #[arg(long, value_name = "DIR")]
        store: PathBuf,
        /// Maximum allowed total image size in bytes.
        #[arg(long, default_value_t = DEFAULT_MAX_IMAGE_BYTES)]
        max_bytes: u64,
        /// Optional device profile to check the image architecture against.
        #[arg(long)]
        device: Option<String>,
        /// Print the imported metadata as JSON.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum DevicesCommand {
    /// List built-in device profiles.
    List {
        /// Only show profiles for this guest architecture.
        #[arg(long, value_enum)]
        arch: Option<ArchArg>,
        /// Print profiles as a JSON array.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ArchArg {
    #[value(name = "x86_64")]
    X86_64,
    #[value(name = "aarch64")]
    Aarch64,
}

#[derive(Debug, clap::Args)]
struct BootCommand {
    /// Managed storage root directory.
    #[arg(long, value_name = "DIR")]
    store: PathBuf,
    /// Imported image identifier.
    #[arg(long)]
    image: String,
    /// Device profile name.
    #[arg(long)]
    device: String,
    /// VNC TCP port on loopback for inspection, 5900 through 5999. Omit for
    /// headless.
    #[arg(long)]
    vnc_port: Option<u16>,
    /// Boot detection timeout in seconds.
    #[arg(long, default_value_t = 300)]
    boot_timeout: u64,
}

impl From<ArchArg> for CpuArchitecture {
    fn from(value: ArchArg) -> Self {
        match value {
            ArchArg::X86_64 => Self::X86_64,
            ArchArg::Aarch64 => Self::Aarch64,
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::from(EXIT_ERROR)
        }
    }
}

fn run(cli: &Cli) -> Result<ExitCode> {
    let logging = LoggingSettings {
        level: cli.log_level,
        ..LoggingSettings::default()
    };
    let _logging_guard = init_logging(&logging).context("failed to initialize logging")?;

    match &cli.command {
        Command::Diagnostics { json } => {
            let snapshot =
                DiagnosticSnapshot::collect().context("failed to collect host diagnostics")?;
            if *json {
                let output = serde_json::to_string_pretty(&snapshot)
                    .context("failed to encode diagnostics as JSON")?;
                println!("{output}");
            } else {
                println!("{}", snapshot.render_text());
            }
            Ok(ExitCode::from(EXIT_OK))
        }
        Command::Doctor { json } => {
            let report = CompatibilityReport::assess_host()
                .context("failed to probe host virtualization capability")?;
            if *json {
                let output = serde_json::to_string_pretty(&report)
                    .context("failed to encode compatibility report as JSON")?;
                println!("{output}");
            } else {
                println!("{}", report.render_text());
            }
            Ok(ExitCode::from(exit_code_for(&report)))
        }
        Command::Images { command } => match command {
            ImagesCommand::List { store, json } => {
                run_images_list(store, *json)?;
                Ok(ExitCode::from(EXIT_OK))
            }
            ImagesCommand::Import {
                source,
                id,
                store,
                max_bytes,
                device,
                json,
            } => {
                run_images_import(source, id, store, *max_bytes, device.as_deref(), *json)?;
                Ok(ExitCode::from(EXIT_OK))
            }
        },
        Command::Devices { command } => match command {
            DevicesCommand::List { arch, json } => {
                let catalog = device_catalog();
                let profiles: Vec<&DeviceProfile> = match arch {
                    Some(arch) => catalog.compatible_with((*arch).into()),
                    None => catalog.all(),
                };
                if *json {
                    let output = serde_json::to_string_pretty(&profiles)
                        .context("failed to encode device profiles as JSON")?;
                    println!("{output}");
                } else {
                    for profile in profiles {
                        println!(
                            "{}: arch={} vcpus={} memory_mb={} display={}x{}@{} touchscreen={}",
                            profile.name,
                            profile.guest_arch,
                            profile.vcpu_count,
                            profile.memory_mb,
                            profile.display.width,
                            profile.display.height,
                            profile.display.dpi,
                            profile.touchscreen
                        );
                    }
                }
                Ok(ExitCode::from(EXIT_OK))
            }
        },
        Command::Boot { command } => {
            let outcome = run_boot(command)?;
            Ok(ExitCode::from(boot_outcome_exit_code(&outcome)))
        }
    }
}

fn device_catalog() -> DeviceCatalog {
    let mut catalog = DeviceCatalog::new();
    for arch in [CpuArchitecture::X86_64, CpuArchitecture::Aarch64] {
        catalog
            .add(DeviceProfile::generic(arch))
            .expect("generic device profiles have unique names");
    }
    catalog
}

fn run_images_import(
    source: &Path,
    id: &str,
    store: &Path,
    max_bytes: u64,
    device: Option<&str>,
    json: bool,
) -> Result<()> {
    let root = StorageRoot::new(store).context("invalid storage root")?;
    root.create().context("failed to create storage root")?;
    let image_id = ImageId::new(id)?;
    let profile = match device {
        Some(name) => Some(
            device_catalog()
                .get(name)
                .ok_or_else(|| anyhow!("unknown device profile: {name}"))?
                .clone(),
        ),
        None => None,
    };

    let mut catalog = ImageCatalog::load(&root).context("failed to load image catalog")?;
    let metadata = if source.is_dir() {
        import_image(source, &root, image_id.clone(), max_bytes, &mut catalog)?
    } else {
        import_image_archive(source, &root, image_id.clone(), max_bytes, &mut catalog)?
    };

    let host = HostPlatform::current()?;
    let validation = (|| -> Result<()> {
        metadata.require_compatible_host(host.arch)?;
        if let Some(profile) = &profile {
            profile.require_compatible_arch(metadata.arch)?;
        }
        Ok(())
    })();
    if let Err(error) = validation {
        if let Ok(paths) = ManagedImagePaths::for_image(&root, image_id.as_str()) {
            let _ = remove_dir_all_if_exists(&paths.image_dir);
        }
        return Err(error);
    }

    if let Err(error) = catalog.save(&root) {
        if let Ok(paths) = ManagedImagePaths::for_image(&root, image_id.as_str()) {
            let _ = remove_dir_all_if_exists(&paths.image_dir);
        }
        return Err(error.into());
    }

    if json {
        let output =
            serde_json::to_string_pretty(&metadata).context("failed to encode metadata as JSON")?;
        println!("{output}");
    } else {
        println!("Imported image {}", metadata.id);
        println!("  Name: {}", metadata.name);
        println!(
            "  Android: {} (API {})",
            metadata.android_version.major(),
            metadata.api_level()
        );
        println!("  Architecture: {}", metadata.arch);
        println!("  Format: {:?}", metadata.format);
        println!("  Total size: {} bytes", metadata.total_size);
        println!("  Files: {}", metadata.files.len());
        if let Some(profile) = &profile {
            println!("  Device: {}", profile.name);
        }
    }
    Ok(())
}

fn run_images_list(store: &Path, json: bool) -> Result<()> {
    let root = StorageRoot::new(store).context("invalid storage root")?;
    let catalog = ImageCatalog::load(&root).context("failed to load image catalog")?;
    let images = catalog.all();
    if json {
        let output =
            serde_json::to_string_pretty(&images).context("failed to encode images as JSON")?;
        println!("{output}");
    } else {
        for image in images {
            println!(
                "{}: name={} android={} (API {}) arch={} format={:?} size={} bytes files={}",
                image.id,
                image.name,
                image.android_version.major(),
                image.api_level(),
                image.arch,
                image.format,
                image.total_size,
                image.files.len()
            );
        }
    }
    Ok(())
}

fn run_boot(command: &BootCommand) -> Result<BootOutcome> {
    let root = StorageRoot::new(&command.store).context("invalid storage root")?;
    root.create().context("failed to create storage root")?;
    let catalog = ImageCatalog::load(&root).context("failed to load image catalog")?;
    let image_id = ImageId::new(&command.image).context("invalid image id")?;
    let metadata = catalog
        .get(&image_id)
        .ok_or_else(|| anyhow!("image not found: {}", command.image))?
        .clone();
    let profile = device_catalog()
        .get(&command.device)
        .ok_or_else(|| anyhow!("unknown device profile: {}", command.device))?
        .clone();

    let compatibility = CompatibilityReport::assess_host().context("failed to assess host")?;
    if !compatibility.is_available() {
        return Err(anyhow!(
            "virtualization capability is not available: {}",
            compatibility.capability.detail
        ));
    }

    let vm_id = VmId::new("boot-vm").context("invalid vm id")?;
    let console_log = root
        .path()
        .join("data")
        .join(image_id.as_str())
        .join(vm_id.as_str())
        .join("console.log");
    let options = BootConfigOptions {
        display: match command.vnc_port {
            Some(port) => DisplayMode::Vnc { port },
            None => DisplayMode::None,
        },
        console_log: Some(console_log),
        ..BootConfigOptions::default()
    };
    let config = build_qemu_backend_config(&metadata, &root, &profile, &vm_id, &options)
        .map_err(|error| anyhow!("{}", error))?;
    let serial_log = config.serial_log.clone();
    if let Some(path) = &serial_log {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(anyhow!(
                    "failed to remove stale console log {}: {}",
                    path.display(),
                    error
                ));
            }
        }
    }

    let runtime = tokio::runtime::Runtime::new().context("failed to create async runtime")?;
    runtime.block_on(async {
        let controller = VmController::new(vm_id.clone(), Box::new(QemuBackend::new(config)));
        let launch = VmLaunch {
            guest_arch: metadata.arch,
            compatibility: compatibility.clone(),
        };
        let snapshot = controller
            .start(launch)
            .await
            .map_err(|error| anyhow!("VM start failed: {}", error))?;
        println!("VM state: {:?}", snapshot.state);

        let boot_config = BootDetectionConfig {
            timeout: Duration::from_secs(command.boot_timeout),
            ..Default::default()
        };
        let serial_log =
            serial_log.ok_or_else(|| anyhow!("serial console log is not configured"))?;
        let mut channel = ConsoleLogChannel::new(serial_log.clone());
        let detection = detect_boot(&mut channel, &boot_config);
        tokio::pin!(detection);
        let mut vm_exited = false;
        let outcome = loop {
            tokio::select! {
                result = &mut detection => match result {
                    Ok(outcome) => break outcome,
                    Err(error) => {
                        let stop_note = stop_vm(&controller).await;
                        return Err(anyhow!("boot detection error: {error}{stop_note}"));
                    }
                },
                _ = tokio::time::sleep(Duration::from_secs(1)) => {
                    if let Ok(snapshot) = controller.status().await {
                        if matches!(snapshot.state, VmState::Failed | VmState::Stopped) {
                            vm_exited = true;
                            let tail = std::fs::read_to_string(&serial_log).unwrap_or_default();
                            let detail = snapshot
                                .detail
                                .unwrap_or_else(|| "no backend detail".to_owned());
                            break BootOutcome::Failed {
                                reason: format!(
                                    "VM exited before boot completed (state {:?}, exit code {:?}): {detail}",
                                    snapshot.state, snapshot.exit_code
                                ),
                                last_property: None,
                                last_value: None,
                                console_tail: tail,
                            };
                        }
                    }
                }
            }
        };
        println!("Boot outcome: {:?}", outcome);

        if vm_exited {
            return Ok(outcome);
        }
        match controller.stop().await {
            Ok(_) => Ok(outcome),
            Err(error) => {
                if matches!(outcome, BootOutcome::Failed { .. }) {
                    Err(anyhow!(
                        "boot failed ({outcome:?}) and VM stop failed: {error}"
                    ))
                } else {
                    Err(anyhow!("VM stop failed: {error}"))
                }
            }
        }
    })
}

async fn stop_vm(controller: &VmController) -> String {
    match controller.stop().await {
        Ok(_) => String::new(),
        Err(error) => {
            eprintln!("warning: failed to stop VM: {error}");
            format!("; additionally failed to stop VM: {error}")
        }
    }
}

fn boot_outcome_exit_code(outcome: &BootOutcome) -> u8 {
    match outcome {
        BootOutcome::Completed { .. } | BootOutcome::Skipped => EXIT_OK,
        BootOutcome::Failed { .. } => EXIT_BOOT_FAILED,
    }
}

fn exit_code_for(report: &CompatibilityReport) -> u8 {
    if report.is_available() {
        EXIT_OK
    } else {
        EXIT_UNAVAILABLE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustdroid_core::HostPlatform;
    use rustdroid_platform::{ProbeOutcome, ProbeState};

    fn report(state: ProbeState) -> CompatibilityReport {
        let host = HostPlatform::current().expect("test host should be supported");
        CompatibilityReport::from_probe(
            host,
            ProbeOutcome {
                state,
                detail: "test probe".to_owned(),
                evidence: vec!["test evidence".to_owned()],
                checks: Vec::new(),
            },
        )
    }

    #[test]
    fn boot_outcome_exit_code_is_zero_only_for_completed_or_skipped() {
        assert_eq!(
            boot_outcome_exit_code(&BootOutcome::Completed {
                property: "console".to_owned(),
                value: "VIRTUAL_DEVICE_BOOT_COMPLETED".to_owned(),
            }),
            EXIT_OK
        );
        assert_eq!(boot_outcome_exit_code(&BootOutcome::Skipped), EXIT_OK);
        assert_eq!(
            boot_outcome_exit_code(&BootOutcome::Failed {
                reason: "test".to_owned(),
                last_property: None,
                last_value: None,
                console_tail: String::new(),
            }),
            EXIT_BOOT_FAILED
        );
        assert_ne!(EXIT_BOOT_FAILED, EXIT_OK);
    }

    #[test]
    fn exit_code_is_zero_only_for_an_available_backend() {
        assert_eq!(exit_code_for(&report(ProbeState::Available)), EXIT_OK);
        for state in [
            ProbeState::Unavailable,
            ProbeState::DisabledInFirmware,
            ProbeState::FeatureNotInstalled,
            ProbeState::PermissionDenied,
            ProbeState::Unsupported,
            ProbeState::Unknown,
        ] {
            assert_eq!(
                exit_code_for(&report(state)),
                EXIT_UNAVAILABLE,
                "state: {state:?}"
            );
        }
    }
}
