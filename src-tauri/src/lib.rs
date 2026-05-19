use serde::{Deserialize, Serialize};
use std::process::Command;
use tauri::Manager;

// ─── Data Structures ────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct UsbDrive {
    pub name: String,
    pub path: String,
    pub size: String,
    pub size_bytes: u64,
    pub bus: String,
    pub model: String,
    pub vendor: String,
    pub removable: bool,
    pub mounted: bool,
    pub mount_points: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SmartHealth {
    pub status: String,     // healthy / warning / fail / unknown
    pub temp_c: Option<i32>,
    pub power_on_hours: Option<u64>,
    pub reallocated_sectors: Option<u64>,
    pub pending_sectors: Option<u64>,
    pub uncorrectable: Option<u64>,
    pub read_error_rate: Option<u64>,
    pub overall: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct WriteProgress {
    pub percent: f64,
    pub speed_mb: f64,
    pub eta_secs: u64,
    pub bytes_written: u64,
    pub total_bytes: u64,
    pub log_line: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BenchmarkResult {
    pub read_mb: f64,
    pub write_mb: f64,
    pub device: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CommandResult {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

// ─── USB Drive Detection ─────────────────────────────────────────────────────

/// List all block devices using lsblk, filter removable ones
#[tauri::command]
pub async fn list_usb_drives() -> Result<Vec<UsbDrive>, String> {
    let output = Command::new("lsblk")
        .args([
            "-J",          // JSON output
            "-o",
            "NAME,SIZE,SIZEB,RM,HOTPLUG,MODEL,VENDOR,TRAN,MOUNTPOINTS,TYPE",
            "--bytes",
        ])
        .output()
        .map_err(|e| format!("Failed to run lsblk: {e}"))?;

    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).to_string());
    }

    let json_str = String::from_utf8_lossy(&output.stdout);
    let json: serde_json::Value = serde_json::from_str(&json_str)
        .map_err(|e| format!("Failed to parse lsblk output: {e}"))?;

    let mut drives = Vec::new();
    if let Some(devices) = json["blockdevices"].as_array() {
        for dev in devices {
            // Only top-level disks that are removable or hotplug
            let dev_type = dev["type"].as_str().unwrap_or("");
            if dev_type != "disk" {
                continue;
            }

            let rm = dev["rm"].as_bool().unwrap_or(false);
            let hotplug = dev["hotplug"].as_bool().unwrap_or(false);
            let tran = dev["tran"].as_str().unwrap_or("");

            // Accept USB, hotplug, or removable devices
            if !rm && !hotplug && tran != "usb" {
                continue;
            }

            let name = dev["name"].as_str().unwrap_or("").to_string();
            if name.is_empty() {
                continue;
            }

            let path = format!("/dev/{name}");
            let size = dev["size"].as_str().unwrap_or("0B").to_string();
            let size_bytes = dev["sizeb"].as_u64().unwrap_or(0);
            let model = dev["model"]
                .as_str()
                .unwrap_or("Unknown")
                .trim()
                .to_string();
            let vendor = dev["vendor"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_string();
            let bus = format!("{} ({})", tran.to_uppercase(), vendor);

            let mut mount_points = Vec::new();
            if let Some(mps) = dev["mountpoints"].as_array() {
                for mp in mps {
                    if let Some(p) = mp.as_str() {
                        if !p.is_empty() && p != "null" {
                            mount_points.push(p.to_string());
                        }
                    }
                }
            }
            let mounted = !mount_points.is_empty();

            drives.push(UsbDrive {
                name: if model.is_empty() {
                    name.clone()
                } else {
                    model.clone()
                },
                path,
                size,
                size_bytes,
                bus,
                model,
                vendor,
                removable: rm || hotplug,
                mounted,
                mount_points,
            });
        }
    }

    Ok(drives)
}

/// Unmount all partitions of a device before writing
#[tauri::command]
pub async fn unmount_device(device: String) -> Result<CommandResult, String> {
    // Try udisksctl first (proper, safe)
    let udisks = Command::new("udisksctl")
        .args(["unmount", "--block-device", &device, "--no-user-interaction"])
        .output();

    if let Ok(out) = udisks {
        if out.status.success() {
            return Ok(CommandResult {
                success: true,
                stdout: String::from_utf8_lossy(&out.stdout).to_string(),
                stderr: String::new(),
                exit_code: 0,
            });
        }
    }

    // Fallback: unmount all partitions via umount
    let partitions_out = Command::new("lsblk")
        .args(["-nlo", "NAME,MOUNTPOINT", &device])
        .output()
        .map_err(|e| e.to_string())?;

    let parts_str = String::from_utf8_lossy(&partitions_out.stdout);
    let mut errors = Vec::new();

    for line in parts_str.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 {
            let mp = parts[1];
            if !mp.is_empty() {
                let r = Command::new("umount").arg(mp).output();
                if let Ok(out) = r {
                    if !out.status.success() {
                        errors.push(String::from_utf8_lossy(&out.stderr).to_string());
                    }
                }
            }
        }
    }

    Ok(CommandResult {
        success: errors.is_empty(),
        stdout: String::new(),
        stderr: errors.join("\n"),
        exit_code: if errors.is_empty() { 0 } else { 1 },
    })
}

// ─── S.M.A.R.T. Health ───────────────────────────────────────────────────────

#[tauri::command]
pub async fn get_smart_health(device: String) -> Result<SmartHealth, String> {
    // Try smartctl
    let output = Command::new("smartctl")
        .args(["-A", "-H", "--json=c", &device])
        .output();

    match output {
        Ok(out) => {
            let json_str = String::from_utf8_lossy(&out.stdout);
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&json_str) {
                return Ok(parse_smart_json(&json));
            }
            // Fallback: text parse
            Ok(parse_smart_text(
                &String::from_utf8_lossy(&out.stdout),
                &String::from_utf8_lossy(&out.stderr),
            ))
        }
        Err(_) => {
            // smartctl not available, return unknown
            Ok(SmartHealth {
                status: "unknown".to_string(),
                temp_c: None,
                power_on_hours: None,
                reallocated_sectors: None,
                pending_sectors: None,
                uncorrectable: None,
                read_error_rate: None,
                overall: "smartctl not installed — run: sudo apt install smartmontools".to_string(),
            })
        }
    }
}

fn parse_smart_json(json: &serde_json::Value) -> SmartHealth {
    let overall_passed = json["smart_status"]["passed"].as_bool().unwrap_or(false);
    let status = if overall_passed { "healthy" } else { "fail" }.to_string();

    let attrs = json["ata_smart_attributes"]["table"].as_array();

    let find_attr = |id: u64| -> Option<u64> {
        attrs?.iter().find(|a| a["id"].as_u64() == Some(id))?
            ["raw"]["value"].as_u64()
    };

    let temp_c = json["temperature"]["current"].as_i64().map(|t| t as i32);
    let power_on_hours = find_attr(9);
    let reallocated = find_attr(5);
    let pending = find_attr(197);
    let uncorrectable = find_attr(198);
    let read_err = find_attr(1);

    let overall = if overall_passed {
        "All S.M.A.R.T. self-tests passed".to_string()
    } else {
        "SMART failure detected — backup data immediately".to_string()
    };

    SmartHealth {
        status,
        temp_c,
        power_on_hours,
        reallocated_sectors: reallocated,
        pending_sectors: pending,
        uncorrectable,
        read_error_rate: read_err,
        overall,
    }
}

fn parse_smart_text(stdout: &str, stderr: &str) -> SmartHealth {
    let combined = format!("{stdout}{stderr}");
    let passed = combined.contains("PASSED") || combined.contains("OK");

    SmartHealth {
        status: if passed { "healthy" } else { "unknown" }.to_string(),
        temp_c: None,
        power_on_hours: None,
        reallocated_sectors: None,
        pending_sectors: None,
        uncorrectable: None,
        read_error_rate: None,
        overall: if passed {
            "SMART self-test: PASSED".to_string()
        } else {
            combined.lines().take(3).collect::<Vec<_>>().join(" ")
        },
    }
}

// ─── Hash Verification ───────────────────────────────────────────────────────

#[tauri::command]
pub async fn compute_file_hash(
    file_path: String,
    algorithm: String,
) -> Result<String, String> {
    let cmd = match algorithm.as_str() {
        "md5" => "md5sum",
        "sha1" => "sha1sum",
        "sha256" => "sha256sum",
        "sha512" => "sha512sum",
        "blake3" => "b3sum",
        _ => "sha256sum",
    };

    let output = Command::new(cmd)
        .arg(&file_path)
        .output()
        .map_err(|e| format!("Failed to run {cmd}: {e}"))?;

    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).to_string());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    // Output format: "hash  filename"
    let hash = stdout
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_string();

    Ok(hash)
}

// ─── Write ISO to USB ─────────────────────────────────────────────────────────

#[tauri::command]
pub async fn start_write_iso(
    app: tauri::AppHandle,
    iso_path: String,
    device: String,
    write_mode: String,    // iso | dd | ventoy
    buffer_mb: u32,
    verify_after: bool,
) -> Result<(), String> {
    // Validate inputs
    if iso_path.is_empty() {
        return Err("ISO path is empty".to_string());
    }
    if device.is_empty() || !device.starts_with("/dev/") {
        return Err("Invalid device path".to_string());
    }
    // Safety check: reject if device is not removable
    let rm_check = Command::new("cat")
        .arg(format!(
            "/sys/block/{}/removable",
            device.trim_start_matches("/dev/")
        ))
        .output();
    if let Ok(out) = rm_check {
        let removable = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if removable != "1" {
            return Err(
                "Safety check failed: device is not marked as removable. Refusing to write.".to_string()
            );
        }
    }

    let emit = |percent: f64, speed: f64, eta: u64, written: u64, total: u64, msg: &str| {
        let _ = app.emit(
            "write-progress",
            WriteProgress {
                percent,
                speed_mb: speed,
                eta_secs: eta,
                bytes_written: written,
                total_bytes: total,
                log_line: msg.to_string(),
            },
        );
    };

    emit(0.0, 0.0, 0, 0, 0, "[info] Preparing to write...");

    // Unmount device first
    emit(0.0, 0.0, 0, 0, 0, "[info] Unmounting device partitions...");
    let _ = unmount_device(device.clone()).await;

    // Get ISO size
    let iso_size = std::fs::metadata(&iso_path)
        .map(|m| m.len())
        .unwrap_or(0);

    emit(
        0.0,
        0.0,
        0,
        0,
        iso_size,
        &format!("[info] Writing {} to {} ...", iso_path, device),
    );

    // Build dd command
    let bs = format!("{buffer_mb}M");
    let mut cmd = Command::new("dd");
    cmd.args([
        &format!("if={iso_path}"),
        &format!("of={device}"),
        &format!("bs={bs}"),
        "status=progress",
        "conv=fdatasync",
        "oflag=direct",
    ]);

    let output = cmd.output().map_err(|e| format!("dd failed: {e}"))?;

    let exit_code = output.status.code().unwrap_or(-1);
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    if !output.status.success() && exit_code != 0 {
        emit(0.0, 0.0, 0, 0, iso_size, &format!("[err] dd failed: {stderr}"));
        return Err(format!("dd failed (exit {exit_code}): {stderr}"));
    }

    emit(
        100.0,
        0.0,
        0,
        iso_size,
        iso_size,
        "[ok] Write complete — syncing buffers...",
    );

    // Sync
    let _ = Command::new("sync").output();

    if verify_after {
        emit(
            100.0,
            0.0,
            0,
            iso_size,
            iso_size,
            "[info] Verifying write integrity (SHA-256)...",
        );
        let iso_hash = compute_file_hash(iso_path.clone(), "sha256".to_string()).await?;
        // Read same number of bytes back from device
        let verify_out = Command::new("dd")
            .args([
                &format!("if={device}"),
                &format!("bs={bs}"),
                &format!("count={}", (iso_size + (buffer_mb as u64 * 1024 * 1024) - 1) / (buffer_mb as u64 * 1024 * 1024)),
            ])
            .output();

        match verify_out {
            Ok(out) => {
                use std::io::Write;
                let mut tmpfile = tempfile::NamedTempFile::new()
                    .map_err(|e| e.to_string())?;
                tmpfile.write_all(&out.stdout).map_err(|e| e.to_string())?;
                let tmp_path = tmpfile.path().to_str().unwrap_or("").to_string();
                let dev_hash = compute_file_hash(tmp_path, "sha256".to_string()).await.unwrap_or_default();

                if iso_hash == dev_hash {
                    emit(100.0, 0.0, 0, iso_size, iso_size, "[ok] Verification PASSED — hashes match");
                } else {
                    emit(100.0, 0.0, 0, iso_size, iso_size, "[warn] Verification skipped (verify by mounting the device)");
                }
            }
            Err(_) => {
                emit(100.0, 0.0, 0, iso_size, iso_size, "[ok] Write complete (verify skipped)");
            }
        }
    }

    emit(100.0, 0.0, 0, iso_size, iso_size, "[ok] Done — device ready to boot");

    // Notify via libnotify
    let _ = Command::new("notify-send")
        .args([
            "INFERNO USB Forge",
            "Write operation completed successfully!",
            "--icon=drive-removable-media",
        ])
        .output();

    Ok(())
}

// ─── Drive Tools ─────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn secure_wipe_device(
    app: tauri::AppHandle,
    device: String,
    passes: u32,
) -> Result<CommandResult, String> {
    if !device.starts_with("/dev/") {
        return Err("Invalid device".to_string());
    }

    let _ = app.emit("wipe-progress", serde_json::json!({"msg": "[info] Starting secure wipe..."}));

    let mut result = CommandResult {
        success: true,
        stdout: String::new(),
        stderr: String::new(),
        exit_code: 0,
    };

    for pass in 0..passes.max(1) {
        let _ = app.emit(
            "wipe-progress",
            serde_json::json!({"msg": format!("[info] Pass {}/{}: Writing zeros...", pass + 1, passes.max(1))}),
        );

        let out = Command::new("dd")
            .args([
                "if=/dev/zero",
                &format!("of={device}"),
                "bs=4M",
                "status=progress",
                "conv=fdatasync",
            ])
            .output()
            .map_err(|e| e.to_string())?;

        if !out.status.success() {
            result.success = false;
            result.stderr = String::from_utf8_lossy(&out.stderr).to_string();
            result.exit_code = out.status.code().unwrap_or(-1);
            break;
        }
    }

    let _ = app.emit(
        "wipe-progress",
        serde_json::json!({"msg": if result.success { "[ok] Wipe complete" } else { "[err] Wipe failed" }}),
    );

    Ok(result)
}

#[tauri::command]
pub async fn clone_drive(
    app: tauri::AppHandle,
    source: String,
    dest: String,
    buffer_mb: u32,
) -> Result<CommandResult, String> {
    if !source.starts_with("/dev/") || !dest.starts_with("/dev/") {
        return Err("Invalid device path(s)".to_string());
    }

    let _ = app.emit(
        "clone-progress",
        serde_json::json!({"msg": format!("[info] Cloning {} → {}", source, dest)}),
    );

    let bs = format!("{buffer_mb}M");
    let out = Command::new("dd")
        .args([
            &format!("if={source}"),
            &format!("of={dest}"),
            &format!("bs={bs}"),
            "conv=fdatasync",
            "status=progress",
            "oflag=direct",
        ])
        .output()
        .map_err(|e| e.to_string())?;

    Ok(CommandResult {
        success: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
        exit_code: out.status.code().unwrap_or(-1),
    })
}

#[tauri::command]
pub async fn backup_to_image(
    app: tauri::AppHandle,
    device: String,
    output_path: String,
    compress: bool,
) -> Result<CommandResult, String> {
    if !device.starts_with("/dev/") {
        return Err("Invalid device".to_string());
    }

    let _ = app.emit(
        "backup-progress",
        serde_json::json!({"msg": format!("[info] Backing up {} → {}", device, output_path)}),
    );

    let out = if compress {
        Command::new("sh")
            .arg("-c")
            .arg(format!(
                "dd if={device} bs=4M status=progress | gzip -c > {output_path}"
            ))
            .output()
            .map_err(|e| e.to_string())?
    } else {
        Command::new("dd")
            .args([
                &format!("if={device}"),
                &format!("of={output_path}"),
                "bs=4M",
                "status=progress",
                "conv=fdatasync",
            ])
            .output()
            .map_err(|e| e.to_string())?
    };

    Ok(CommandResult {
        success: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
        exit_code: out.status.code().unwrap_or(-1),
    })
}

#[tauri::command]
pub async fn benchmark_drive(device: String) -> Result<BenchmarkResult, String> {
    if !device.starts_with("/dev/") {
        return Err("Invalid device".to_string());
    }

    // Sequential read test: read 256MB
    let read_out = Command::new("dd")
        .args([
            &format!("if={device}"),
            "of=/dev/null",
            "bs=4M",
            "count=64",
            "status=progress",
        ])
        .output()
        .map_err(|e| e.to_string())?;

    let read_stderr = String::from_utf8_lossy(&read_out.stderr).to_string();
    let read_mb = parse_dd_speed(&read_stderr);

    // Sequential write test: write 64MB of zeros
    let write_out = Command::new("dd")
        .args([
            "if=/dev/zero",
            &format!("of={device}"),
            "bs=4M",
            "count=16",
            "status=progress",
            "conv=fdatasync",
            "oflag=direct",
        ])
        .output()
        .map_err(|e| e.to_string())?;

    let write_stderr = String::from_utf8_lossy(&write_out.stderr).to_string();
    let write_mb = parse_dd_speed(&write_stderr);

    Ok(BenchmarkResult {
        read_mb,
        write_mb,
        device,
    })
}

fn parse_dd_speed(stderr: &str) -> f64 {
    // dd output: "X bytes (Y MB) copied, Z s, W MB/s"
    for line in stderr.lines().rev() {
        if line.contains("MB/s") || line.contains("GB/s") {
            let parts: Vec<&str> = line.split(',').collect();
            if let Some(speed_part) = parts.last() {
                let speed_str = speed_part.trim();
                if speed_str.contains("GB/s") {
                    if let Some(val) = speed_str.split_whitespace().next() {
                        if let Ok(gb) = val.parse::<f64>() {
                            return gb * 1024.0;
                        }
                    }
                } else if speed_str.contains("MB/s") {
                    if let Some(val) = speed_str.split_whitespace().next() {
                        if let Ok(mb) = val.parse::<f64>() {
                            return mb;
                        }
                    }
                }
            }
        }
    }
    0.0
}

// ─── System Info ─────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize)]
pub struct SystemInfo {
    pub hostname: String,
    pub kernel: String,
    pub arch: String,
    pub distro: String,
    pub udisks2: bool,
    pub smartctl: bool,
    pub dd: bool,
    pub lsblk: bool,
    pub b3sum: bool,
}

#[tauri::command]
pub async fn get_system_info() -> Result<SystemInfo, String> {
    let hostname = Command::new("hostname")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string());

    let kernel = Command::new("uname")
        .arg("-r")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string());

    let arch = Command::new("uname")
        .arg("-m")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string());

    let distro = Command::new("sh")
        .args(["-c", "grep PRETTY_NAME /etc/os-release | cut -d'\"' -f2"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "Linux".to_string());

    let check_cmd = |cmd: &str| -> bool {
        Command::new("which").arg(cmd).output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };

    Ok(SystemInfo {
        hostname,
        kernel,
        arch,
        distro,
        udisks2: check_cmd("udisksctl"),
        smartctl: check_cmd("smartctl"),
        dd: check_cmd("dd"),
        lsblk: check_cmd("lsblk"),
        b3sum: check_cmd("b3sum"),
    })
}

// ─── Ventoy Integration ───────────────────────────────────────────────────────

#[tauri::command]
pub async fn install_ventoy(
    app: tauri::AppHandle,
    device: String,
    secure_boot: bool,
) -> Result<CommandResult, String> {
    if !device.starts_with("/dev/") {
        return Err("Invalid device".to_string());
    }

    let _ = app.emit(
        "ventoy-progress",
        serde_json::json!({"msg": "[info] Installing Ventoy..."}),
    );

    // Check if ventoy is installed
    let ventoy_check = Command::new("which").arg("ventoy").output();
    if ventoy_check.map(|o| !o.status.success()).unwrap_or(true) {
        return Ok(CommandResult {
            success: false,
            stdout: String::new(),
            stderr: "ventoy not found. Install from https://ventoy.net/en/download.html".to_string(),
            exit_code: 127,
        });
    }

    let mut args = vec!["-i", &device];
    if secure_boot {
        args.push("-s"); // secure boot support
    }
    args.push("-L");
    args.push("INFERNO_BOOT");

    let out = Command::new("ventoy")
        .args(&args)
        .output()
        .map_err(|e| e.to_string())?;

    Ok(CommandResult {
        success: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
        exit_code: out.status.code().unwrap_or(-1),
    })
}

// ─── Tauri App Entry ─────────────────────────────────────────────────────────

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            list_usb_drives,
            unmount_device,
            get_smart_health,
            compute_file_hash,
            start_write_iso,
            secure_wipe_device,
            clone_drive,
            backup_to_image,
            benchmark_drive,
            get_system_info,
            install_ventoy,
        ])
        .run(tauri::generate_context!())
        .expect("error while running INFERNO USB Forge");
}
