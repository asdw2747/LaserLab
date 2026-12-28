//! Native UDF 2.50 writer for Blu-ray (BDMV) images.
//!
//! The layout is the minimal metadata-partition layout Blu-ray requires:
//! sector 256 anchor, partition starting at sector 257, metadata file at
//! partition block 32 mirrored after the file data, and an anchor at the last
//! sector of the image.

use anyhow::{Context, Result, bail};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::progress::Reporter;

const SECTOR: usize = 2048;
const UDF_REVISION: u16 = 0x0250;
const DESCRIPTOR_VERSION: u16 = 3;
const VRS_SECTOR: usize = 16;
const MAIN_VDS_SECTOR: usize = 32;
const RESERVE_VDS_SECTOR: usize = 48;
const VDS_SECTORS: usize = 16;
const LVIS_SECTOR: usize = 64;
const LVIS_SECTORS: usize = 2;
const ANCHOR_SECTOR: usize = 256;
const PARTITION_START: u32 = 257;
const META_UNIT: u32 = 32;
const META_START: u32 = 32;
const PHYSICAL: u16 = 0;
const METADATA: u16 = 1;
const BLOCK_SECTORS: u32 = 32;
const MAX_EXTENT: u64 = 0x3FFF_0000;
const FIRST_UNIQUE_ID: u32 = 16;

const TAG_PRIMARY_VOLUME: u16 = 1;
const TAG_ANCHOR_POINTER: u16 = 2;
const TAG_IMPLEMENTATION_USE: u16 = 4;
const TAG_PARTITION: u16 = 5;
const TAG_LOGICAL_VOLUME: u16 = 6;
const TAG_UNALLOCATED_SPACE: u16 = 7;
const TAG_TERMINATING: u16 = 8;
const TAG_LOGICAL_VOLUME_INTEGRITY: u16 = 9;
const TAG_FILE_SET: u16 = 256;
const TAG_FILE_IDENTIFIER: u16 = 257;
const TAG_FILE_ENTRY: u16 = 261;
const TAG_EXTENDED_FILE_ENTRY: u16 = 266;

const FILE_TYPE_DIRECTORY: u8 = 4;
const FILE_TYPE_FILE: u8 = 5;
const FILE_TYPE_METADATA: u8 = 250;
const FILE_TYPE_METADATA_MIRROR: u8 = 251;
const AD_SHORT: u16 = 0;
const AD_LONG: u16 = 1;
const ICB_STRATEGY: u16 = 4;
const ICB_FLAGS: u16 = 0x0010 | 0x0020 | 0x0200;
const FID_DIRECTORY: u8 = 0x02;
const FID_PARENT: u8 = 0x08;
const PERM_FILE: u32 = 0x1000 | 0x0080 | 0x0004;
const PERM_DIRECTORY: u32 = PERM_FILE | 0x0400 | 0x0020 | 0x0001;
const UID_NONE: u32 = 0xFFFF_FFFF;
const DOMAIN_ID: &[u8] = b"*OSTA UDF Compliant";
const DOMAIN_FLAGS: u8 = 0x03;
const LV_INFO_ID: &[u8] = b"*UDF LV Info";
const IMPLEMENTATION_ID: &[u8] = b"*laserlab";
const PARTITION_CONTENTS_ID: &[u8] = b"+NSR03";
const METADATA_PARTITION_ID: &[u8] = b"*UDF Metadata Partition";
const INTEGRITY_CLOSE: u32 = 1;
const PARTITION_FLAG_ALLOCATED: u16 = 1;
const ACCESS_READ_ONLY: u32 = 1;

#[derive(Debug, Clone)]
pub struct UdfStats {
    pub path: PathBuf,
    pub sectors: u64,
    pub bytes: u64,
    pub files: usize,
    pub directories: usize,
}

struct Node {
    name: String,
    src: PathBuf,
    is_dir: bool,
    size: u64,
    parent: Option<usize>,
    children: Vec<usize>,
    fe_block: u32,
    dir_bytes: usize,
    unique_id: u32,
    block: u32,
}

struct Layout {
    dirs: Vec<usize>,
    files: Vec<usize>,
    meta_blocks: u32,
    mirror: u32,
    data_end: u32,
    partition_length: u32,
    total: u32,
    next_unique_id: u32,
}

fn sectors(n: u64) -> u32 {
    n.div_ceil(SECTOR as u64) as u32
}

fn align(n: u32, unit: u32) -> u32 {
    n.div_ceil(unit) * unit
}

fn w16(buf: &mut [u8], off: usize, v: u16) {
    buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
}
fn w32(buf: &mut [u8], off: usize, v: u32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
fn w64(buf: &mut [u8], off: usize, v: u64) {
    buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
}

fn crc_itu_t(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn tag_checksum(tag: &[u8]) -> u8 {
    (tag[..4].iter().map(|b| *b as u32).sum::<u32>()
        + tag[5..16].iter().map(|b| *b as u32).sum::<u32>()) as u8
}

fn tagged(mut buf: Vec<u8>, tag_id: u16, location: u32) -> Vec<u8> {
    let body_crc = crc_itu_t(&buf[16..]);
    let len = buf.len() - 16;
    w16(&mut buf, 0, tag_id);
    w16(&mut buf, 2, DESCRIPTOR_VERSION);
    buf[4] = 0;
    buf[5] = 0;
    w16(&mut buf, 6, 0);
    w16(&mut buf, 8, body_crc);
    w16(&mut buf, 10, len as u16);
    w32(&mut buf, 12, location);
    let checksum = tag_checksum(&buf[..16]);
    buf[4] = checksum;
    buf
}

fn cs0(text: &str) -> Vec<u8> {
    if text.chars().all(|c| (c as u32) < 256) {
        let mut out = vec![8u8];
        out.extend(text.chars().map(|c| c as u8));
        out
    } else {
        let mut out = vec![16u8];
        for unit in text.encode_utf16() {
            out.extend_from_slice(&unit.to_be_bytes());
        }
        out
    }
}

fn dstring(text: &str, size: usize) -> Vec<u8> {
    let mut out = vec![0u8; size];
    if text.is_empty() {
        return out;
    }
    let mut data = cs0(text);
    if data.len() > size - 1 {
        let step = if data[0] == 8 { 1 } else { 2 };
        let keep = 1 + ((size - 2) / step) * step;
        data.truncate(keep);
    }
    let n = data.len();
    out[..n].copy_from_slice(&data);
    out[size - 1] = n as u8;
    out
}

fn charspec() -> Vec<u8> {
    let mut out = vec![0u8; 64];
    out[0] = 1;
    let name = b"OSTA Compressed Unicode";
    out[1..1 + name.len()].copy_from_slice(name);
    out
}

fn entity_id(ident: &[u8], suffix: &[u8], flags: u8) -> Vec<u8> {
    let mut out = vec![0u8; 32];
    out[0] = flags;
    let n = ident.len().min(23);
    out[1..1 + n].copy_from_slice(&ident[..n]);
    let m = suffix.len().min(8);
    out[24..24 + m].copy_from_slice(&suffix[..m]);
    out
}

fn domain_id() -> Vec<u8> {
    let mut suffix = vec![0u8; 8];
    w16(&mut suffix, 0, UDF_REVISION);
    suffix[2] = DOMAIN_FLAGS;
    entity_id(DOMAIN_ID, &suffix, 0)
}

fn impl_id() -> Vec<u8> {
    entity_id(IMPLEMENTATION_ID, &[], 0)
}

fn now_parts() -> (u16, u8, u8, u8, u8, u8) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = (secs % 86_400) as u32;
    let hour = (rem / 3600) as u8;
    let minute = ((rem % 3600) / 60) as u8;
    let second = (rem % 60) as u8;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as u16, m as u8, d as u8, hour, minute, second)
}

fn udf_timestamp() -> [u8; 12] {
    let (year, month, day, hour, minute, second) = now_parts();
    let mut out = [0u8; 12];
    out[0..2].copy_from_slice(&0x1000u16.to_le_bytes());
    out[2..4].copy_from_slice(&year.to_le_bytes());
    out[4] = month;
    out[5] = day;
    out[6] = hour;
    out[7] = minute;
    out[8] = second;
    out
}

fn unix_seconds() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0)
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn volume_recognition(ident: &[u8; 5]) -> Vec<u8> {
    let mut buf = vec![0u8; SECTOR];
    buf[1..6].copy_from_slice(ident);
    buf[6] = 1;
    buf
}

fn anchor_pointer(location: u32) -> Vec<u8> {
    let mut buf = vec![0u8; 512];
    w32(&mut buf, 16, (VDS_SECTORS * SECTOR) as u32);
    w32(&mut buf, 20, MAIN_VDS_SECTOR as u32);
    w32(&mut buf, 24, (VDS_SECTORS * SECTOR) as u32);
    w32(&mut buf, 28, RESERVE_VDS_SECTOR as u32);
    tagged(buf, TAG_ANCHOR_POINTER, location)
}

fn primary_volume(location: u32, label: &str, volume_set: &str, date: &[u8; 12]) -> Vec<u8> {
    let mut buf = vec![0u8; 512];
    buf[24..56].copy_from_slice(&dstring(label, 32));
    w16(&mut buf, 56, 1);
    w16(&mut buf, 58, 1);
    w16(&mut buf, 60, 2);
    w16(&mut buf, 62, 2);
    w32(&mut buf, 64, 1);
    w32(&mut buf, 68, 1);
    buf[72..200].copy_from_slice(&dstring(volume_set, 128));
    buf[200..264].copy_from_slice(&charspec());
    buf[264..328].copy_from_slice(&charspec());
    buf[376..388].copy_from_slice(date);
    buf[388..420].copy_from_slice(&impl_id());
    tagged(buf, TAG_PRIMARY_VOLUME, location)
}

fn implementation_use_volume(location: u32, label: &str) -> Vec<u8> {
    let mut buf = vec![0u8; 512];
    w32(&mut buf, 16, 1);
    let suffix = UDF_REVISION.to_le_bytes();
    buf[20..52].copy_from_slice(&entity_id(LV_INFO_ID, &suffix, 0));
    buf[52..116].copy_from_slice(&charspec());
    buf[116..244].copy_from_slice(&dstring(label, 128));
    buf[352..384].copy_from_slice(&impl_id());
    tagged(buf, TAG_IMPLEMENTATION_USE, location)
}

fn partition_descriptor(location: u32, start: u32, length: u32) -> Vec<u8> {
    let mut buf = vec![0u8; 512];
    w32(&mut buf, 16, 2);
    w16(&mut buf, 20, PARTITION_FLAG_ALLOCATED);
    w16(&mut buf, 22, 0);
    buf[24..56].copy_from_slice(&entity_id(PARTITION_CONTENTS_ID, &[], 0));
    w32(&mut buf, 184, ACCESS_READ_ONLY);
    w32(&mut buf, 188, start);
    w32(&mut buf, 192, length);
    buf[196..228].copy_from_slice(&impl_id());
    tagged(buf, TAG_PARTITION, location)
}

fn metadata_partition_map(meta_block: u32, mirror_block: u32) -> Vec<u8> {
    let mut m = vec![0u8; 64];
    m[0] = 2;
    m[1] = 64;
    let suffix = UDF_REVISION.to_le_bytes();
    m[4..36].copy_from_slice(&entity_id(METADATA_PARTITION_ID, &suffix, 0));
    w16(&mut m, 36, 1);
    w16(&mut m, 38, 0);
    w32(&mut m, 40, meta_block);
    w32(&mut m, 44, mirror_block);
    w32(&mut m, 48, 0xFFFF_FFFF);
    w32(&mut m, 52, META_UNIT);
    w16(&mut m, 56, META_UNIT as u16);
    m[58] = 1;
    m
}

fn logical_volume(location: u32, label: &str, meta_block: u32, mirror_block: u32) -> Vec<u8> {
    let mut maps = vec![1u8, 6, 1, 0, 0, 0];
    maps.extend_from_slice(&metadata_partition_map(meta_block, mirror_block));
    let mut buf = vec![0u8; 440 + maps.len()];
    w32(&mut buf, 16, 3);
    buf[20..84].copy_from_slice(&charspec());
    buf[84..212].copy_from_slice(&dstring(label, 128));
    w32(&mut buf, 212, SECTOR as u32);
    buf[216..248].copy_from_slice(&domain_id());
    w32(&mut buf, 248, (2 * SECTOR) as u32);
    w32(&mut buf, 252, 0);
    w16(&mut buf, 256, METADATA);
    w32(&mut buf, 264, maps.len() as u32);
    w32(&mut buf, 268, 2);
    buf[272..304].copy_from_slice(&impl_id());
    w32(&mut buf, 432, (LVIS_SECTORS * SECTOR) as u32);
    w32(&mut buf, 436, LVIS_SECTOR as u32);
    buf[440..].copy_from_slice(&maps);
    tagged(buf, TAG_LOGICAL_VOLUME, location)
}

fn unallocated_space(location: u32) -> Vec<u8> {
    let mut buf = vec![0u8; 24];
    w32(&mut buf, 16, 4);
    w32(&mut buf, 20, 0);
    tagged(buf, TAG_UNALLOCATED_SPACE, location)
}

fn terminating(location: u32) -> Vec<u8> {
    tagged(vec![0u8; 512], TAG_TERMINATING, location)
}

fn logical_volume_integrity(
    location: u32,
    date: &[u8; 12],
    next_unique_id: u32,
    sizes: &[u32],
    files: u32,
    directories: u32,
) -> Vec<u8> {
    let n = sizes.len();
    let mut buf = vec![0u8; 80 + 8 * n + 46];
    buf[16..28].copy_from_slice(date);
    w32(&mut buf, 28, INTEGRITY_CLOSE);
    w64(&mut buf, 40, next_unique_id as u64);
    w32(&mut buf, 72, n as u32);
    w32(&mut buf, 76, 46);
    for (i, size) in sizes.iter().enumerate() {
        w32(&mut buf, 80 + 4 * i, 0);
        w32(&mut buf, 80 + 4 * n + 4 * i, *size);
    }
    let imp = 80 + 8 * n;
    buf[imp..imp + 32].copy_from_slice(&impl_id());
    w32(&mut buf, imp + 32, files);
    w32(&mut buf, imp + 36, directories);
    w16(&mut buf, imp + 40, UDF_REVISION);
    w16(&mut buf, imp + 42, UDF_REVISION);
    w16(&mut buf, imp + 44, UDF_REVISION);
    tagged(buf, TAG_LOGICAL_VOLUME_INTEGRITY, location)
}

fn file_set(label: &str, root_block: u32, date: &[u8; 12]) -> Vec<u8> {
    let mut buf = vec![0u8; 512];
    buf[16..28].copy_from_slice(date);
    w16(&mut buf, 28, 3);
    w16(&mut buf, 30, 3);
    w32(&mut buf, 32, 1);
    w32(&mut buf, 36, 1);
    w32(&mut buf, 40, 0);
    w32(&mut buf, 44, 0);
    buf[48..112].copy_from_slice(&charspec());
    buf[112..240].copy_from_slice(&dstring(label, 128));
    buf[240..304].copy_from_slice(&charspec());
    buf[304..336].copy_from_slice(&dstring(label, 32));
    w32(&mut buf, 400, SECTOR as u32);
    w32(&mut buf, 404, root_block);
    w16(&mut buf, 408, METADATA);
    buf[416..448].copy_from_slice(&domain_id());
    tagged(buf, TAG_FILE_SET, 0)
}

fn file_identifier(
    block: u32,
    name: Option<&str>,
    characteristics: u8,
    icb_block: u32,
    unique_id: u32,
) -> Vec<u8> {
    let ident = name.map(cs0).unwrap_or_default();
    let length = (38 + ident.len() + 3) & !3;
    let mut buf = vec![0u8; length];
    w16(&mut buf, 16, 1);
    buf[18] = characteristics;
    buf[19] = ident.len() as u8;
    w32(&mut buf, 20, SECTOR as u32);
    w32(&mut buf, 24, icb_block);
    w16(&mut buf, 28, METADATA);
    w16(&mut buf, 30, 0);
    w32(&mut buf, 32, unique_id);
    w16(&mut buf, 36, 0);
    buf[38..38 + ident.len()].copy_from_slice(&ident);
    tagged(buf, TAG_FILE_IDENTIFIER, block)
}

fn extents(mut size: u64, mut block: u32) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    while size > 0 {
        let chunk = size.min(MAX_EXTENT);
        out.push((chunk as u32, block));
        block = block.wrapping_add((chunk / SECTOR as u64) as u32);
        size -= chunk;
    }
    out
}

fn icb_tag(buf: &mut [u8], file_type: u8, ad_type: u16) {
    w32(buf, 16, 0);
    w16(buf, 20, ICB_STRATEGY);
    w16(buf, 22, 0);
    w16(buf, 24, 1);
    buf[26] = 0;
    buf[27] = file_type;
    w16(buf, 34, ICB_FLAGS | ad_type);
}

fn file_entry(
    block: u32,
    is_dir: bool,
    size: u64,
    data_block: u32,
    unique_id: u32,
    link_count: u16,
    date: &[u8; 12],
) -> Vec<u8> {
    let mut ads = Vec::new();
    for (n, b) in extents(size, data_block) {
        if is_dir {
            ads.extend_from_slice(&n.to_le_bytes());
            ads.extend_from_slice(&b.to_le_bytes());
        } else {
            ads.extend_from_slice(&n.to_le_bytes());
            ads.extend_from_slice(&b.to_le_bytes());
            ads.extend_from_slice(&PHYSICAL.to_le_bytes());
            ads.extend_from_slice(&[0u8; 6]);
        }
    }
    let mut buf = vec![0u8; 176 + ads.len()];
    icb_tag(
        &mut buf,
        if is_dir {
            FILE_TYPE_DIRECTORY
        } else {
            FILE_TYPE_FILE
        },
        if is_dir { AD_SHORT } else { AD_LONG },
    );
    w32(&mut buf, 36, UID_NONE);
    w32(&mut buf, 40, UID_NONE);
    w32(
        &mut buf,
        44,
        if is_dir { PERM_DIRECTORY } else { PERM_FILE },
    );
    w16(&mut buf, 48, link_count);
    buf[50] = 0;
    buf[51] = 0;
    w64(&mut buf, 56, size);
    w64(&mut buf, 64, sectors(size) as u64);
    buf[72..84].copy_from_slice(date);
    buf[84..96].copy_from_slice(date);
    buf[96..108].copy_from_slice(date);
    w32(&mut buf, 108, 1);
    buf[128..160].copy_from_slice(&impl_id());
    w64(&mut buf, 160, unique_id as u64);
    w32(&mut buf, 168, 0);
    w32(&mut buf, 172, ads.len() as u32);
    buf[176..].copy_from_slice(&ads);
    tagged(buf, TAG_FILE_ENTRY, block)
}

fn metadata_file_entry(
    block: u32,
    file_type: u8,
    start: u32,
    blocks: u32,
    date: &[u8; 12],
) -> Vec<u8> {
    let mut ads = vec![0u8; 8];
    w32(&mut ads, 0, blocks * SECTOR as u32);
    w32(&mut ads, 4, start);
    let mut buf = vec![0u8; 216 + ads.len()];
    icb_tag(&mut buf, file_type, AD_SHORT);
    w32(&mut buf, 36, UID_NONE);
    w32(&mut buf, 40, UID_NONE);
    w32(&mut buf, 44, 0);
    w16(&mut buf, 48, 1);
    buf[50] = 0;
    buf[51] = 0;
    w64(&mut buf, 56, (blocks * SECTOR as u32) as u64);
    w64(&mut buf, 64, (blocks * SECTOR as u32) as u64);
    w64(&mut buf, 72, blocks as u64);
    for off in [80usize, 92, 104, 116] {
        buf[off..off + 12].copy_from_slice(date);
    }
    w32(&mut buf, 128, 1);
    buf[168..200].copy_from_slice(&impl_id());
    w64(&mut buf, 200, 0);
    w32(&mut buf, 208, 0);
    w32(&mut buf, 212, ads.len() as u32);
    buf[216..].copy_from_slice(&ads);
    tagged(buf, TAG_EXTENDED_FILE_ENTRY, block)
}

const BLURAY_ISO_TOP_LEVEL_DIRS: &[&str] = &["BDMV", "CERTIFICATE"];

fn scan_tree(
    root: &mut Vec<Node>,
    idx: usize,
    path: &Path,
    skip: Option<&Path>,
    allowed_top_level_dirs: Option<&[&str]>,
) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(path)
        .with_context(|| format!("could not read {}", path.display()))?
        .collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let ft = entry.file_type()?;
        if idx == 0 {
            if let Some(allowed) = allowed_top_level_dirs {
                if !ft.is_dir() || !allowed.contains(&name.as_str()) {
                    continue;
                }
            }
        }
        let child_path = entry.path();
        if let (Some(skip), Ok(real)) = (skip, fs::canonicalize(&child_path)) {
            if real == skip {
                continue;
            }
        }
        if ft.is_dir() {
            let child = root.len();
            root.push(Node {
                name,
                src: child_path.clone(),
                is_dir: true,
                size: 0,
                parent: Some(idx),
                children: Vec::new(),
                fe_block: 0,
                dir_bytes: 0,
                unique_id: 0,
                block: 0,
            });
            root[idx].children.push(child);
            scan_tree(root, child, &child_path, skip, None)?;
        } else if ft.is_file() {
            let child = root.len();
            root.push(Node {
                name,
                src: child_path,
                is_dir: false,
                size: entry.metadata()?.len(),
                parent: Some(idx),
                children: Vec::new(),
                fe_block: 0,
                dir_bytes: 0,
                unique_id: 0,
                block: 0,
            });
            root[idx].children.push(child);
        }
    }
    Ok(())
}

fn walk_order(nodes: &[Node], idx: usize, out: &mut Vec<usize>) {
    out.push(idx);
    for &c in &nodes[idx].children {
        walk_order(nodes, c, out);
    }
}

fn plan(root: &mut Vec<Node>) -> Layout {
    let mut order = Vec::new();
    walk_order(root, 0, &mut order);
    let dirs: Vec<usize> = order.iter().copied().filter(|&i| root[i].is_dir).collect();
    let files: Vec<usize> = order.iter().copied().filter(|&i| !root[i].is_dir).collect();
    let mut block = 2u32;
    let mut uid = FIRST_UNIQUE_ID;
    for &d in &dirs {
        if d == 0 {
            root[d].unique_id = 0;
        } else {
            root[d].unique_id = uid;
            uid += 1;
        }
        let mut dir_bytes = file_identifier(0, None, 0, 0, 0).len();
        for &c in &root[d].children {
            dir_bytes += file_identifier(0, Some(&root[c].name), 0, 0, 0).len();
        }
        root[d].dir_bytes = dir_bytes;
        root[d].fe_block = block;
        block += 1 + sectors(dir_bytes as u64);
    }
    for &f in &files {
        root[f].unique_id = uid;
        uid += 1;
        root[f].fe_block = block;
        block += 1;
    }
    let meta_blocks = align(block, META_UNIT);
    let mut pos = META_START + meta_blocks;
    for &f in &files {
        root[f].block = if root[f].size > 0 { pos } else { 0 };
        pos += sectors(root[f].size);
    }
    let mirror = align(pos, META_UNIT);
    let total = align(PARTITION_START + mirror + meta_blocks + 1, BLOCK_SECTORS);
    Layout {
        dirs,
        files,
        meta_blocks,
        mirror,
        data_end: pos,
        partition_length: total - 1 - PARTITION_START,
        total,
        next_unique_id: uid,
    }
}

fn build_metadata(root: &[Node], layout: &Layout, label: &str, date: &[u8; 12]) -> Vec<u8> {
    let mut meta = vec![0u8; layout.meta_blocks as usize * SECTOR];
    let mut put = |block: u32, data: &[u8]| {
        let off = block as usize * SECTOR;
        meta[off..off + data.len()].copy_from_slice(data);
    };
    put(0, &file_set(label, root[0].fe_block, date));
    put(1, &terminating(1));
    for &d in &layout.dirs {
        let links = 1 + root[d].children.iter().filter(|&&c| root[c].is_dir).count() as u16;
        let first = root[d].fe_block + 1;
        put(
            root[d].fe_block,
            &file_entry(
                root[d].fe_block,
                true,
                root[d].dir_bytes as u64,
                first,
                root[d].unique_id,
                links,
                date,
            ),
        );
        let parent = root[d].parent.unwrap_or(d);
        let mut fids = file_identifier(
            first,
            None,
            FID_DIRECTORY | FID_PARENT,
            root[parent].fe_block,
            root[parent].unique_id,
        );
        for &c in &root[d].children {
            let block = first + (fids.len() / SECTOR) as u32;
            let chars = if root[c].is_dir { FID_DIRECTORY } else { 0 };
            fids.extend_from_slice(&file_identifier(
                block,
                Some(&root[c].name),
                chars,
                root[c].fe_block,
                root[c].unique_id,
            ));
        }
        put(first, &fids);
    }
    for &f in &layout.files {
        put(
            root[f].fe_block,
            &file_entry(
                root[f].fe_block,
                false,
                root[f].size,
                root[f].block,
                root[f].unique_id,
                1,
                date,
            ),
        );
    }
    meta
}

fn report_progress(
    reporter: &Reporter,
    last: &mut f32,
    done: u64,
    total: u64,
    force: bool,
) -> Result<()> {
    reporter.check_cancel()?;
    let frac = (done as f64 / total as f64) as f32;
    if force || frac - *last >= 0.005 {
        *last = frac;
        reporter.progress(0.70 + 0.30 * frac, "Writing UDF 2.50 ISO");
    }
    Ok(())
}

fn write_zeros_progress<W: Write>(
    out: &mut W,
    mut n: u64,
    done: &mut u64,
    total: u64,
    reporter: &Reporter,
    last: &mut f32,
) -> Result<()> {
    const CHUNK: usize = 1 << 20;
    let zeros = vec![0u8; CHUNK];
    while n > 0 {
        let k = n.min(CHUNK as u64) as usize;
        out.write_all(&zeros[..k])?;
        *done += k as u64;
        n -= k as u64;
        report_progress(reporter, last, *done, total, false)?;
    }
    Ok(())
}

fn validate_label(label: &str) -> Result<()> {
    if label.is_empty()
        || label.len() > 32
        || !label
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    {
        bail!("invalid UDF/Blu-ray label {label:?}; use 1-32 uppercase A-Z, 0-9 or _");
    }
    Ok(())
}

pub fn write_bluray_iso(
    src_dir: &Path,
    out_path: &Path,
    label: &str,
    reporter: &Reporter,
) -> Result<UdfStats> {
    validate_label(label)?;
    let mut root = Vec::new();
    root.push(Node {
        name: String::new(),
        src: src_dir.to_path_buf(),
        is_dir: true,
        size: 0,
        parent: None,
        children: Vec::new(),
        fe_block: 0,
        dir_bytes: 0,
        unique_id: 0,
        block: 0,
    });
    let skip = fs::canonicalize(out_path).ok();
    scan_tree(
        &mut root,
        0,
        src_dir,
        skip.as_deref(),
        Some(BLURAY_ISO_TOP_LEVEL_DIRS),
    )?;
    if !root
        .iter()
        .any(|n| n.is_dir && n.name == "BDMV" && n.parent == Some(0))
    {
        bail!("{} has no BDMV directory", src_dir.display());
    }
    let layout = plan(&mut root);
    let date = udf_timestamp();
    let volume_set = format!("{:08X}{:08X}", unix_seconds(), crc32_ieee(label.as_bytes()));
    let mut head = vec![0u8; (PARTITION_START as usize + META_START as usize) * SECTOR];
    let put_head = |head: &mut Vec<u8>, sector: usize, data: &[u8]| {
        let off = sector * SECTOR;
        head[off..off + data.len()].copy_from_slice(data);
    };
    for (i, ident) in [b"BEA01", b"NSR03", b"TEA01"].iter().enumerate() {
        put_head(&mut head, VRS_SECTOR + i, &volume_recognition(ident));
    }
    for base in [MAIN_VDS_SECTOR, RESERVE_VDS_SECTOR] {
        put_head(
            &mut head,
            base,
            &primary_volume(base as u32, label, &volume_set, &date),
        );
        put_head(
            &mut head,
            base + 1,
            &implementation_use_volume((base + 1) as u32, label),
        );
        put_head(
            &mut head,
            base + 2,
            &partition_descriptor((base + 2) as u32, PARTITION_START, layout.partition_length),
        );
        put_head(
            &mut head,
            base + 3,
            &logical_volume((base + 3) as u32, label, 0, 1),
        );
        put_head(&mut head, base + 4, &unallocated_space((base + 4) as u32));
        put_head(&mut head, base + 5, &terminating((base + 5) as u32));
    }
    put_head(
        &mut head,
        LVIS_SECTOR,
        &logical_volume_integrity(
            LVIS_SECTOR as u32,
            &date,
            layout.next_unique_id,
            &[layout.partition_length, layout.meta_blocks],
            layout.files.len() as u32,
            layout.dirs.len() as u32,
        ),
    );
    put_head(
        &mut head,
        LVIS_SECTOR + 1,
        &terminating((LVIS_SECTOR + 1) as u32),
    );
    put_head(
        &mut head,
        ANCHOR_SECTOR,
        &anchor_pointer(ANCHOR_SECTOR as u32),
    );
    put_head(
        &mut head,
        PARTITION_START as usize,
        &metadata_file_entry(0, FILE_TYPE_METADATA, META_START, layout.meta_blocks, &date),
    );
    put_head(
        &mut head,
        PARTITION_START as usize + 1,
        &metadata_file_entry(
            1,
            FILE_TYPE_METADATA_MIRROR,
            layout.mirror,
            layout.meta_blocks,
            &date,
        ),
    );
    let meta = build_metadata(&root, &layout, label, &date);
    let total_bytes = layout.total as u64 * SECTOR as u64;
    reporter.check_cancel()?;
    let file = File::create(out_path)
        .with_context(|| format!("could not create ISO {}", out_path.display()))?;
    let mut out = BufWriter::with_capacity(1 << 20, file);
    out.write_all(&head)?;
    out.write_all(&meta)?;
    let mut done = (head.len() + meta.len()) as u64;
    let mut last_report = 0.0f32;
    report_progress(reporter, &mut last_report, done, total_bytes, true)?;
    const CHUNK: usize = 1 << 20;
    let mut zeros = vec![0u8; CHUNK];
    for &f in &layout.files {
        let node = &root[f];
        if node.size == 0 {
            continue;
        }
        let mut src = File::open(&node.src)
            .with_context(|| format!("could not open {}", node.src.display()))?;
        let mut remaining = node.size;
        while remaining > 0 {
            let want = remaining.min(CHUNK as u64) as usize;
            let n = src.read(&mut zeros[..want])?;
            if n == 0 {
                bail!(
                    "{} changed size while writing the ISO (expected {} more bytes)",
                    node.src.display(),
                    remaining
                );
            }
            out.write_all(&zeros[..n])?;
            remaining -= n as u64;
            done += n as u64;
            report_progress(reporter, &mut last_report, done, total_bytes, false)?;
        }
        let mut probe = [0u8; 1];
        if src.read(&mut probe)? != 0 {
            bail!("{} changed size while writing the ISO", node.src.display());
        }
        let pad = (SECTOR - (node.size as usize % SECTOR)) % SECTOR;
        if pad > 0 {
            out.write_all(&zeros[..pad])?;
            done += pad as u64;
            report_progress(reporter, &mut last_report, done, total_bytes, false)?;
        }
    }
    let gap = (layout.mirror - layout.data_end) as u64 * SECTOR as u64;
    write_zeros_progress(
        &mut out,
        gap,
        &mut done,
        total_bytes,
        reporter,
        &mut last_report,
    )?;
    out.write_all(&meta)?;
    done += meta.len() as u64;
    report_progress(reporter, &mut last_report, done, total_bytes, true)?;
    let room_blocks = layout.partition_length - layout.mirror - layout.meta_blocks;
    write_zeros_progress(
        &mut out,
        room_blocks as u64 * SECTOR as u64,
        &mut done,
        total_bytes,
        reporter,
        &mut last_report,
    )?;
    let mut anchor = anchor_pointer(layout.total - 1);
    anchor.resize(SECTOR, 0);
    out.write_all(&anchor)?;
    out.flush()?;
    drop(out);
    let written = fs::metadata(out_path)?.len();
    if written != total_bytes {
        bail!("internal error: wrote {written} bytes, expected {total_bytes}");
    }
    report_progress(reporter, &mut last_report, total_bytes, total_bytes, true)?;
    Ok(UdfStats {
        path: out_path.to_path_buf(),
        sectors: layout.total as u64,
        bytes: total_bytes,
        files: layout.files.len(),
        directories: layout.dirs.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_bluray_udf_image() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("disc");
        std::fs::create_dir_all(src.join("BDMV/BACKUP")).unwrap();
        std::fs::write(src.join("BDMV/index.bdmv"), b"index").unwrap();
        std::fs::write(src.join("BDMV/BACKUP/index.bdmv"), b"backup").unwrap();
        let out = dir.path().join("disc.iso");
        let stats = write_bluray_iso(&src, &out, "TEST_DISC", &Reporter::quiet()).unwrap();
        assert_eq!(stats.files, 2);
        assert_eq!(stats.directories, 3);
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(bytes.len() as u64, stats.bytes);
        assert_eq!(bytes.len() % SECTOR, 0);
        assert_eq!(
            &bytes[ANCHOR_SECTOR * SECTOR..ANCHOR_SECTOR * SECTOR + 2],
            &[2, 0]
        );
        assert_eq!(
            &bytes[MAIN_VDS_SECTOR * SECTOR..MAIN_VDS_SECTOR * SECTOR + 2],
            &[1, 0]
        );
        assert_eq!(
            &bytes[VRS_SECTOR * SECTOR + 1..VRS_SECTOR * SECTOR + 6],
            b"BEA01"
        );
        let last = bytes.len() - SECTOR;
        assert_eq!(&bytes[last..last + 2], &[2, 0]);
    }

    #[test]
    fn rejects_bad_labels() {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            write_bluray_iso(
                dir.path(),
                &dir.path().join("x.iso"),
                "bad label",
                &Reporter::quiet()
            )
            .is_err()
        );
    }
}
