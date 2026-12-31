use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::hdmv::CODING_H264;
use crate::progress::Reporter;
use crate::util::crc32_mpeg;

const TS_PACKET_SIZE: usize = 188;
const M2TS_PACKET_SIZE: usize = 192;
const MAX_ADAPTATION_FIELD_LEN: usize = 183;

#[derive(Debug, Clone)]
pub struct Entry {
    pub pts: u64,
    pub spn: u32,
    pub size: u32,
}

#[derive(Debug, Clone)]
pub struct ClipScan {
    pub packets: u32,
    pub first_pts: u64,
    pub end_pts: u64,
    pub pcr_pid: u16,
    pub entries: Vec<Entry>,
}

/// Fill `buf` from `reader`, retrying short reads (common on SMB/NAS shares)
/// until the buffer is full or EOF is reached.
pub(crate) fn read_full_chunk<R: Read + ?Sized>(
    reader: &mut R,
    buf: &mut [u8],
) -> std::io::Result<usize> {
    let mut filled = 0usize;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(filled)
}

fn parse_pts(b: &[u8], i: usize) -> Result<u64> {
    let end = i
        .checked_add(5)
        .ok_or_else(|| anyhow::anyhow!("PTS offset overflow"))?;
    if end > b.len() {
        bail!(
            "PTS field at offset {i} extends past buffer length {}",
            b.len()
        );
    }
    Ok((((b[i] as u64 >> 1) & 7) << 30)
        | ((b[i + 1] as u64) << 22)
        | (((b[i + 2] as u64) >> 1) << 15)
        | ((b[i + 3] as u64) << 7)
        | ((b[i + 4] as u64) >> 1))
}

/// Validate a transport packet's adaptation field and return the payload
/// offset and optional adaptation flags byte.
fn adaptation_payload_start(
    buf: &[u8],
    packet_start: usize,
    afc: u8,
) -> Result<(usize, Option<u8>)> {
    let pkt_end = packet_start
        .checked_add(TS_PACKET_SIZE)
        .ok_or_else(|| anyhow::anyhow!("packet offset overflow"))?;
    if pkt_end > buf.len() {
        bail!("truncated transport packet at offset {packet_start} (need {TS_PACKET_SIZE} bytes)");
    }
    if afc & 2 == 0 {
        return Ok((packet_start + 4, None));
    }
    let len_pos = packet_start + 4;
    if len_pos >= pkt_end {
        bail!("missing adaptation-field length at packet offset {packet_start}");
    }
    let alen = buf[len_pos] as usize;
    if alen > MAX_ADAPTATION_FIELD_LEN {
        bail!(
            "invalid adaptation-field length {alen} (maximum {MAX_ADAPTATION_FIELD_LEN}) at packet offset {packet_start}"
        );
    }
    let flags_pos = len_pos + 1;
    let payload = flags_pos
        .checked_add(alen)
        .ok_or_else(|| anyhow::anyhow!("adaptation-field offset overflow"))?;
    if payload > pkt_end {
        bail!("adaptation field extends past transport packet at offset {packet_start}");
    }
    Ok((payload, (alen > 0).then(|| buf[flags_pos])))
}

/// Validate a PES header's optional PTS/DTS fields before reading them.
fn parse_pes_timestamps(
    buf: &[u8],
    q: usize,
    pkt_end: usize,
) -> Result<Option<(u64, Option<u64>)>> {
    let header_start = q
        .checked_add(9)
        .ok_or_else(|| anyhow::anyhow!("PES header offset overflow"))?;
    if header_start > pkt_end || buf[q..q + 3] != [0, 0, 1] {
        return Ok(None);
    }
    let flags = buf[q + 7];
    if flags & 0x80 == 0 {
        return Ok(None);
    }
    let header_len = buf[q + 8] as usize;
    if header_len < 5 {
        bail!("PES header length {header_len} is too short for PTS (need >= 5)");
    }
    let pts_pos = q + 9;
    if pts_pos + 5 > pkt_end {
        bail!("PES PTS extends past transport packet");
    }
    let pts = parse_pts(buf, pts_pos)?;
    let dts = if flags & 0x40 != 0 {
        if header_len < 10 {
            bail!("PES header length {header_len} is too short for PTS+DTS (need >= 10)");
        }
        let dts_pos = pts_pos + 5;
        if dts_pos + 5 > pkt_end {
            bail!("PES DTS extends past transport packet");
        }
        Some(parse_pts(buf, dts_pos)?)
    } else {
        None
    };
    Ok(Some((pts, dts)))
}

/// Validate a PSI pointer field and section length. Returns `(section_start, section_end)`
/// with `section_end` exclusive. Returns `Ok(None)` when no complete section header fits.
fn psi_section_bounds(
    buf: &[u8],
    payload_start: usize,
    pkt_end: usize,
) -> Result<Option<(usize, usize)>> {
    if payload_start >= pkt_end {
        return Ok(None);
    }
    let pointer = buf[payload_start] as usize;
    let start = payload_start + 1 + pointer;
    if start > pkt_end {
        bail!("PSI pointer offset {pointer} exceeds transport packet");
    }
    if start + 3 > pkt_end {
        return Ok(None);
    }
    let section_len = (((buf[start + 1] & 0x0F) as usize) << 8) | buf[start + 2] as usize;
    if section_len < 4 {
        bail!("invalid PSI section length {section_len} (minimum 4)");
    }
    let end = start
        .checked_add(3 + section_len)
        .ok_or_else(|| anyhow::anyhow!("PSI section end overflow"))?;
    if end > pkt_end {
        bail!("PSI section length {section_len} exceeds transport packet");
    }
    Ok(Some((start, end)))
}

pub fn scan(path: &Path, video_pid: u16) -> Result<ClipScan> {
    let mut file = std::fs::File::open(path)
        .with_context(|| format!("could not open clip {}", path.display()))?;
    scan_reader(&mut file, path, video_pid)
}

fn scan_reader<R: Read>(reader: &mut R, path: &Path, video_pid: u16) -> Result<ClipScan> {
    let mut buf = vec![0u8; 192 * 8192];
    let mut spn: u32 = 0;
    let mut entries: Vec<Entry> = Vec::new();
    let mut pts_all: Vec<u64> = Vec::new();
    let mut pcr_pid = None;
    let mut pending: Option<(u32, u64)> = None;
    let mut pending_key = false;
    let mut pending_rai = false;
    let mut nal_zeros = 0usize;
    let mut nal_expect_header = false;

    loop {
        let n = read_full_chunk(reader, &mut buf)?;
        if n == 0 {
            break;
        }
        if n % M2TS_PACKET_SIZE != 0 {
            bail!(
                "{} is not a BDAV stream (length is not 192 x n)",
                path.display()
            );
        }
        for off in (0..n).step_by(M2TS_PACKET_SIZE) {
            let p = off + 4;
            let pkt_end = p + TS_PACKET_SIZE;
            if buf[p] != 0x47 {
                bail!(
                    "{}: lost sync at packet {}",
                    path.display(),
                    spn + (off / M2TS_PACKET_SIZE) as u32
                );
            }
            let b1 = buf[p + 1];
            let pid = ((b1 & 0x1F) as u16) << 8 | buf[p + 2] as u16;
            let afc = (buf[p + 3] >> 4) & 3;
            let n_packet = spn + (off / M2TS_PACKET_SIZE) as u32;
            let (q, flags) = adaptation_payload_start(&buf, p, afc).with_context(|| {
                format!(
                    "{}: malformed adaptation field at packet {}",
                    path.display(),
                    n_packet
                )
            })?;
            let mut rai = false;
            if let Some(flags) = flags {
                rai = flags & 0x40 != 0;
                if flags & 0x10 != 0 {
                    pcr_pid = Some(pid);
                }
            }
            if pid != video_pid || afc & 1 == 0 || q >= pkt_end {
                continue;
            }
            if b1 & 0x40 != 0 {
                // Finalize the previous video PES now that its full packet span is known.
                if let Some((start, pts)) = pending.take() {
                    if pending_key || pending_rai {
                        entries.push(Entry {
                            pts,
                            spn: start,
                            size: n_packet.saturating_sub(start) * M2TS_PACKET_SIZE as u32,
                        });
                    }
                }
                pending_key = false;
                pending_rai = false;
                nal_zeros = 0;
                nal_expect_header = false;
                if q + 9 <= pkt_end && buf[q..q + 3] == [0, 0, 1] {
                    if let Some((pts, _)) =
                        parse_pes_timestamps(&buf, q, pkt_end).with_context(|| {
                            format!(
                                "{}: malformed video PES at packet {}",
                                path.display(),
                                n_packet
                            )
                        })?
                    {
                        let hlen = buf[q + 8] as usize;
                        let data_start = q + 9 + hlen;
                        if data_start <= pkt_end {
                            pts_all.push(pts);
                            pending = Some((n_packet, pts));
                            pending_rai = rai;
                            scan_h264_nals(
                                &buf[data_start..pkt_end],
                                &mut nal_zeros,
                                &mut nal_expect_header,
                                &mut pending_key,
                            );
                        }
                    }
                }
            } else if pending.is_some() {
                // A frame spans multiple TS packets; collect H.264 NAL info across them.
                scan_h264_nals(
                    &buf[q..pkt_end],
                    &mut nal_zeros,
                    &mut nal_expect_header,
                    &mut pending_key,
                );
            }
        }
        spn += (n / M2TS_PACKET_SIZE) as u32;
    }
    if let Some((start, pts)) = pending.take() {
        if pending_key || pending_rai {
            entries.push(Entry {
                pts,
                spn: start,
                size: spn.saturating_sub(start) * M2TS_PACKET_SIZE as u32,
            });
        }
    }
    if pts_all.is_empty() || entries.is_empty() {
        bail!("{}: no pictures with key frames found", path.display());
    }
    pts_all.sort_unstable();
    let step = if pts_all.len() > 1 {
        pts_all[1] - pts_all[0]
    } else {
        3003
    };
    Ok(ClipScan {
        packets: spn,
        first_pts: pts_all[0],
        end_pts: *pts_all.last().unwrap() + step,
        pcr_pid: pcr_pid.unwrap_or(video_pid),
        entries,
    })
}

/// Track H.264 Annex B start codes and detect IDR slice NAL units (type 5).
/// tsMuxer does not set the transport random-access indicator, so the scanner
/// must inspect video NAL units to build the CLPI EP map.
fn scan_h264_nals(bytes: &[u8], zeros: &mut usize, expect_header: &mut bool, key: &mut bool) {
    for &byte in bytes {
        if *expect_header {
            *expect_header = false;
            let nal_type = byte & 0x1F;
            if nal_type == 5 && (byte & 0x60) != 0 {
                *key = true;
            }
            *zeros = 0;
        } else if byte == 0 {
            *zeros = (*zeros + 1).min(4);
        } else if byte == 1 && *zeros >= 2 {
            *zeros = 0;
            *expect_header = true;
        } else {
            *zeros = 0;
        }
    }
}

pub fn stream_pids(path: &Path, pmt_pid: u16) -> Result<HashMap<u16, u8>> {
    let mut file = std::fs::File::open(path)?;
    let mut pkt = [0u8; M2TS_PACKET_SIZE];
    while file.read_exact(&mut pkt).is_ok() {
        let p = 4;
        if ((pkt[p + 1] & 0x1F) as u16) << 8 | pkt[p + 2] as u16 != pmt_pid
            || pkt[p + 1] & 0x40 == 0
        {
            continue;
        }
        let afc = (pkt[p + 3] >> 4) & 3;
        let (payload, _) = adaptation_payload_start(&pkt, p, afc).with_context(|| {
            format!(
                "{}: malformed adaptation field in PMT packet",
                path.display()
            )
        })?;
        let Some((q, section_end)) = psi_section_bounds(&pkt, payload, p + TS_PACKET_SIZE)
            .with_context(|| format!("{}: malformed PMT section", path.display()))?
        else {
            continue;
        };
        if pkt[q] != 0x02 {
            continue;
        }
        let crc_start = section_end - 4;
        if q + 12 > crc_start {
            bail!("{}: PMT section is too short", path.display());
        }
        let e0 = q + 12 + (((pkt[q + 10] & 0x0F) as usize) << 8 | pkt[q + 11] as usize);
        if e0 > crc_start {
            bail!("{}: PMT program-info loop exceeds section", path.display());
        }
        let mut e = e0;
        let mut pids = HashMap::new();
        while e + 5 <= crc_start {
            let pid = (((pkt[e + 1] & 0x1F) as u16) << 8) | pkt[e + 2] as u16;
            let es_len = (((pkt[e + 3] & 0x0F) as usize) << 8) | pkt[e + 4] as usize;
            let desc_end = e
                .checked_add(5 + es_len)
                .ok_or_else(|| anyhow::anyhow!("{}: PMT ES loop overflow", path.display()))?;
            if desc_end > crc_start {
                bail!("{}: PMT ES descriptor loop exceeds section", path.display());
            }
            pids.insert(pid, pkt[e]);
            e = desc_end;
        }
        return Ok(pids);
    }
    bail!(
        "{}: no program map table (PID {pmt_pid:#06x})",
        path.display()
    );
}

/// Rewrite the PCR values ffmpeg writes on a separate PCR PID. ffmpeg emits
/// the PCR-only packets at the right places, but (observed with 192-byte
/// m2ts mode) fills their 42-bit clock fields with non-monotonic garbage when
/// the PCR PID differs from the video PID. Derive each PCR from the decode
/// timestamp of the next video frame, with the same 0.7 s mux lead ffmpeg
/// uses for its normal video-PID PCR.
pub fn fix_separate_pcr(path: &Path, video_pid: u16, pcr_pid: u16) -> Result<()> {
    // Match Blu-ray authoring/tsMuxer timing: PCR only ~30 ms ahead of PTS/DTS.
    // FFmpeg's default 0.7 s mux lead makes high-bitrate DTS-HD MA arrive too
    // far ahead of presentation time and overflows player audio buffers.
    const PCR_LEAD: u64 = 2_700;
    let mut file = std::fs::File::open(path)?;
    let mut buf = vec![0u8; 192 * 8192];
    let mut spn_base = 0u32;
    let mut pcr_packets = Vec::<u32>::new();
    let mut video_events = Vec::<(u32, u64)>::new();
    loop {
        let n = read_full_chunk(&mut file, &mut buf)?;
        if n == 0 {
            break;
        }
        if n % M2TS_PACKET_SIZE != 0 {
            bail!(
                "{} is not a BDAV stream (length is not 192 x n)",
                path.display()
            );
        }
        for off in (0..n).step_by(M2TS_PACKET_SIZE) {
            let p = off + 4;
            let pkt_end = p + TS_PACKET_SIZE;
            if buf[p] != 0x47 {
                bail!("{}: lost sync", path.display());
            }
            let b1 = buf[p + 1];
            let pid = ((b1 & 0x1F) as u16) << 8 | buf[p + 2] as u16;
            let afc = (buf[p + 3] >> 4) & 3;
            let spn = spn_base + (off / M2TS_PACKET_SIZE) as u32;
            let (q, flags) = adaptation_payload_start(&buf, p, afc)
                .with_context(|| format!("{}: malformed adaptation field", path.display()))?;
            if let Some(flags) = flags {
                if pid == pcr_pid && flags & 0x10 != 0 {
                    if q < p + 12 {
                        bail!(
                            "{}: PCR flag set but adaptation field too short",
                            path.display()
                        );
                    }
                    pcr_packets.push(spn);
                }
            }
            if pid != video_pid || b1 & 0x40 == 0 || afc & 1 == 0 || q >= pkt_end {
                continue;
            }
            if let Some((pts, dts)) = parse_pes_timestamps(&buf, q, pkt_end)
                .with_context(|| format!("{}: malformed video PES", path.display()))?
            {
                video_events.push((spn, dts.unwrap_or(pts)));
            }
        }
        spn_base += (n / M2TS_PACKET_SIZE) as u32;
    }
    if pcr_packets.is_empty() || video_events.is_empty() {
        bail!(
            "{}: no separate PCR packets or video PES found",
            path.display()
        );
    }
    let last_dts = video_events.last().unwrap().1;
    let mut values = Vec::with_capacity(pcr_packets.len());
    let mut ei = 0usize;
    let mut prev = 0u64;
    for &spn in &pcr_packets {
        while ei < video_events.len() && video_events[ei].0 <= spn {
            ei += 1;
        }
        let t = if ei < video_events.len() {
            video_events[ei].1
        } else {
            last_dts
        };
        let base = t.saturating_sub(PCR_LEAD).max(prev) & ((1u64 << 33) - 1);
        prev = base;
        values.push(base);
    }

    let len = std::fs::metadata(path)?.len();
    if len % 192 != 0 {
        bail!(
            "{} is not a BDAV stream (length is not 192 x n)",
            path.display()
        );
    }
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let chunk_size = (1usize << 22) / 192 * 192;
    let mut buf = vec![0u8; chunk_size];
    let mut pos = 0u64;
    let mut pi = 0usize;
    while pos < len {
        let n = ((len - pos) as usize).min(chunk_size);
        file.seek(SeekFrom::Start(pos))?;
        file.read_exact(&mut buf[..n])?;
        let mut changed = false;
        let base_spn = (pos / 192) as u32;
        for off in (0..n).step_by(192) {
            let spn = base_spn + (off / 192) as u32;
            let p = off + 4;
            if buf[p] != 0x47 {
                continue;
            }
            let pid = ((buf[p + 1] & 0x1F) as u16) << 8 | buf[p + 2] as u16;
            if pid != pcr_pid || (buf[p + 3] >> 4) & 2 == 0 {
                continue;
            }
            let (payload, flags) = adaptation_payload_start(&buf, p, (buf[p + 3] >> 4) & 3)
                .with_context(|| format!("{}: malformed adaptation field", path.display()))?;
            if payload < p + 12 || flags.is_none_or(|f| f & 0x10 == 0) {
                continue;
            }
            while pi < pcr_packets.len() && pcr_packets[pi] < spn {
                pi += 1;
            }
            if pi >= pcr_packets.len() || pcr_packets[pi] != spn {
                continue;
            }
            let base = values[pi];
            buf[p + 6] = (base >> 25) as u8;
            buf[p + 7] = (base >> 17) as u8;
            buf[p + 8] = (base >> 9) as u8;
            buf[p + 9] = (base >> 1) as u8;
            buf[p + 10] = ((base & 1) as u8) << 7 | 0x7E;
            buf[p + 11] = 0;
            changed = true;
            pi += 1;
        }
        if changed {
            file.seek(SeekFrom::Start(pos))?;
            file.write_all(&buf[..n])?;
        }
        pos += n as u64;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioRewriteKind {
    /// DTS core and DTS-HD (core 0x71, extension 0x72).
    Dts,
    /// E-AC-3 (subtype 0x72).
    Eac3,
    /// TrueHD/MLP (subtype 0x72; AC-3 core 0x76 if present).
    TrueHd,
}

/// Rewrite Blu-ray primary-audio PES packets with the framing players expect.
///
/// FFmpeg's mpegts muxer only emits the Blu-ray `0xFD` PES extension for
/// AC-3. E-AC-3, DTS/DTS-HD, and TrueHD are muxed as ordinary private-stream
/// `0xBD` PES packets. It also combines a DTS core frame with its EXSS
/// extension in one PES, and buffers TrueHD frames together. Blu-ray players
/// require separate PES packets with extended stream IDs:
///   DTS core 0x71, DTS-HD EXSS 0x72, E-AC-3 0x72, TrueHD 0x72, AC-3 core 0x76.
///
/// Only the listed audio PIDs are repacketized; video, PCR, menus, PGS, and
/// untouched audio PIDs are copied verbatim. The clip must be rescanned after
/// this pass because packet positions change.
pub fn rewrite_audio_pes(
    path: &Path,
    streams: &[(u16, AudioRewriteKind)],
    reporter: &Reporter,
    progress_base: f32,
    progress_span: f32,
) -> Result<()> {
    if streams.is_empty() {
        return Ok(());
    }
    let total_len = std::fs::metadata(path)?.len();
    if total_len == 0 || total_len % 192 != 0 {
        bail!(
            "{} is not a BDAV stream (length is not 192 x n)",
            path.display()
        );
    }
    let tmp = temp_audio_path(path);
    if tmp.exists() {
        let _ = std::fs::remove_file(&tmp);
    }

    let result = (|| -> Result<()> {
        let mut input = std::fs::File::open(path)
            .with_context(|| format!("could not open audio clip {}", path.display()))?;
        let out_file = std::fs::File::create(&tmp)
            .with_context(|| format!("could not create {}", tmp.display()))?;
        let mut out = BufWriter::with_capacity(1 << 20, out_file);
        let mut states: Vec<PidRewrite> = streams
            .iter()
            .map(|(pid, kind)| PidRewrite {
                pid: *pid,
                kind: *kind,
                pending: None,
                next_cc: None,
                next_pts: None,
            })
            .collect();
        let chunk_size = 192 * 16384;
        let mut buf = vec![0u8; chunk_size];
        let mut pos = 0u64;
        while pos < total_len {
            reporter.check_cancel()?;
            let n = ((total_len - pos) as usize).min(chunk_size);
            input.read_exact(&mut buf[..n])?;
            for off in (0..n).step_by(192) {
                let p = off + 4;
                if buf[p] != 0x47 {
                    bail!(
                        "{}: lost sync at packet {}",
                        path.display(),
                        pos / 192 + (off / 192) as u64
                    );
                }
                let b1 = buf[p + 1];
                let pid = ((b1 & 0x1F) as u16) << 8 | buf[p + 2] as u16;
                let Some(state_idx) = states.iter().position(|s| s.pid == pid) else {
                    out.write_all(&buf[off..off + 192])?;
                    continue;
                };
                let state = &mut states[state_idx];
                if state.next_cc.is_none() {
                    state.next_cc = Some(buf[p + 3] & 0x0F);
                }
                let afc = (buf[p + 3] >> 4) & 3;
                let (q, _) = adaptation_payload_start(&buf, p, afc)
                    .with_context(|| format!("{}: malformed adaptation field", path.display()))?;
                let payload: &[u8] = if afc & 1 != 0 && q < p + TS_PACKET_SIZE {
                    &buf[q..p + TS_PACKET_SIZE]
                } else {
                    &[]
                };
                let pusi = b1 & 0x40 != 0;
                if pusi {
                    if state.pending.is_some() {
                        flush_pending(state, &mut out)?;
                    }
                    state.pending = Some(PendingPes {
                        prefix: [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]],
                        data: payload.to_vec(),
                    });
                } else if let Some(pending) = state.pending.as_mut() {
                    pending.data.extend_from_slice(payload);
                }
                if let Some(pending) = &state.pending {
                    if pending_complete(&pending.data, path)? {
                        flush_pending(state, &mut out)?;
                    }
                }
            }
            pos += n as u64;
            reporter.progress(
                progress_base + progress_span * (pos as f32 / total_len as f32),
                "Normalizing Blu-ray audio",
            );
        }
        for state in &mut states {
            flush_pending(state, &mut out)?;
        }
        out.flush()?;
        Ok(())
    })();

    if let Err(err) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    replace_file_transactional(&tmp, path).with_context(|| {
        format!(
            "could not replace audio clip {} with {}",
            path.display(),
            tmp.display()
        )
    })?;
    Ok(())
}

fn temp_audio_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".audiotmp");
    PathBuf::from(os)
}

fn backup_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

fn replace_file_transactional(tmp: &Path, path: &Path) -> Result<()> {
    replace_file_transactional_with(tmp, path, &mut |from, to| std::fs::rename(from, to))
}

fn replace_file_transactional_with(
    tmp: &Path,
    path: &Path,
    rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    let bak = backup_path(path);
    if bak.exists() {
        if bak.is_dir() {
            std::fs::remove_dir_all(&bak)?;
        } else {
            std::fs::remove_file(&bak)?;
        }
    }
    let had_old = path.exists();
    if had_old {
        rename(path, &bak).with_context(|| {
            format!("could not back up {} to {}", path.display(), bak.display())
        })?;
    }
    if let Err(err) = rename(tmp, path) {
        if had_old {
            let _ = rename(&bak, path);
        }
        let _ = std::fs::remove_file(tmp);
        return Err(err).with_context(|| format!("could not install {}", path.display()));
    }
    if had_old {
        let _ = std::fs::remove_file(&bak);
    }
    Ok(())
}

struct PendingPes {
    prefix: [u8; 4],
    data: Vec<u8>,
}

struct PidRewrite {
    pid: u16,
    kind: AudioRewriteKind,
    pending: Option<PendingPes>,
    next_cc: Option<u8>,
    /// Expected PTS of the next audio payload, derived from parsed frame
    /// durations rather than the container's (often 1 ms-quantized) timestamps.
    next_pts: Option<u64>,
}

fn pending_complete(data: &[u8], path: &Path) -> Result<bool> {
    if data.len() < 6 {
        return Ok(false);
    }
    let plen = ((data[4] as usize) << 8) | data[5] as usize;
    if plen == 0 {
        return Ok(false);
    }
    let total = 6 + plen;
    if data.len() > total {
        bail!(
            "{}: audio PES grew past its declared length ({total} bytes)",
            path.display()
        );
    }
    Ok(data.len() == total)
}

fn flush_pending(state: &mut PidRewrite, out: &mut impl Write) -> Result<()> {
    let Some(pending) = state.pending.take() else {
        return Ok(());
    };
    let data = pending.data;
    if data.is_empty() {
        return Ok(());
    }
    if data.len() < 9 || data[..3] != [0, 0, 1] {
        bail!("audio PES on PID {:#06x} has a malformed header", state.pid);
    }
    let flags = data[7];
    if flags & 0x80 == 0 {
        bail!("audio PES on PID {:#06x} does not carry a PTS", state.pid);
    }
    let hlen = data[8] as usize;
    if hlen < 5 || (flags & 0x40 != 0 && hlen < 10) {
        bail!(
            "audio PES on PID {:#06x} has invalid PES header length {hlen}",
            state.pid
        );
    }
    let payload_start = 9 + hlen;
    if payload_start > data.len() {
        bail!(
            "audio PES on PID {:#06x} has an oversized header",
            state.pid
        );
    }
    let input_pts = parse_pts(&data, 9)
        .with_context(|| format!("audio PES on PID {:#06x} has malformed PTS", state.pid))?;
    let payload = &data[payload_start..];
    if payload.is_empty() {
        return Ok(());
    }
    // Anchor to the container timestamp on the first payload and after a real
    // gap/discontinuity, but otherwise use the exact sample clock derived from
    // the audio frames. Container timestamps (especially Matroska's 1 ms
    // timebase) jitter around the true DTS/DTS-HD frame duration.
    const RESYNC_TICKS: u64 = 45_000; // 0.5 s
    let base_pts = match state.next_pts {
        Some(expected) if input_pts.abs_diff(expected) <= RESYNC_TICKS => expected,
        _ => input_pts,
    };
    let (frames, end_pts) = split_audio_frames(state.kind, payload, base_pts)
        .with_context(|| format!("could not parse audio PES on PID {:#06x}", state.pid))?;
    state.next_pts = Some(end_pts);
    let cc = state.next_cc.get_or_insert(0);
    for frame in frames {
        emit_bluray_audio_pes(
            out,
            state.pid,
            cc,
            pending.prefix,
            frame.subtype,
            frame.pts,
            frame.data,
        )?;
    }
    Ok(())
}

struct OutFrame<'a> {
    subtype: u8,
    pts: u64,
    data: &'a [u8],
}

fn split_audio_frames<'a>(
    kind: AudioRewriteKind,
    payload: &'a [u8],
    base_pts: u64,
) -> Result<(Vec<OutFrame<'a>>, u64)> {
    match kind {
        AudioRewriteKind::Eac3 => split_eac3(payload, base_pts),
        AudioRewriteKind::Dts => split_dts(payload, base_pts),
        AudioRewriteKind::TrueHd => split_truehd(payload, base_pts),
    }
}

fn split_eac3(payload: &[u8], base_pts: u64) -> Result<(Vec<OutFrame<'_>>, u64)> {
    const SAMPLE_RATES: [u32; 3] = [48_000, 44_100, 32_000];
    const BLOCKS: [u32; 4] = [1, 2, 3, 6];
    let mut frames = Vec::new();
    let mut pos = 0usize;
    let mut pts = base_pts;
    while pos < payload.len() {
        let b = &payload[pos..];
        if b.len() < 6 || b[0] != 0x0B || b[1] != 0x77 {
            bail!("E-AC-3 sync word missing at offset {pos}");
        }
        let frmsiz = ((b[2] & 0x07) as usize) << 8 | b[3] as usize;
        let len = (frmsiz + 1) * 2;
        if b.len() < len {
            bail!(
                "E-AC-3 frame at offset {pos} needs {len} bytes, only {} available",
                b.len()
            );
        }
        let fscod = (b[4] >> 6) & 3;
        if fscod == 3 {
            bail!("E-AC-3 frame at offset {pos} has an invalid sample rate code");
        }
        let sample_rate = SAMPLE_RATES[fscod as usize];
        let blocks = BLOCKS[((b[4] >> 4) & 3) as usize];
        let bsid = b[5] >> 3;
        let subtype = if bsid > 10 { 0x72 } else { 0x71 };
        frames.push(OutFrame {
            subtype,
            pts,
            data: &b[..len],
        });
        let duration = (blocks as u64 * 256 * 90_000 + sample_rate as u64 / 2) / sample_rate as u64;
        pts = pts.saturating_add(duration);
        pos += len;
    }
    Ok((frames, pts))
}

fn split_dts(payload: &[u8], base_pts: u64) -> Result<(Vec<OutFrame<'_>>, u64)> {
    let mut frames = Vec::new();
    let mut pos = 0usize;
    let mut pts = base_pts;
    while pos < payload.len() {
        let b = &payload[pos..];
        if b.len() >= 4 && b[..4] == [0x64, 0x58, 0x20, 0x25] {
            // HD-only stream with no core frame on this PES.
            let len = exss_frame_size(b)?;
            if b.len() < len {
                bail!(
                    "DTS-HD EXSS frame at offset {pos} needs {len} bytes, only {} available",
                    b.len()
                );
            }
            frames.push(OutFrame {
                subtype: 0x72,
                pts,
                data: &b[..len],
            });
            pts = pts.saturating_add(960);
            pos += len;
            continue;
        }
        let (core_len, duration) = dts_core_info(b)?;
        if b.len() < core_len {
            bail!(
                "DTS core frame at offset {pos} needs {core_len} bytes, only {} available",
                b.len()
            );
        }
        let pair_pts = pts;
        frames.push(OutFrame {
            subtype: 0x71,
            pts: pair_pts,
            data: &b[..core_len],
        });
        pos += core_len;
        while pos < payload.len() && payload[pos..].starts_with(&[0x64, 0x58, 0x20, 0x25]) {
            let b = &payload[pos..];
            let len = exss_frame_size(b)?;
            if b.len() < len {
                bail!(
                    "DTS-HD EXSS frame at offset {pos} needs {len} bytes, only {} available",
                    b.len()
                );
            }
            frames.push(OutFrame {
                subtype: 0x72,
                pts: pair_pts,
                data: &b[..len],
            });
            pos += len;
        }
        pts = pts.saturating_add(duration);
    }
    Ok((frames, pts))
}

fn dts_core_info(b: &[u8]) -> Result<(usize, u64)> {
    const SAMPLE_RATES: [u32; 16] = [
        0, 8_000, 16_000, 32_000, 0, 0, 11_025, 22_050, 44_100, 0, 0, 12_000, 24_000, 48_000,
        96_000, 192_000,
    ];
    if b.len() < 12 {
        bail!("DTS core header is truncated");
    }
    let mut hdr = [0u8; 12];
    if b[..4] == [0x7F, 0xFE, 0x80, 0x01] {
        hdr.copy_from_slice(&b[..12]);
    } else if b[..4] == [0xFE, 0x7F, 0x01, 0x80] {
        for i in 0..6 {
            hdr[2 * i] = b[2 * i + 1];
            hdr[2 * i + 1] = b[2 * i];
        }
    } else {
        bail!("DTS core sync word missing");
    }
    let nblks = (hdr[4] as u32 & 1) << 6 | (hdr[5] as u32) >> 2;
    let frame_size =
        (((hdr[5] & 0x03) as usize) << 12 | (hdr[6] as usize) << 4 | (hdr[7] as usize) >> 4) + 1;
    let rate_idx = ((hdr[8] >> 2) & 0x0F) as usize;
    let sample_rate = SAMPLE_RATES[rate_idx];
    if sample_rate == 0 {
        bail!("DTS core frame has an unsupported sample rate");
    }
    if frame_size < 12 {
        bail!("DTS core frame size {frame_size} is invalid");
    }
    let samples = (nblks + 1) * 32;
    let duration = (samples as u64 * 90_000 + sample_rate as u64 / 2) / sample_rate as u64;
    Ok((frame_size, duration))
}

fn exss_frame_size(b: &[u8]) -> Result<usize> {
    if b.len() < 9 || b[..4] != [0x64, 0x58, 0x20, 0x25] {
        bail!("DTS-HD EXSS sync word missing");
    }
    let mut br = BitReader::new(&b[5..]);
    let _substream = br.read(2)?;
    let blown = br.read(1)? != 0;
    let header_size = if blown {
        br.read(12)? as usize + 1
    } else {
        br.read(8)? as usize + 1
    };
    let frame_size = if blown {
        br.read(20)? as usize + 1
    } else {
        br.read(16)? as usize + 1
    };
    if header_size > frame_size {
        bail!("DTS-HD EXSS header size exceeds frame size");
    }
    if frame_size < 9 || frame_size > (1 << 24) {
        bail!("DTS-HD EXSS frame size {frame_size} is invalid");
    }
    Ok(frame_size)
}

fn split_truehd(payload: &[u8], base_pts: u64) -> Result<(Vec<OutFrame<'_>>, u64)> {
    let mut frames = Vec::new();
    let mut pos = 0usize;
    let mut pts = base_pts;
    while pos < payload.len() {
        let b = &payload[pos..];
        if b.len() >= 2 && b[0] == 0x0B && b[1] == 0x77 {
            bail!(
                "TrueHD stream contains interleaved AC-3 core frames at offset {pos}; \
                 provide the TrueHD extension stream without an interleaved core"
            );
        }
        if b.len() < 2 {
            bail!("TrueHD access-unit length is truncated at offset {pos}");
        }
        let len = ((((b[0] as usize) << 8) | b[1] as usize) & 0x0FFF) * 2;
        if len < 4 {
            bail!("TrueHD access unit at offset {pos} has invalid length {len}");
        }
        if b.len() < len {
            bail!(
                "TrueHD access unit at offset {pos} needs {len} bytes, only {} available",
                b.len()
            );
        }
        frames.push(OutFrame {
            subtype: 0x72,
            pts,
            data: &b[..len],
        });
        // TrueHD access units are 40 samples at 48 kHz (80 at 96 kHz,
        // 160 at 192 kHz), i.e. 75 ticks at 90 kHz for all supported rates.
        pts = pts.saturating_add(75);
        pos += len;
    }
    Ok((frames, pts))
}

struct BitReader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit: 0 }
    }

    fn read(&mut self, bits: usize) -> Result<u32> {
        if bits > 24 || self.bit + bits > self.data.len() * 8 {
            bail!("truncated bitstream header");
        }
        let mut value = 0u32;
        for _ in 0..bits {
            let byte = self.data[self.bit / 8];
            let bit = (byte >> (7 - (self.bit % 8))) & 1;
            value = (value << 1) | bit as u32;
            self.bit += 1;
        }
        Ok(value)
    }
}

fn write_pts(dst: &mut [u8], pts: u64) {
    let p = pts & ((1u64 << 33) - 1);
    dst[0] = 0x21 | ((((p >> 30) & 0x07) as u8) << 1);
    dst[1] = (p >> 22) as u8;
    dst[2] = 0x01 | ((((p >> 15) & 0x7F) as u8) << 1);
    dst[3] = (p >> 7) as u8;
    dst[4] = 0x01 | (((p & 0x7F) as u8) << 1);
}

#[allow(clippy::too_many_arguments)]
fn emit_bluray_audio_pes(
    out: &mut impl Write,
    pid: u16,
    cc: &mut u8,
    prefix: [u8; 4],
    subtype: u8,
    pts: u64,
    payload: &[u8],
) -> Result<()> {
    let mut header = [0u8; 17];
    header[0] = 0;
    header[1] = 0;
    header[2] = 1;
    header[3] = 0xFD;
    let plen = payload.len() + 11;
    let plen16 = if plen > 0xFFFF { 0 } else { plen as u16 };
    header[4] = (plen16 >> 8) as u8;
    header[5] = plen16 as u8;
    header[6] = 0x84;
    header[7] = 0x81;
    header[8] = 8;
    write_pts(&mut header[9..14], pts);
    header[14] = 0x01;
    header[15] = 0x81;
    header[16] = subtype;

    let total = header.len() + payload.len();
    let mut offset = 0usize;
    let mut first = true;
    while offset < total {
        let chunk = (total - offset).min(184);
        let mut ts = [0xFFu8; 188];
        ts[0] = 0x47;
        let mut b1 = ((pid >> 8) as u8) & 0x1F;
        if first {
            b1 |= 0x40;
        }
        ts[1] = b1;
        ts[2] = pid as u8;
        let cur_cc = *cc;
        *cc = (*cc + 1) & 0x0F;
        let data_pos;
        if chunk == 184 {
            ts[3] = 0x10 | cur_cc;
            data_pos = 4;
        } else {
            ts[3] = 0x30 | cur_cc;
            let aflen = 183 - chunk;
            ts[4] = aflen as u8;
            if aflen > 0 {
                ts[5] = 0x00;
            }
            data_pos = 5 + aflen;
        }
        copy_concat(
            &header,
            payload,
            offset,
            &mut ts[data_pos..data_pos + chunk],
        );
        out.write_all(&prefix)?;
        out.write_all(&ts)?;
        offset += chunk;
        first = false;
    }
    Ok(())
}

fn copy_concat(header: &[u8], payload: &[u8], offset: usize, dst: &mut [u8]) {
    let mut done = 0usize;
    if offset < header.len() {
        let n = (header.len() - offset).min(dst.len());
        dst[..n].copy_from_slice(&header[offset..offset + n]);
        done = n;
    }
    if done < dst.len() {
        let poff = offset + done - header.len();
        let need = dst.len() - done;
        dst[done..].copy_from_slice(&payload[poff..poff + need]);
    }
}

/// Replace the elementary-stream descriptors for the listed PIDs in every
/// program map table. Used for the HDMV video registration descriptor, the
/// LPCM registration/format descriptor, and TrueHD's `mlpa` descriptor.
pub fn set_es_descriptors(path: &Path, pmt_pid: u16, updates: &[(u16, Vec<u8>)]) -> Result<()> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let len = file.metadata()?.len();
    if len % 192 != 0 {
        bail!(
            "{} is not a BDAV stream (length is not 192 x n)",
            path.display()
        );
    }
    let chunk_size = (1usize << 22) / 192 * 192;
    let mut buf = vec![0u8; chunk_size];
    let mut pos = 0u64;
    let mut patched = false;
    while pos < len {
        let n = ((len - pos) as usize).min(chunk_size);
        file.seek(SeekFrom::Start(pos))?;
        file.read_exact(&mut buf[..n])?;
        let mut changed = false;
        for off in (0..n).step_by(192) {
            let q = off + 4;
            if buf[q] != 0x47 {
                continue;
            }
            let b1 = buf[q + 1];
            if b1 & 0x40 == 0 {
                continue;
            }
            let pid = ((b1 & 0x1F) as u16) << 8 | buf[q + 2] as u16;
            if pid != pmt_pid {
                continue;
            }
            let afc = (buf[q + 3] >> 4) & 3;
            let (payload, _) = adaptation_payload_start(&buf, q, afc)
                .with_context(|| format!("{}: malformed adaptation field", path.display()))?;
            if afc & 1 == 0 || payload >= q + 188 {
                continue;
            }
            let Some((section_start, section_end)) = psi_section_bounds(&buf, payload, q + 188)
                .with_context(|| format!("{}: malformed PMT section", path.display()))?
            else {
                continue;
            };
            if buf[section_start] != 0x02 {
                continue;
            }
            let total = section_end - section_start;
            if total > 183 {
                bail!("{}: PMT section spans too many bytes", path.display());
            }
            let section = &buf[section_start..section_end];
            let Some(new_section) = replace_es_descriptors(section, updates) else {
                continue;
            };
            if new_section.len() > 183 {
                bail!("{}: PMT section is too large", path.display());
            }
            let cc = buf[q + 3] & 0x0F;
            let pkt = &mut buf[q..q + 188];
            pkt.fill(0xFF);
            pkt[0] = 0x47;
            pkt[1] = 0x40 | (pmt_pid >> 8) as u8;
            pkt[2] = pmt_pid as u8;
            pkt[3] = 0x10 | cc;
            pkt[4] = 0;
            pkt[5..5 + new_section.len()].copy_from_slice(&new_section);
            changed = true;
            patched = true;
        }
        if changed {
            file.seek(SeekFrom::Start(pos))?;
            file.write_all(&buf[..n])?;
        }
        pos += n as u64;
    }
    if !patched {
        bail!(
            "{}: could not patch PMT elementary descriptors",
            path.display()
        );
    }
    Ok(())
}

/// Add the Blu-ray HDMV video registration descriptor to the video stream
/// in every program map table. ffmpeg's mpegts muxer writes the program-level
/// HDMV descriptor but leaves the video elementary-stream descriptor empty;
/// Blu-ray players may rely on it (video format, frame rate, aspect ratio).
pub fn set_video_descriptor(
    path: &Path,
    pmt_pid: u16,
    video_pid: u16,
    video_format: u8,
    frame_rate: u8,
) -> Result<()> {
    let descriptor = vec![
        0x05,
        0x08,
        b'H',
        b'D',
        b'M',
        b'V',
        0xFF,
        CODING_H264,
        video_format << 4 | frame_rate,
        0x3F,
    ];
    set_es_descriptors(path, pmt_pid, &[(video_pid, descriptor)])
}

/// Remove all elementary-stream descriptors with the given tag from every
/// program map table. Blu-ray carries audio language in MPLS/CLPI, not in PMT
/// ES descriptor loops (tsMuxer omits ISO 639 descriptors there).
pub fn strip_es_descriptor_tag(path: &Path, pmt_pid: u16, tag: u8) -> Result<()> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let len = file.metadata()?.len();
    if len % 192 != 0 {
        bail!(
            "{} is not a BDAV stream (length is not 192 x n)",
            path.display()
        );
    }
    let chunk_size = (1usize << 22) / 192 * 192;
    let mut buf = vec![0u8; chunk_size];
    let mut pos = 0u64;
    let mut patched = false;
    while pos < len {
        let n = ((len - pos) as usize).min(chunk_size);
        file.seek(SeekFrom::Start(pos))?;
        file.read_exact(&mut buf[..n])?;
        let mut changed = false;
        for off in (0..n).step_by(192) {
            let q = off + 4;
            if buf[q] != 0x47 {
                continue;
            }
            let b1 = buf[q + 1];
            if b1 & 0x40 == 0 {
                continue;
            }
            let pid = ((b1 & 0x1F) as u16) << 8 | buf[q + 2] as u16;
            if pid != pmt_pid {
                continue;
            }
            let afc = (buf[q + 3] >> 4) & 3;
            let (payload, _) = adaptation_payload_start(&buf, q, afc)
                .with_context(|| format!("{}: malformed adaptation field", path.display()))?;
            if afc & 1 == 0 || payload >= q + 188 {
                continue;
            }
            let Some((section_start, section_end)) = psi_section_bounds(&buf, payload, q + 188)
                .with_context(|| format!("{}: malformed PMT section", path.display()))?
            else {
                continue;
            };
            if buf[section_start] != 0x02 {
                continue;
            }
            let total = section_end - section_start;
            if total > 183 {
                bail!("{}: PMT section spans too many bytes", path.display());
            }
            let section = &buf[section_start..section_end];
            let Some(new_section) = strip_descriptor_from_section(section, tag) else {
                continue;
            };
            if new_section.len() > 183 {
                bail!("{}: PMT section is too large", path.display());
            }
            let cc = buf[q + 3] & 0x0F;
            let pkt = &mut buf[q..q + 188];
            pkt.fill(0xFF);
            pkt[0] = 0x47;
            pkt[1] = 0x40 | (pmt_pid >> 8) as u8;
            pkt[2] = pmt_pid as u8;
            pkt[3] = 0x10 | cc;
            pkt[4] = 0;
            pkt[5..5 + new_section.len()].copy_from_slice(&new_section);
            changed = true;
            patched = true;
        }
        if changed {
            file.seek(SeekFrom::Start(pos))?;
            file.write_all(&buf[..n])?;
        }
        pos += n as u64;
    }
    if !patched {
        bail!(
            "{}: could not find PMT to strip descriptor {tag:#04x}",
            path.display()
        );
    }
    Ok(())
}

fn strip_descriptor_from_section(section: &[u8], tag: u8) -> Option<Vec<u8>> {
    if section.len() < 16 || section[0] != 0x02 {
        return None;
    }
    let program_info_len = (((section[10] & 0x0F) as usize) << 8) | section[11] as usize;
    let es_start = 12 + program_info_len;
    let es_end = section.len() - 4;
    if es_start > es_end {
        return None;
    }
    let mut out = Vec::with_capacity(section.len());
    out.extend_from_slice(&section[..es_start]);
    let mut e = es_start;
    let mut removed = false;
    while e + 5 <= es_end {
        let stream_type = section[e];
        let es_len = (((section[e + 3] & 0x0F) as usize) << 8) | section[e + 4] as usize;
        let desc_end = e + 5 + es_len;
        if desc_end > es_end {
            return None;
        }
        let desc = &section[e + 5..desc_end];
        let mut trimmed = Vec::with_capacity(desc.len());
        let mut d = 0usize;
        while d + 2 <= desc.len() {
            let dtag = desc[d];
            let dlen = desc[d + 1] as usize;
            if d + 2 + dlen > desc.len() {
                return None;
            }
            if dtag == tag {
                removed = true;
            } else {
                trimmed.extend_from_slice(&desc[d..d + 2 + dlen]);
            }
            d += 2 + dlen;
        }
        if d != desc.len() {
            return None;
        }
        out.push(stream_type);
        out.extend_from_slice(&section[e + 1..e + 3]);
        out.extend_from_slice(&[
            0xF0 | ((trimmed.len() >> 8) & 0x0F) as u8,
            trimmed.len() as u8,
        ]);
        out.extend_from_slice(&trimmed);
        e = desc_end;
    }
    if e != es_end || !removed {
        return None;
    }
    let new_len = out.len() + 4 - 3;
    out[1] = (out[1] & 0xF0) | ((new_len >> 8) & 0x0F) as u8;
    out[2] = new_len as u8;
    let crc = crc32_mpeg(&out);
    out.extend_from_slice(&crc.to_be_bytes());
    Some(out)
}

fn replace_es_descriptors(section: &[u8], updates: &[(u16, Vec<u8>)]) -> Option<Vec<u8>> {
    if section.len() < 16 || section[0] != 0x02 {
        return None;
    }
    let program_info_len = (((section[10] & 0x0F) as usize) << 8) | section[11] as usize;
    let es_start = 12 + program_info_len;
    let es_end = section.len() - 4;
    if es_start > es_end {
        return None;
    }
    let mut matched = vec![false; updates.len()];
    let mut out = Vec::with_capacity(section.len() + 24);
    out.extend_from_slice(&section[..es_start]);
    let mut e = es_start;
    while e + 5 <= es_end {
        let stream_type = section[e];
        let pid = (((section[e + 1] & 0x1F) as u16) << 8) | section[e + 2] as u16;
        let es_len = (((section[e + 3] & 0x0F) as usize) << 8) | section[e + 4] as usize;
        let desc_end = e + 5 + es_len;
        if desc_end > es_end {
            return None;
        }
        let desc: &[u8] = if let Some((idx, (_, update))) =
            updates.iter().enumerate().find(|(_, (p, _))| *p == pid)
        {
            matched[idx] = true;
            update
        } else {
            &section[e + 5..desc_end]
        };
        out.push(stream_type);
        out.extend_from_slice(&section[e + 1..e + 3]);
        out.extend_from_slice(&[0xF0 | ((desc.len() >> 8) & 0x0F) as u8, desc.len() as u8]);
        out.extend_from_slice(desc);
        e = desc_end;
    }
    if matched.iter().any(|found| !found) || e != es_end {
        return None;
    }
    let new_len = out.len() + 4 - 3;
    out[1] = (out[1] & 0xF0) | ((new_len >> 8) & 0x0F) as u8;
    out[2] = new_len as u8;
    let crc = crc32_mpeg(&out);
    out.extend_from_slice(&crc.to_be_bytes());
    Some(out)
}

pub fn set_stream_types(path: &Path, types: &[(u16, u8)], pmt_pid: u16) -> Result<()> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let len = file.metadata()?.len();
    if len % M2TS_PACKET_SIZE as u64 != 0 {
        bail!(
            "{} is not a BDAV stream (length is not 192 x n)",
            path.display()
        );
    }
    let chunk_size = (1usize << 22) / M2TS_PACKET_SIZE * M2TS_PACKET_SIZE;
    let mut buf = vec![0u8; chunk_size];
    let mut pos: u64 = 0;
    loop {
        let n = read_full_chunk(&mut file, &mut buf)?;
        if n == 0 {
            break;
        }
        if n % M2TS_PACKET_SIZE != 0 {
            bail!(
                "{} is not a BDAV stream (length is not 192 x n)",
                path.display()
            );
        }
        let needle = [0x47, 0x40 | (pmt_pid >> 8) as u8, (pmt_pid & 0xFF) as u8];
        let mut start = 0usize;
        while start + 3 <= n {
            let Some(rel) = buf[start..n].windows(3).position(|w| w == needle) else {
                break;
            };
            let i = start + rel;
            let pkt_start = i.saturating_sub(4);
            if pkt_start % M2TS_PACKET_SIZE == 0 && pkt_start + M2TS_PACKET_SIZE <= n {
                let mut pkt = buf[pkt_start..pkt_start + M2TS_PACKET_SIZE].to_vec();
                if retype(&mut pkt, types)
                    .with_context(|| format!("{}: malformed PMT packet", path.display()))?
                {
                    file.seek(SeekFrom::Start(pos + pkt_start as u64))?;
                    file.write_all(&pkt)?;
                    file.seek(SeekFrom::Start(pos + n as u64))?;
                }
            }
            start = i + 1;
        }
        pos += n as u64;
    }
    Ok(())
}

fn retype(pkt: &mut [u8], types: &[(u16, u8)]) -> Result<bool> {
    let p = 4;
    let afc = (pkt[p + 3] >> 4) & 3;
    let (payload, _) = adaptation_payload_start(pkt, p, afc)?;
    let Some((q, section_end)) = psi_section_bounds(pkt, payload, p + TS_PACKET_SIZE)? else {
        return Ok(false);
    };
    if pkt[q] != 0x02 {
        return Ok(false);
    }
    let end = section_end - 4;
    if q + 12 > end {
        bail!("PMT section is too short");
    }
    let mut e = q + 12 + (((pkt[q + 10] & 0x0F) as usize) << 8 | pkt[q + 11] as usize);
    if e > end {
        bail!("PMT program-info loop exceeds section");
    }
    let mut changed = false;
    while e + 5 <= end {
        let pid = (((pkt[e + 1] & 0x1F) as u16) << 8) | pkt[e + 2] as u16;
        let es_len = (((pkt[e + 3] & 0x0F) as usize) << 8) | pkt[e + 4] as usize;
        let desc_end = e
            .checked_add(5 + es_len)
            .ok_or_else(|| anyhow::anyhow!("PMT ES loop overflow"))?;
        if desc_end > end {
            bail!("PMT ES descriptor loop exceeds section");
        }
        if let Some((_, ty)) = types.iter().find(|(p, _)| *p == pid) {
            if pkt[e] != *ty {
                pkt[e] = *ty;
                changed = true;
            }
        }
        e = desc_end;
    }
    if changed {
        let crc = crc32_mpeg(&pkt[q..end]);
        pkt[end..end + 4].copy_from_slice(&crc.to_be_bytes());
    }
    Ok(changed)
}

/// Build a private_stream_1 PES packet (stream_id 0xBD) carrying one IG
/// segment payload with the same PES header layout FFmpeg emits for menu IG.
fn build_ig_pes(payload: &[u8], pts: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(14 + payload.len());
    out.extend_from_slice(&[0x00, 0x00, 0x01, 0xBD]);
    let plen = payload.len() + 8;
    let plen16 = if plen > 0xFFFF { 0 } else { plen as u16 };
    out.extend_from_slice(&plen16.to_be_bytes());
    out.extend_from_slice(&[0x84, 0x80, 0x05]);
    let mut pts_bytes = [0u8; 5];
    write_pts(&mut pts_bytes, pts);
    out.extend_from_slice(&pts_bytes);
    out.extend_from_slice(payload);
    out
}

/// Packetize one PES into 188-byte TS packets (PUSI on the first packet).
fn packetize_pes(pid: u16, cc: &mut u8, pes: &[u8]) -> Vec<[u8; 188]> {
    let mut packets = Vec::new();
    let mut offset = 0usize;
    while offset < pes.len() {
        let chunk = (pes.len() - offset).min(184);
        let mut ts = [0xFFu8; 188];
        ts[0] = 0x47;
        ts[1] = ((pid >> 8) as u8 & 0x1F) | if offset == 0 { 0x40 } else { 0 };
        ts[2] = pid as u8;
        let cur_cc = *cc;
        *cc = (*cc + 1) & 0x0F;
        if chunk == 184 {
            ts[3] = 0x10 | cur_cc;
            ts[4..4 + chunk].copy_from_slice(&pes[offset..offset + chunk]);
        } else {
            ts[3] = 0x30 | cur_cc;
            let aflen = (183 - chunk) as u8;
            ts[4] = aflen;
            if aflen > 0 {
                ts[5] = 0x00;
            }
            let data_pos = 5 + aflen as usize;
            ts[data_pos..data_pos + chunk].copy_from_slice(&pes[offset..offset + chunk]);
        }
        packets.push(ts);
        offset += chunk;
    }
    packets
}

fn add_es_to_pmt_section(section: &[u8], pid: u16, stream_type: u8) -> Option<(Vec<u8>, bool)> {
    if section.len() < 16 || section[0] != 0x02 {
        return None;
    }
    let program_info_len = (((section[10] & 0x0F) as usize) << 8) | section[11] as usize;
    let es_start = 12 + program_info_len;
    let es_end = section.len() - 4;
    if es_start > es_end {
        return None;
    }
    let mut e = es_start;
    while e + 5 <= es_end {
        let es_pid = (((section[e + 1] & 0x1F) as u16) << 8) | section[e + 2] as u16;
        let es_len = (((section[e + 3] & 0x0F) as usize) << 8) | section[e + 4] as usize;
        if es_pid == pid {
            return Some((section.to_vec(), false));
        }
        let next = e + 5 + es_len;
        if next > es_end {
            return None;
        }
        e = next;
    }
    if e != es_end {
        return None;
    }
    let mut out = Vec::with_capacity(section.len() + 5);
    out.extend_from_slice(&section[..es_end]);
    out.push(stream_type);
    out.push(0xE0 | ((pid >> 8) as u8 & 0x1F));
    out.push(pid as u8);
    out.push(0xF0);
    out.push(0);
    let new_len = out.len() + 4 - 3;
    out[1] = (out[1] & 0xF0) | ((new_len >> 8) as u8 & 0x0F);
    out[2] = new_len as u8;
    let crc = crc32_mpeg(&out);
    out.extend_from_slice(&crc.to_be_bytes());
    Some((out, true))
}

/// Add an ES entry to a PMT packet. Returns `Ok(true)` when the packet was a
/// patched PMT (or already contained the requested PID).
fn patch_pmt_packet(ts: &mut [u8; 188], pid: u16, stream_type: u8) -> Result<bool> {
    if ts[0] != 0x47 || ts[1] & 0x40 == 0 {
        return Ok(false);
    }
    let afc = (ts[3] >> 4) & 3;
    let (payload, _) = adaptation_payload_start(ts, 0, afc)?;
    let Some((section_start, section_end)) = psi_section_bounds(ts, payload, 188)? else {
        return Ok(false);
    };
    if ts[section_start] != 0x02 {
        return Ok(false);
    }
    let Some((new_section, changed)) =
        add_es_to_pmt_section(&ts[section_start..section_end], pid, stream_type)
    else {
        bail!("could not add IG stream to PMT");
    };
    if !changed {
        return Ok(true);
    }
    let new_end = section_start + new_section.len();
    if new_end > 188 {
        bail!("PMT section too large after adding IG stream");
    }
    ts[section_start..new_end].copy_from_slice(&new_section);
    ts[new_end..188].fill(0xFF);
    Ok(true)
}

/// Mux a generated IG stream into an existing movie M2TS as PID `pid`
/// (stream type 0x91): add the ES entry to every PMT and insert one PES per
/// IG segment immediately after the first PMT packet. The clip must be
/// rescanned afterward because packet positions shift.
pub fn inject_ig_stream(
    path: &Path,
    ig_raw: &[u8],
    base_pts: u64,
    pmt_pid: u16,
    pid: u16,
) -> Result<()> {
    let payloads = crate::popup::ig_segment_payloads(ig_raw)?;
    if payloads.is_empty() {
        bail!("IG stream has no segments");
    }
    let mut ig_packets: Vec<[u8; 192]> = Vec::new();
    let mut cc = 0u8;
    for (i, payload) in payloads.iter().enumerate() {
        let pes = build_ig_pes(payload, base_pts.saturating_add(i as u64 * 2));
        for ts in packetize_pes(pid, &mut cc, &pes) {
            let mut packet = [0u8; 192];
            packet[4..].copy_from_slice(&ts);
            ig_packets.push(packet);
        }
    }

    let total_len = std::fs::metadata(path)?.len();
    if total_len == 0 || total_len % 192 != 0 {
        bail!(
            "{} is not a BDAV stream (length is not 192 x n)",
            path.display()
        );
    }
    let mut input = std::fs::File::open(path)?;
    let mut prefix = [0u8; 4];
    input.read_exact(&mut prefix)?;
    input.seek(SeekFrom::Start(0))?;
    let tmp = {
        let mut os = path.as_os_str().to_os_string();
        os.push(".igtmp");
        PathBuf::from(os)
    };
    let _ = std::fs::remove_file(&tmp);
    let result = (|| -> Result<()> {
        let out_file = std::fs::File::create(&tmp)?;
        let mut out = BufWriter::with_capacity(1 << 20, out_file);
        let chunk_size = 192 * 16384;
        let mut buf = vec![0u8; chunk_size];
        let mut pos = 0u64;
        let mut inserted = false;
        let mut patched = false;
        while pos < total_len {
            let n = ((total_len - pos) as usize).min(chunk_size);
            input.read_exact(&mut buf[..n])?;
            for off in (0..n).step_by(192) {
                let mut ts = [0u8; 188];
                ts.copy_from_slice(&buf[off + 4..off + 192]);
                let b1 = ts[1];
                let pid_now = ((b1 & 0x1F) as u16) << 8 | ts[2] as u16;
                if pid_now == pmt_pid {
                    if patch_pmt_packet(&mut ts, pid, 0x91)? {
                        patched = true;
                        out.write_all(&buf[off..off + 4])?;
                        out.write_all(&ts)?;
                        if !inserted {
                            for packet in &mut ig_packets {
                                packet[..4].copy_from_slice(&prefix);
                                out.write_all(packet)?;
                            }
                            inserted = true;
                        }
                        continue;
                    }
                }
                out.write_all(&buf[off..off + 192])?;
            }
            pos += n as u64;
        }
        out.flush()?;
        if !patched {
            bail!(
                "{}: could not find PMT packet {pmt_pid:#06x}",
                path.display()
            );
        }
        Ok(())
    })();
    if let Err(err) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    replace_file_transactional(&tmp, path)
        .with_context(|| format!("could not install IG stream into {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m2ts_packet(pid: u16, pusi: bool, afc: u8, body: &[u8]) -> [u8; 192] {
        let mut pkt = [0xFFu8; 192];
        pkt[..4].copy_from_slice(&[0, 0, 0, 0]);
        pkt[4] = 0x47;
        pkt[5] = (pid >> 8) as u8 | if pusi { 0x40 } else { 0 };
        pkt[6] = pid as u8;
        pkt[7] = afc << 4;
        pkt[8..8 + body.len()].copy_from_slice(body);
        pkt
    }

    #[test]
    fn scan_reads_pcr_from_adaptation_only_packet() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.m2ts");
        let mut pcr = vec![0u8; 8];
        pcr[0] = 183;
        pcr[1] = 0x10;
        let mut pes = vec![0x01, 0x40];
        pes.extend_from_slice(&[0, 0, 1, 0xE0, 0, 0, 0x80, 0x80, 5]);
        let pts = 90_000u64;
        pes.extend_from_slice(&[
            0x21 | (((pts >> 30) & 7) << 1) as u8,
            (pts >> 22) as u8,
            0x01 | (((pts >> 15) & 0x7F) << 1) as u8,
            (pts >> 7) as u8,
            0x01 | ((pts & 0x7F) << 1) as u8,
        ]);
        let mut all = Vec::new();
        all.extend_from_slice(&m2ts_packet(0x1001, false, 2, &pcr));
        all.extend_from_slice(&m2ts_packet(VIDEO_PID_FOR_TEST, true, 3, &pes));
        std::fs::write(&path, all).unwrap();

        let scan = scan(&path, VIDEO_PID_FOR_TEST).unwrap();
        assert_eq!(scan.pcr_pid, 0x1001);
        assert_eq!(scan.first_pts, pts);
        assert_eq!(scan.entries.len(), 1);
    }

    #[test]
    fn fix_separate_pcr_uses_bluray_lead() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.m2ts");
        let mut pcr = vec![0u8; 8];
        pcr[0] = 183;
        pcr[1] = 0x10;
        let pts = 90_000u64;
        let mut pes = vec![0x01, 0x40];
        pes.extend_from_slice(&[0, 0, 1, 0xE0, 0, 0, 0x80, 0x80, 5]);
        let mut encoded = [0u8; 5];
        write_pts(&mut encoded, pts);
        pes.extend_from_slice(&encoded);
        let mut all = Vec::new();
        all.extend_from_slice(&m2ts_packet(0x1001, false, 2, &pcr));
        all.extend_from_slice(&m2ts_packet(VIDEO_PID_FOR_TEST, true, 3, &pes));
        std::fs::write(&path, all).unwrap();

        fix_separate_pcr(&path, VIDEO_PID_FOR_TEST, 0x1001).unwrap();

        let out = std::fs::read(&path).unwrap();
        let x = &out[10..16];
        let base = ((x[0] as u64) << 25)
            | ((x[1] as u64) << 17)
            | ((x[2] as u64) << 9)
            | ((x[3] as u64) << 1)
            | ((x[4] as u64) >> 7);
        assert_eq!(base, pts - 2_700);
    }

    const VIDEO_PID_FOR_TEST: u16 = 0x1011;

    fn sample_dts_core() -> Vec<u8> {
        let mut core = vec![0u8; 2012];
        core[..12].copy_from_slice(&[
            0x7f, 0xfe, 0x80, 0x01, 0xfc, 0x3c, 0x7d, 0xb0, 0xb7, 0x00, 0x09, 0x3b,
        ]);
        core
    }

    fn sample_exss() -> Vec<u8> {
        let mut exss = vec![0u8; 860];
        exss[..9].copy_from_slice(&[0x64, 0x58, 0x20, 0x25, 0x00, 0x03, 0xe0, 0x6b, 0x78]);
        exss
    }

    fn make_pes_packets(pid: u16, stream_id: u8, pts: u64, payload: &[u8]) -> Vec<u8> {
        let mut pes = Vec::new();
        pes.extend_from_slice(&[0, 0, 1, stream_id]);
        let plen = payload.len() + 8;
        pes.extend_from_slice(&(plen as u16).to_be_bytes());
        pes.extend_from_slice(&[0x80, 0x80, 5]);
        let mut p = [0u8; 5];
        write_pts(&mut p, pts);
        pes.extend_from_slice(&p);
        pes.extend_from_slice(payload);
        let mut out = Vec::new();
        let mut off = 0usize;
        let mut first = true;
        let mut cc = 0u8;
        while off < pes.len() {
            let chunk = (pes.len() - off).min(184);
            let mut pkt = [0xFFu8; 192];
            pkt[4] = 0x47;
            let mut b1 = ((pid >> 8) as u8) & 0x1F;
            if first {
                b1 |= 0x40;
            }
            pkt[5] = b1;
            pkt[6] = pid as u8;
            let data_pos;
            if chunk == 184 {
                pkt[7] = 0x10 | cc;
                data_pos = 8;
            } else {
                pkt[7] = 0x30 | cc;
                let aflen = 183 - chunk;
                pkt[8] = aflen as u8;
                if aflen > 0 {
                    pkt[9] = 0x00;
                }
                data_pos = 9 + aflen;
            }
            pkt[data_pos..data_pos + chunk].copy_from_slice(&pes[off..off + chunk]);
            out.extend_from_slice(&pkt);
            cc = (cc + 1) & 0x0F;
            off += chunk;
            first = false;
        }
        out
    }

    fn collect_pes(stream: &[u8], pid: u16) -> Vec<(u64, Vec<u8>, Vec<u8>)> {
        let mut out = Vec::new();
        let mut cur: Option<(u64, Vec<u8>, Vec<u8>)> = None;
        for off in (0..stream.len()).step_by(192) {
            let p = off + 4;
            let b1 = stream[p + 1];
            let pkt_pid = ((b1 & 0x1F) as u16) << 8 | stream[p + 2] as u16;
            if pkt_pid != pid {
                continue;
            }
            let afc = (stream[p + 3] >> 4) & 3;
            let mut q = p + 4;
            if afc & 2 != 0 {
                q += 1 + stream[q] as usize;
            }
            let payload = if afc & 1 != 0 && q < p + 188 {
                &stream[q..p + 188]
            } else {
                &[][..]
            };
            if b1 & 0x40 != 0 {
                if let Some(prev) = cur.take() {
                    out.push(prev);
                }
                let hlen = payload[8] as usize;
                let head = payload[..9 + hlen].to_vec();
                let pts = parse_pts(payload, 9).unwrap();
                cur = Some((pts, head, payload[9 + hlen..].to_vec()));
            } else if let Some((_, _, data)) = cur.as_mut() {
                data.extend_from_slice(payload);
            }
        }
        if let Some(prev) = cur.take() {
            out.push(prev);
        }
        out
    }

    #[test]
    fn write_pts_roundtrips() {
        for pts in [0u64, 90_000, 126_090, 540_000_000, (1 << 33) - 1] {
            let mut p = [0u8; 5];
            write_pts(&mut p, pts);
            assert_eq!(parse_pts(&p, 0).unwrap(), pts);
        }
    }

    #[test]
    fn splits_eac3_multi_frame_pes() {
        let make = |fill: u8| {
            let mut b = vec![fill; 8];
            b[..6].copy_from_slice(&[0x0b, 0x77, 0x00, 0x03, 0x30, 0x80]);
            b
        };
        let mut payload = make(1);
        payload.extend_from_slice(&make(2));
        let (frames, end_pts) =
            split_audio_frames(AudioRewriteKind::Eac3, &payload, 1_000).unwrap();
        assert_eq!(end_pts, 6_760);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].subtype, 0x72);
        assert_eq!(frames[0].pts, 1_000);
        assert_eq!(frames[1].pts, 3_880);
        assert_eq!(frames[0].data, &make(1)[..]);
        assert_eq!(frames[1].data, &make(2)[..]);
    }

    #[test]
    fn splits_dts_hd_core_and_exss() {
        let core = sample_dts_core();
        let exss = sample_exss();
        let mut payload = core.clone();
        payload.extend_from_slice(&exss);
        let (frames, end_pts) = split_audio_frames(AudioRewriteKind::Dts, &payload, 1_000).unwrap();
        assert_eq!(end_pts, 1_960);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].subtype, 0x71);
        assert_eq!(frames[1].subtype, 0x72);
        assert_eq!(frames[0].pts, 1_000);
        assert_eq!(frames[1].pts, 1_000);
        assert_eq!(frames[0].data, &core[..]);
        assert_eq!(frames[1].data, &exss[..]);
    }

    #[test]
    fn splits_truehd_access_units() {
        let mut au1 = vec![0u8; 10];
        au1[..2].copy_from_slice(&[0x00, 0x05]);
        let mut au2 = vec![0u8; 14];
        au2[..2].copy_from_slice(&[0x00, 0x07]);
        let mut payload = au1.clone();
        payload.extend_from_slice(&au2);
        let (frames, end_pts) =
            split_audio_frames(AudioRewriteKind::TrueHd, &payload, 2_000).unwrap();
        assert_eq!(end_pts, 2_150);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].subtype, 0x72);
        assert_eq!(frames[0].pts, 2_000);
        assert_eq!(frames[1].pts, 2_075);
        assert_eq!(frames[0].data, &au1[..]);
        assert_eq!(frames[1].data, &au2[..]);
    }

    #[test]
    fn rewrite_audio_pes_emits_bluray_audio_framing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.m2ts");
        let core = sample_dts_core();
        let exss = sample_exss();
        let mut payload = core.clone();
        payload.extend_from_slice(&exss);

        let mut input = Vec::new();
        let marker = m2ts_packet(VIDEO_PID_FOR_TEST, true, 1, &[1, 2, 3, 4]);
        input.extend_from_slice(&marker);
        input.extend_from_slice(&make_pes_packets(0x1100, 0xBD, 12_345, &payload));
        input.extend_from_slice(&marker);
        std::fs::write(&path, &input).unwrap();

        rewrite_audio_pes(
            &path,
            &[(0x1100, AudioRewriteKind::Dts)],
            &Reporter::quiet(),
            0.0,
            1.0,
        )
        .unwrap();

        let out = std::fs::read(&path).unwrap();
        assert_eq!(out.len() % 192, 0);
        assert_eq!(&out[..192], &marker);
        assert_eq!(&out[out.len() - 192..], &marker);
        let pes = collect_pes(&out, 0x1100);
        assert_eq!(pes.len(), 2);
        let (pts0, head0, data0) = &pes[0];
        let (pts1, head1, data1) = &pes[1];
        assert_eq!(*pts0, 12_345);
        assert_eq!(*pts1, 12_345);
        assert_eq!(head0[3], 0xFD);
        assert_eq!(head0[6], 0x84);
        assert_eq!(head0[7], 0x81);
        assert_eq!(head0[8], 8);
        assert_eq!(&head0[14..17], &[0x01, 0x81, 0x71]);
        assert_eq!(&head1[14..17], &[0x01, 0x81, 0x72]);
        assert_eq!(data0, &core[..]);
        assert_eq!(data1, &exss[..]);
    }

    #[test]
    fn rewrite_audio_pes_normalizes_jittered_dts_hd_pts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.m2ts");
        let core = sample_dts_core();
        let exss = sample_exss();
        let mut payload = core.clone();
        payload.extend_from_slice(&exss);

        // Container timestamps quantized to 1 ms: 10, 11, 11 ms instead of
        // the exact 10.667 ms (960 tick) DTS core frame duration.
        let mut input = Vec::new();
        for pts in [126_090u64, 126_990, 127_980] {
            input.extend_from_slice(&make_pes_packets(0x1100, 0xBD, pts, &payload));
        }
        std::fs::write(&path, &input).unwrap();

        rewrite_audio_pes(
            &path,
            &[(0x1100, AudioRewriteKind::Dts)],
            &Reporter::quiet(),
            0.0,
            1.0,
        )
        .unwrap();

        let out = std::fs::read(&path).unwrap();
        let pes = collect_pes(&out, 0x1100);
        assert_eq!(pes.len(), 6);
        let pts: Vec<u64> = pes.iter().map(|(pts, _, _)| *pts).collect();
        assert_eq!(pts, [126_090, 126_090, 127_050, 127_050, 128_010, 128_010]);
    }

    #[test]
    fn parse_pts_rejects_out_of_bounds_and_short_pes_headers() {
        assert!(parse_pts(&[0u8; 4], 0).is_err());
        assert!(parse_pts(&[0u8; 5], 1).is_err());
        assert!(parse_pts(&[0u8; 5], 0).is_ok());

        let mut pkt = [0u8; 192];
        pkt[4] = 0x47;
        pkt[5] = 0x40 | (VIDEO_PID_FOR_TEST >> 8) as u8;
        pkt[6] = VIDEO_PID_FOR_TEST as u8;
        pkt[7] = 0x10;
        pkt[8..11].copy_from_slice(&[0, 0, 1]);
        pkt[11] = 0xE0;
        pkt[12] = 0;
        pkt[13] = 0;
        pkt[14] = 0x80; // PES byte 6
        pkt[15] = 0x80; // PES flags, PTS only
        pkt[16] = 4; // header length < 5
        let err = parse_pes_timestamps(&pkt, 8, 8 + TS_PACKET_SIZE).unwrap_err();
        assert!(err.to_string().contains("too short for PTS"));

        pkt[15] = 0xC0; // PTS + DTS
        pkt[16] = 9; // header length < 10
        let err = parse_pes_timestamps(&pkt, 8, 8 + TS_PACKET_SIZE).unwrap_err();
        assert!(err.to_string().contains("too short for PTS+DTS"));

        pkt[15] = 0x80;
        pkt[16] = 5;
        pkt[17..22].copy_from_slice(&[0x21, 0, 1, 0, 1]);
        let parsed = parse_pes_timestamps(&pkt, 8, 8 + TS_PACKET_SIZE)
            .unwrap()
            .unwrap();
        assert_eq!(parsed.1, None);
    }

    #[test]
    fn scan_rejects_corrupt_adaptation_and_pes_headers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.m2ts");
        let mut bad_adapt = vec![0xFFu8; 192];
        bad_adapt[..4].copy_from_slice(&[0, 0, 0, 0]);
        bad_adapt[4] = 0x47;
        bad_adapt[5] = 0x40 | (VIDEO_PID_FOR_TEST >> 8) as u8;
        bad_adapt[6] = VIDEO_PID_FOR_TEST as u8;
        bad_adapt[7] = 0x30;
        bad_adapt[8] = 190; // > 183
        std::fs::write(&path, &bad_adapt).unwrap();
        assert!(scan(&path, VIDEO_PID_FOR_TEST).is_err());

        let mut bad_pes = vec![0u8; 192];
        bad_pes[..4].copy_from_slice(&[0, 0, 0, 0]);
        bad_pes[4] = 0x47;
        bad_pes[5] = 0x40 | (VIDEO_PID_FOR_TEST >> 8) as u8;
        bad_pes[6] = VIDEO_PID_FOR_TEST as u8;
        bad_pes[7] = 0x10;
        bad_pes[8..11].copy_from_slice(&[0, 0, 1]);
        bad_pes[11] = 0xE0;
        bad_pes[12] = 0;
        bad_pes[13] = 0;
        bad_pes[14] = 0x80;
        bad_pes[15] = 0x80; // PES flags, PTS present
        bad_pes[16] = 3; // PTS header length < 5
        std::fs::write(&path, &bad_pes).unwrap();
        let err = scan(&path, VIDEO_PID_FOR_TEST).unwrap_err();
        assert!(format!("{err:#}").contains("too short for PTS"));
    }

    struct ChunkedFile<'a> {
        data: &'a [u8],
        pos: usize,
        max_chunk: usize,
    }

    impl Read for ChunkedFile<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.pos >= self.data.len() || buf.is_empty() {
                return Ok(0);
            }
            let n = self
                .max_chunk
                .min(buf.len())
                .min(self.data.len() - self.pos);
            buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
            self.pos += n;
            Ok(n)
        }
    }

    #[test]
    fn partial_read_chunks_and_scan_complete_successfully() {
        let data = vec![0u8; 7];
        let mut reader = ChunkedFile {
            data: &data,
            pos: 0,
            max_chunk: 3,
        };
        let mut out = [0u8; 7];
        assert_eq!(read_full_chunk(&mut reader, &mut out).unwrap(), 7);
        assert_eq!(out, data.as_slice());
        assert_eq!(read_full_chunk(&mut reader, &mut out).unwrap(), 0);

        let mut pcr = vec![0u8; 8];
        pcr[0] = 183;
        pcr[1] = 0x10;
        let pts = 90_000u64;
        let mut pes = vec![0x01, 0x40];
        pes.extend_from_slice(&[0, 0, 1, 0xE0, 0, 0, 0x80, 0x80, 5]);
        let mut encoded = [0u8; 5];
        write_pts(&mut encoded, pts);
        pes.extend_from_slice(&encoded);
        let mut all = Vec::new();
        all.extend_from_slice(&m2ts_packet(0x1001, false, 2, &pcr));
        all.extend_from_slice(&m2ts_packet(VIDEO_PID_FOR_TEST, true, 3, &pes));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chunked.m2ts");
        let mut chunked = ChunkedFile {
            data: &all,
            pos: 0,
            max_chunk: 17,
        };
        let scan = scan_reader(&mut chunked, &path, VIDEO_PID_FOR_TEST).unwrap();
        assert_eq!(scan.first_pts, pts);
        assert_eq!(scan.entries.len(), 1);
    }

    #[test]
    fn transactional_m2t_replace_restores_old_file_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.m2ts");
        let tmp = dir.path().join("clip.m2ts.audiotmp");
        let bak = dir.path().join("clip.m2ts.bak");
        std::fs::write(&path, b"old clip").unwrap();
        std::fs::write(&tmp, b"new clip").unwrap();
        let mut calls = 0usize;
        let result = replace_file_transactional_with(&tmp, &path, &mut |from, to| {
            calls += 1;
            if calls == 2 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "simulated locked clip",
                ));
            }
            std::fs::rename(from, to)
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"old clip");
        assert!(!tmp.exists());
        assert!(!bak.exists());
    }

    #[test]
    fn injects_ig_stream_and_patches_pmt() {
        let mut section = vec![
            0x02, 0xB0, 0x00, 0x00, 0x01, 0xC1, 0x00, 0x00, 0xE1, 0x01, 0xF0, 0x00,
        ];
        // Existing H.264 video ES entry (PID 0x1011).
        section.extend_from_slice(&[0x1B, 0xE0 | 0x10, 0x11, 0xF0, 0x00]);
        let section_len = section.len() + 4 - 3;
        section[1] = 0xB0 | ((section_len >> 8) as u8 & 0x0F);
        section[2] = section_len as u8;
        let crc = crc32_mpeg(&section);
        section.extend_from_slice(&crc.to_be_bytes());

        let mut pmt_ts = [0xFFu8; 188];
        pmt_ts[0] = 0x47;
        pmt_ts[1] = 0x40 | 0x01;
        pmt_ts[2] = 0x00;
        pmt_ts[3] = 0x10;
        pmt_ts[4] = 0x00;
        pmt_ts[5..5 + section.len()].copy_from_slice(&section);
        let mut pmt_packet = [0u8; 192];
        pmt_packet[4..].copy_from_slice(&pmt_ts);

        let mut video_packet = [0xFFu8; 192];
        video_packet[..4].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
        video_packet[4..8].copy_from_slice(&[0x47, 0x10, 0x11, 0x10]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("movie.m2ts");
        let mut data = Vec::new();
        data.extend_from_slice(&pmt_packet);
        data.extend_from_slice(&video_packet);
        std::fs::write(&path, &data).unwrap();

        let mut raw_ig = vec![b'P', b'G', 0, 0, 0, 0, 0, 0, 0, 0, 0x18, 0x00, 0xC8];
        raw_ig.extend(std::iter::repeat_n(0xAAu8, 200));
        inject_ig_stream(&path, &raw_ig, 90_000, 0x0100, 0x1400).unwrap();
        let out = std::fs::read(&path).unwrap();
        assert_eq!(out.len() % 192, 0);
        assert!(out.len() > data.len());
        let mut saw_ig = false;
        let mut saw_pmt = false;
        for off in (0..out.len()).step_by(192) {
            let ts = &out[off + 4..off + 192];
            let pid = ((ts[1] & 0x1F) as u16) << 8 | ts[2] as u16;
            if pid == 0x1400 {
                saw_ig = true;
                if ts[1] & 0x40 != 0 {
                    assert_eq!(&ts[4..8], &[0x00, 0x00, 0x01, 0xBD]);
                }
            }
            if pid == 0x0100 {
                saw_pmt = true;
                // PMT now carries stream type 0x91 on PID 0x1400.
                assert!(ts.windows(5).any(|w| w == [0x91, 0xF4, 0x00, 0xF0, 0x00]));
            }
        }
        assert!(saw_ig && saw_pmt);
    }
}
