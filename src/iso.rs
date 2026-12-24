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
    if iso.exists() {
        std::fs::remove_file(iso)
            .with_context(|| format!("could not replace old ISO {}", iso.display()))?;
    }
    std::fs::rename(tmp, iso)
        .with_context(|| format!("could not install ISO {}", iso.display()))?;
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
}
