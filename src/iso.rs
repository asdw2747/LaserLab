use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

use crate::progress::Reporter;

pub fn write_iso(output: &Path, label: &str, reporter: &Reporter) -> Result<PathBuf> {
    let iso = iso_path(output);
    let tmp = tmp_path(&iso);
    if tmp.exists() {
        std::fs::remove_file(&tmp)
            .with_context(|| format!("could not remove stale ISO temp {}", tmp.display()))?;
    }
    let label = sanitize_label(label);
    reporter.log("Writing UDF 2.50 ISO...");
    if let Err(err) = crate::udf::write_bluray_iso(output, &tmp, &label, reporter) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    finish_iso(&tmp, &iso)
}

fn iso_path(output: &Path) -> PathBuf {
    let name = output
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("disc");
    output.with_file_name(format!("{name}.iso"))
}

fn tmp_path(iso: &Path) -> PathBuf {
    let name = iso
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("disc.iso");
    iso.with_file_name(format!(".{name}.tmp"))
}

fn finish_iso(tmp: &Path, iso: &Path) -> Result<PathBuf> {
    finish_iso_with(tmp, iso, &mut |from, to| std::fs::rename(from, to))
}

fn backup_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("disc.iso");
    path.with_file_name(format!("{name}.bak"))
}

fn remove_path_if_exists(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() {
        std::fs::remove_dir_all(path)?;
    } else {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

fn finish_iso_with(
    tmp: &Path,
    iso: &Path,
    rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<PathBuf> {
    let backup = backup_path(iso);
    remove_path_if_exists(&backup)
        .with_context(|| format!("could not remove stale ISO backup {}", backup.display()))?;
    let had_iso = iso.exists();
    if had_iso {
        rename(iso, &backup)
            .with_context(|| format!("could not back up old ISO {}", iso.display()))?;
    }
    if let Err(err) = rename(tmp, iso) {
        if had_iso {
            let _ = rename(&backup, iso);
        }
        let _ = std::fs::remove_file(tmp);
        return Err(err).with_context(|| format!("could not install ISO {}", iso.display()));
    }
    if had_iso {
        let _ = std::fs::remove_file(&backup);
    }
    Ok(iso.to_path_buf())
}

fn sanitize_label(label: &str) -> String {
    let mut out: String = label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect::<String>()
        .to_uppercase();
    if out.is_empty() {
        out = "BLURAY".to_string();
    }
    out.truncate(32);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_is_sanitized() {
        assert_eq!(sanitize_label("My Blu-ray!"), "MYBLURAY");
        assert_eq!(sanitize_label(""), "BLURAY");
    }

    #[test]
    fn failed_iso_install_restores_previous_iso_and_removes_temp() {
        let dir = tempfile::tempdir().unwrap();
        let iso = dir.path().join("disc.iso");
        let tmp = dir.path().join(".disc.iso.tmp");
        let backup = dir.path().join("disc.iso.bak");
        std::fs::write(&iso, b"old iso").unwrap();
        std::fs::write(&tmp, b"new iso").unwrap();
        let mut calls = 0usize;
        let result = finish_iso_with(&tmp, &iso, &mut |from, to| {
            calls += 1;
            if calls == 2 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "simulated locked ISO",
                ));
            }
            std::fs::rename(from, to)
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(&iso).unwrap(), b"old iso");
        assert!(!tmp.exists());
        assert!(!backup.exists());
    }

    #[test]
    fn successful_iso_install_replaces_old_iso_and_cleans_backup() {
        let dir = tempfile::tempdir().unwrap();
        let iso = dir.path().join("disc.iso");
        let tmp = dir.path().join(".disc.iso.tmp");
        let backup = dir.path().join("disc.iso.bak");
        std::fs::write(&iso, b"old iso").unwrap();
        std::fs::write(&tmp, b"new iso").unwrap();
        finish_iso(&tmp, &iso).unwrap();
        assert_eq!(std::fs::read(&iso).unwrap(), b"new iso");
        assert!(!tmp.exists());
        assert!(!backup.exists());
    }
}
