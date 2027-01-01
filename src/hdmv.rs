use anyhow::{Result, bail};

use crate::m2ts::ClipScan;
use crate::media::{AUDIO_PID, IG_PID, PCR_PID, PG_PID, PMT_PID, VIDEO_PID};
use crate::project::OutputResolution;
use crate::util::{put_u16, put_u32};

pub const VERSION: &[u8; 4] = b"0200";
pub const CODING_H264: u8 = 0x1B;
pub const CODING_LPCM: u8 = 0x80;
pub const CODING_AC3: u8 = 0x81;
pub const CODING_DTS: u8 = 0x82;
pub const CODING_TRUEHD: u8 = 0x83;
pub const CODING_EAC3: u8 = 0x84;
pub const CODING_DTSHD: u8 = 0x85;
pub const CODING_DTSHD_MA: u8 = 0x86;
pub const CODING_PG: u8 = 0x90;
pub const CODING_IG: u8 = 0x91;
pub const TS_RATE: u32 = 48_000_000 / 8;

#[derive(Debug, Clone)]
pub struct AudioAttr {
    pub coding: u8,
    pub channels: u8,
    pub lang: [u8; 3],
    pub rate: u32,
    pub bit_depth: Option<u8>,
}

impl AudioAttr {
    pub fn new(coding: u8, channels: u8, lang: [u8; 3], rate: u32, bit_depth: Option<u8>) -> Self {
        Self {
            coding,
            channels,
            lang,
            rate,
            bit_depth,
        }
    }

    pub fn ac3(channels: u8) -> Self {
        Self::new(CODING_AC3, channels, *b"eng", 48_000, None)
    }

    pub fn ac3_lang(channels: u8, lang: [u8; 3]) -> Self {
        Self::new(CODING_AC3, channels, lang, 48_000, None)
    }

    pub fn und_ac3(channels: u8) -> Self {
        Self::new(CODING_AC3, channels, *b"und", 48_000, None)
    }
}

#[derive(Debug, Clone)]
pub struct VideoAttr {
    pub video_format: u8,
    pub frame_rate: u8,
}

impl VideoAttr {
    pub fn from_fps(fps: (u32, u32)) -> Result<Self> {
        Self::from_fps_resolution(fps, OutputResolution::P1080)
    }

    pub fn from_fps_resolution(fps: (u32, u32), resolution: OutputResolution) -> Result<Self> {
        match resolution {
            OutputResolution::P1080 => match fps {
                (24000, 1001) => Ok(Self {
                    video_format: 6,
                    frame_rate: 1,
                }),
                (25, 1) => Ok(Self {
                    video_format: 4,
                    frame_rate: 3,
                }),
                (30000, 1001) => Ok(Self {
                    video_format: 4,
                    frame_rate: 4,
                }),
                (24, 1) => Ok(Self {
                    video_format: 6,
                    frame_rate: 2,
                }),
                _ => bail!(
                    "unsupported frame rate {}/{}; v1 supports 24000/1001, 24/1, 25/1 and 30000/1001",
                    fps.0,
                    fps.1
                ),
            },
            OutputResolution::P720 => match fps {
                (24000, 1001) => Ok(Self {
                    video_format: 5,
                    frame_rate: 1,
                }),
                (24, 1) => Ok(Self {
                    video_format: 5,
                    frame_rate: 2,
                }),
                (25, 1) => Ok(Self {
                    video_format: 5,
                    frame_rate: 3,
                }),
                (30000, 1001) => Ok(Self {
                    video_format: 5,
                    frame_rate: 4,
                }),
                _ => bail!(
                    "unsupported frame rate {}/{}; v1 supports 24000/1001, 24/1, 25/1 and 30000/1001",
                    fps.0,
                    fps.1
                ),
            },
        }
    }
}

/// A preloaded IG sub-path clip (MPLS SubPath_type=3) for a pop-up menu.
#[derive(Debug, Clone)]
pub struct IgSubPath {
    pub subpath_id: u8,
    pub subclip_id: u8,
    pub clip: String,
    pub in_time: u32,
    pub out_time: u32,
}

#[derive(Debug, Clone)]
pub struct PlayItem {
    pub clip: String,
    pub in_time: u32,
    pub out_time: u32,
    pub video: VideoAttr,
    pub audio: Vec<AudioAttr>,
    pub pg: Vec<[u8; 3]>,
    pub ig: bool,
    /// When set, the STN IG entry references this sub-path/sub-clip instead
    /// of an IG stream multiplexed into the PlayItem clip.
    pub ig_subpath: Option<IgSubPath>,
    pub still_mode: u8,
    pub still_time: u16,
    pub uo: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct Mark {
    pub item: u16,
    pub time: u32,
}

pub fn chapter_marks(chapters: &[f64], scan: &ClipScan) -> Vec<u32> {
    let mut marks = vec![(scan.first_pts / 2) as u32];
    let keys: Vec<u64> = scan.entries.iter().map(|e| e.pts).collect();
    for t in chapters.iter().copied().filter(|t| *t > 0.0) {
        let want = scan.first_pts + (t * 90_000.0).round() as u64;
        if let Some(near) = keys
            .iter()
            .min_by_key(|k| (**k as i128 - want as i128).abs())
        {
            let value = (*near / 2) as u32;
            if value > *marks.last().unwrap() {
                marks.push(value);
            }
        }
    }
    marks
}

pub fn mpls(items: &[PlayItem], marks: &[Mark], uo: u64) -> Vec<u8> {
    let mut app = Vec::new();
    put_u32(&mut app, 14);
    app.extend_from_slice(&[0, 1]);
    put_u16(&mut app, 0);
    app.extend_from_slice(&uo.to_be_bytes());
    put_u16(&mut app, 0);

    let mut body = Vec::new();
    for item in items {
        let mut stn = Vec::new();
        put_u16(&mut stn, 0);
        stn.extend_from_slice(&[
            1,
            item.audio.len() as u8,
            item.pg.len() as u8,
            if item.ig { 1 } else { 0 },
            0,
            0,
            0,
            0,
        ]);
        stn.extend_from_slice(&[0u8; 4]);
        let entry = |pid: u16| {
            let mut out = vec![1u8];
            out.extend_from_slice(&pid.to_be_bytes());
            out.extend_from_slice(&[0u8; 6]);
            out
        };
        let video_entry = entry(VIDEO_PID);
        stn.push(video_entry.len() as u8);
        stn.extend_from_slice(&video_entry);
        stn.push(5);
        stn.extend_from_slice(&[
            CODING_H264,
            item.video.video_format << 4 | item.video.frame_rate,
            0,
            0,
            0,
        ]);
        for (k, audio) in item.audio.iter().enumerate() {
            let e = entry(AUDIO_PID + k as u16);
            stn.push(e.len() as u8);
            stn.extend_from_slice(&e);
            stn.push(5);
            stn.push(audio.coding);
            stn.push(audio_format(audio));
            stn.extend_from_slice(&audio.lang);
        }
        for (k, lang) in item.pg.iter().enumerate() {
            let e = entry(PG_PID + k as u16);
            stn.push(e.len() as u8);
            stn.extend_from_slice(&e);
            stn.push(5);
            stn.push(CODING_PG);
            stn.extend_from_slice(lang);
            stn.push(0);
        }
        if item.ig {
            let e = if let Some(sp) = &item.ig_subpath {
                // stream_entry type 2: stream lives in a SubPath clip.
                let mut out = vec![2u8, sp.subpath_id, sp.subclip_id];
                out.extend_from_slice(&IG_PID.to_be_bytes());
                out.extend_from_slice(&[0u8; 4]);
                out
            } else {
                entry(IG_PID)
            };
            stn.push(e.len() as u8);
            stn.extend_from_slice(&e);
            stn.push(5);
            stn.push(CODING_IG);
            stn.extend_from_slice(b"und");
            stn.push(0);
        }
        let mut item_data = Vec::new();
        item_data.extend_from_slice(item.clip.as_bytes());
        item_data.extend_from_slice(b"M2TS");
        put_u16(&mut item_data, 1);
        item_data.push(0);
        put_u32(&mut item_data, item.in_time);
        put_u32(&mut item_data, item.out_time);
        item_data.extend_from_slice(&item.uo.to_be_bytes());
        item_data.push(0);
        item_data.push(item.still_mode);
        put_u16(&mut item_data, item.still_time);
        put_u16(&mut item_data, stn.len() as u16);
        item_data.extend_from_slice(&stn);
        put_u16(&mut body, item_data.len() as u16);
        body.extend_from_slice(&item_data);
    }
    // Deduplicate IG sub-paths by subpath_id.
    let mut subpaths: Vec<&IgSubPath> = Vec::new();
    for item in items {
        if let Some(sp) = &item.ig_subpath {
            if !subpaths
                .iter()
                .any(|known| known.subpath_id == sp.subpath_id)
            {
                subpaths.push(sp);
            }
        }
    }
    let mut playlist = Vec::new();
    put_u16(&mut playlist, 0);
    put_u16(&mut playlist, items.len() as u16);
    put_u16(&mut playlist, subpaths.len() as u16);
    playlist.extend_from_slice(&body);
    for sp in subpaths {
        playlist.extend_from_slice(&subpath_bytes(sp));
    }
    let mut playlist_len = Vec::new();
    put_u32(&mut playlist_len, playlist.len() as u32);
    playlist_len.extend_from_slice(&playlist);

    let mut mark_data = Vec::new();
    put_u16(&mut mark_data, marks.len() as u16);
    for mark in marks {
        mark_data.push(0);
        mark_data.push(1);
        put_u16(&mut mark_data, mark.item);
        put_u32(&mut mark_data, mark.time);
        put_u16(&mut mark_data, 0xFFFF);
        put_u32(&mut mark_data, 0);
    }
    let mut mark_len = Vec::new();
    put_u32(&mut mark_len, mark_data.len() as u32);
    mark_len.extend_from_slice(&mark_data);

    let list_pos = 40 + app.len() as u32;
    let mark_pos = list_pos + playlist_len.len() as u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"MPLS");
    out.extend_from_slice(VERSION);
    put_u32(&mut out, list_pos);
    put_u32(&mut out, mark_pos);
    put_u32(&mut out, 0);
    out.extend_from_slice(&[0u8; 20]);
    out.extend_from_slice(&app);
    out.extend_from_slice(&playlist_len);
    out.extend_from_slice(&mark_len);
    out
}

fn subpath_bytes(sp: &IgSubPath) -> Vec<u8> {
    debug_assert_eq!(sp.clip.len(), 5);
    let mut body = Vec::new();
    body.push(0); // reserved
    body.push(3); // SubPath_type: Interactive Graphics presentation menu
    body.extend_from_slice(&[0, 0]); // reserved 15 bits + is_repeat_SubPath=0
    body.push(0); // reserved
    body.push(1); // number_of_SubPlayItems
    let mut item = Vec::new();
    item.extend_from_slice(sp.clip.as_bytes());
    item.extend_from_slice(b"M2TS");
    // reserved 27 bits, connection_condition=1, is_multi_Clip_entries=0
    item.extend_from_slice(&[0, 0, 0, 2]);
    item.push(0); // ref_to_STC_id
    item.extend_from_slice(&sp.in_time.to_be_bytes());
    item.extend_from_slice(&sp.out_time.to_be_bytes());
    item.extend_from_slice(&0u16.to_be_bytes()); // sync_PlayItem_id (unused)
    item.extend_from_slice(&0u32.to_be_bytes()); // sync_start_PTS (unused)
    body.extend_from_slice(&(item.len() as u16).to_be_bytes());
    body.extend_from_slice(&item);
    let mut out = Vec::new();
    put_u32(&mut out, body.len() as u32);
    out.extend_from_slice(&body);
    out
}

fn audio_format(audio: &AudioAttr) -> u8 {
    presentation_type(audio.channels) << 4 | rate_code(audio.coding, audio.rate).unwrap_or(1)
}

pub fn presentation_type(channels: u8) -> u8 {
    match channels {
        0 | 1 => 1,
        2 => 3,
        _ => 6,
    }
}

pub fn rate_code(coding: u8, rate: u32) -> Result<u8> {
    if matches!(coding, CODING_DTSHD | CODING_DTSHD_MA) {
        match rate {
            48_000 => return Ok(1),
            96_000 => return Ok(14),
            192_000 => return Ok(12),
            _ => {}
        }
    }
    match rate {
        48_000 => Ok(1),
        96_000 => Ok(4),
        192_000 => Ok(5),
        _ => bail!("unsupported Blu-ray audio sample rate {rate} Hz"),
    }
}

pub fn clpi(
    scan: &ClipScan,
    video: &VideoAttr,
    audio: &[AudioAttr],
    pg: &[[u8; 3]],
    ig: bool,
) -> Vec<u8> {
    let isrc = [b'0'; 12];
    let mut streams = Vec::new();
    put_u16(&mut streams, VIDEO_PID);
    let mut coding = vec![
        CODING_H264,
        video.video_format << 4 | video.frame_rate,
        3 << 4,
        0,
        0,
    ];
    coding.extend_from_slice(&isrc);
    coding.extend_from_slice(&[0u8; 4]);
    streams.push(coding.len() as u8);
    streams.extend_from_slice(&coding);
    for (k, track) in audio.iter().enumerate() {
        put_u16(&mut streams, AUDIO_PID + k as u16);
        let mut coding = vec![track.coding, audio_format(track)];
        coding.extend_from_slice(&track.lang);
        coding.extend_from_slice(&isrc);
        coding.extend_from_slice(&[0u8; 4]);
        streams.push(coding.len() as u8);
        streams.extend_from_slice(&coding);
    }
    for (k, lang) in pg.iter().enumerate() {
        put_u16(&mut streams, PG_PID + k as u16);
        let mut coding = vec![CODING_PG];
        coding.extend_from_slice(lang);
        coding.push(0);
        coding.extend_from_slice(&isrc);
        coding.extend_from_slice(&[0u8; 4]);
        streams.push(coding.len() as u8);
        streams.extend_from_slice(&coding);
    }
    if ig {
        put_u16(&mut streams, IG_PID);
        let mut coding = vec![CODING_IG];
        coding.extend_from_slice(b"und");
        coding.push(0);
        coding.extend_from_slice(&isrc);
        coding.extend_from_slice(&[0u8; 4]);
        streams.push(coding.len() as u8);
        streams.extend_from_slice(&coding);
    }
    let mut cpi_body = Vec::new();
    put_u16(&mut cpi_body, 1);
    cpi_body.extend_from_slice(&ep_map(scan));
    let stream_count = 1 + audio.len() as u8 + pg.len() as u8 + if ig { 1 } else { 0 };
    clpi_document(
        1,
        scan.packets,
        scan.pcr_pid,
        scan.first_pts,
        scan.end_pts,
        stream_count,
        &streams,
        Some(&cpi_body),
    )
}

/// CLPI for a preloaded IG pop-up sub-clip (`application_type = 5`).
/// The clip has one program carrying only the IG stream. The CPI EP_map has
/// one entry (EP_stream_type=7, IG) at the first ICS packet, as required for
/// out-of-mux IG streams.
pub fn clpi_ig_subclip(packets: u32, ics_spn: u32, ics_pts: u64, end_pts: u64) -> Vec<u8> {
    let isrc = [b'0'; 12];
    let mut streams = Vec::new();
    put_u16(&mut streams, IG_PID);
    let mut coding = vec![CODING_IG];
    coding.extend_from_slice(b"und");
    coding.push(0);
    coding.extend_from_slice(&isrc);
    coding.extend_from_slice(&[0u8; 4]);
    streams.push(coding.len() as u8);
    streams.extend_from_slice(&coding);

    // CPI = CPI_type 1 + EP_map with a single IG stream entry.
    let mut table = Vec::new();
    let coarse_pts = ((ics_pts >> 19) & 0x3FFF) as u32;
    put_u32(&mut table, coarse_pts); // ref_to_EP_fine_id = 0
    put_u32(&mut table, ics_spn);
    let fine = (((ics_pts >> 9) & 0x7FF) as u32) << 17 | (ics_spn & 0x1FFFF);
    let mut one = Vec::new();
    put_u32(&mut one, 4 + table.len() as u32);
    one.extend_from_slice(&table);
    put_u32(&mut one, fine);
    let counts: u64 = (7u64 << 34) | (1u64 << 18) | 1;
    let mut head = Vec::new();
    head.extend_from_slice(&[0, 1]); // reserved, number_of_stream_PID_entries
    put_u16(&mut head, IG_PID);
    head.extend_from_slice(&counts.to_be_bytes()[2..8]);
    put_u32(&mut head, 2 + 2 + 6 + 4);
    head.extend_from_slice(&one);
    let mut cpi_body = Vec::new();
    put_u16(&mut cpi_body, 1); // CPI_type = EP_map
    cpi_body.extend_from_slice(&head);

    clpi_document(
        5,
        packets,
        PCR_PID,
        0,
        end_pts,
        1,
        &streams,
        Some(&cpi_body),
    )
}

#[allow(clippy::too_many_arguments)]
fn clpi_document(
    application_type: u8,
    packets: u32,
    pcr_pid: u16,
    first_pts: u64,
    end_pts: u64,
    stream_count: u8,
    streams: &[u8],
    cpi_body: Option<&[u8]>,
) -> Vec<u8> {
    let ts_type = {
        let mut v = vec![0x80];
        v.extend_from_slice(b"HDMV");
        v.extend_from_slice(&[0u8; 9]);
        v.extend_from_slice(&[0u8; 16]);
        v
    };
    let mut info = Vec::new();
    put_u16(&mut info, 0);
    info.push(1);
    info.push(application_type);
    put_u32(&mut info, 0);
    put_u32(&mut info, TS_RATE);
    put_u32(&mut info, packets);
    info.extend_from_slice(&[0u8; 128]);
    put_u16(&mut info, ts_type.len() as u16);
    info.extend_from_slice(&ts_type);
    let mut info_len = Vec::new();
    put_u32(&mut info_len, info.len() as u32);
    info_len.extend_from_slice(&info);

    let mut seq = Vec::new();
    seq.push(0);
    seq.push(1);
    put_u32(&mut seq, 0);
    seq.push(1);
    seq.push(0);
    put_u16(&mut seq, pcr_pid);
    put_u32(&mut seq, 0);
    put_u32(&mut seq, (first_pts / 2) as u32);
    put_u32(&mut seq, (end_pts / 2) as u32);
    let mut seq_len = Vec::new();
    put_u32(&mut seq_len, seq.len() as u32);
    seq_len.extend_from_slice(&seq);

    let mut prog = Vec::new();
    prog.push(0);
    prog.push(1);
    put_u32(&mut prog, 0);
    put_u16(&mut prog, PMT_PID);
    prog.push(stream_count);
    prog.push(0);
    prog.extend_from_slice(streams);
    let mut prog_len = Vec::new();
    put_u32(&mut prog_len, prog.len() as u32);
    prog_len.extend_from_slice(&prog);

    let mut cpi_len = Vec::new();
    put_u32(&mut cpi_len, cpi_body.map_or(0, |b| b.len() as u32));
    if let Some(body) = cpi_body {
        cpi_len.extend_from_slice(body);
    }

    let parts = [info_len, seq_len, prog_len, cpi_len, {
        let mut v = Vec::new();
        put_u32(&mut v, 0);
        v
    }];
    let mut offsets = Vec::new();
    let mut body = Vec::new();
    let mut pos = 40u32;
    for part in parts {
        offsets.push(pos);
        let mut padded = part;
        while padded.len() % 4 != 0 {
            padded.push(0);
        }
        body.extend_from_slice(&padded);
        pos += padded.len() as u32;
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"HDMV");
    out.extend_from_slice(VERSION);
    put_u32(&mut out, offsets[1]);
    put_u32(&mut out, offsets[2]);
    put_u32(&mut out, offsets[3]);
    put_u32(&mut out, offsets[4]);
    put_u32(&mut out, 0);
    out.extend_from_slice(&[0u8; 12]);
    out.extend_from_slice(&body);
    out
}

fn ep_map(scan: &ClipScan) -> Vec<u8> {
    let mut coarse = Vec::new();
    let mut fine = Vec::new();
    let mut last: Option<(u64, u32)> = None;
    for (i, entry) in scan.entries.iter().enumerate() {
        let key = (entry.pts >> 19, entry.spn & 0xFFFE_0000);
        if last != Some(key) {
            coarse.push((i as u32, (entry.pts >> 19) as u16 & 0x3FFF, entry.spn));
            last = Some(key);
        }
        let end = if entry.size < 131_072 {
            1
        } else if entry.size < 262_144 {
            2
        } else if entry.size < 393_216 {
            3
        } else if entry.size < 589_824 {
            4
        } else if entry.size < 917_504 {
            5
        } else if entry.size < 1_310_720 {
            6
        } else {
            7
        };
        let value = (end << 28) | (((entry.pts >> 9) & 0x7FF) << 17) as u32 | (entry.spn & 0x1FFFF);
        fine.push(value);
    }
    let mut table = Vec::new();
    for (ref_idx, cpts, cspn) in &coarse {
        put_u32(&mut table, (ref_idx << 14) | *cpts as u32);
        put_u32(&mut table, *cspn);
    }
    let fine_len = fine.len();
    let mut one = Vec::new();
    put_u32(&mut one, 4 + table.len() as u32);
    one.extend_from_slice(&table);
    for value in fine {
        put_u32(&mut one, value);
    }
    let counts: u64 = (1u64 << 34) | ((coarse.len() as u64) << 18) | fine_len as u64;
    let mut head = Vec::new();
    head.push(0);
    head.push(1);
    put_u16(&mut head, VIDEO_PID);
    head.extend_from_slice(&counts.to_be_bytes()[2..8]);
    put_u32(&mut head, 2 + 2 + 6 + 4);
    head.extend_from_slice(&one);
    head
}

pub fn index_bdmv(
    title_objects: &[u16],
    first_play: u16,
    top_menu: u16,
    video: &VideoAttr,
    interactive: &[usize],
) -> Vec<u8> {
    let mut app = Vec::new();
    put_u32(&mut app, 34);
    app.extend_from_slice(&[0, video.video_format << 4 | video.frame_rate]);
    app.extend_from_slice(&[0u8; 32]);
    let hdmv = |object: u16, playback_type: u16| {
        let mut v = Vec::new();
        put_u16(&mut v, playback_type << 14);
        put_u16(&mut v, object);
        put_u32(&mut v, 0);
        v
    };
    let mut body = Vec::new();
    put_u32(&mut body, 1 << 30);
    body.extend_from_slice(&hdmv(first_play, 1));
    put_u32(&mut body, 1 << 30);
    body.extend_from_slice(&hdmv(top_menu, 1));
    put_u16(&mut body, title_objects.len() as u16);
    for (n, object) in title_objects.iter().enumerate() {
        put_u32(&mut body, 1 << 30);
        body.extend_from_slice(&hdmv(*object, if interactive.contains(&n) { 1 } else { 0 }));
    }
    let index_start = 40 + app.len() as u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"INDX");
    out.extend_from_slice(VERSION);
    put_u32(&mut out, index_start);
    put_u32(&mut out, 0);
    out.extend_from_slice(&[0u8; 24]);
    out.extend_from_slice(&app);
    put_u32(&mut out, body.len() as u32);
    out.extend_from_slice(&body);
    out
}

pub fn movie_objects(objects: &[Vec<[u8; 12]>]) -> Vec<u8> {
    let mut body = Vec::new();
    put_u32(&mut body, 0);
    put_u16(&mut body, objects.len() as u16);
    for cmds in objects {
        put_u16(&mut body, 1 << 15);
        put_u16(&mut body, cmds.len() as u16);
        for cmd in cmds {
            body.extend_from_slice(cmd);
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"MOBJ");
    out.extend_from_slice(VERSION);
    put_u32(&mut out, 0);
    out.extend_from_slice(&[0u8; 28]);
    put_u32(&mut out, body.len() as u32);
    out.extend_from_slice(&body);
    out
}

fn cmd(b0: u8, b1: u8, b2: u8, b3: u8, dst: u32, src: u32) -> [u8; 12] {
    let mut out = [0u8; 12];
    out[0] = b0;
    out[1] = b1;
    out[2] = b2;
    out[3] = b3;
    out[4..8].copy_from_slice(&dst.to_be_bytes());
    out[8..12].copy_from_slice(&src.to_be_bytes());
    out
}

pub fn play_pl(playlist: u16) -> [u8; 12] {
    cmd(0x22, 0x80, 0, 0, playlist as u32, 0)
}

pub fn jump_title(title: u16) -> [u8; 12] {
    cmd(0x21, 0x81, 0, 0, title as u32, 0)
}

pub fn jump_object(object: u16) -> [u8; 12] {
    cmd(0x21, 0x80, 0, 0, object as u32, 0)
}

/// HDMV `CallTitle`: suspend the current playback object and jump to a title.
pub fn call_title(title: u16) -> [u8; 12] {
    cmd(0x21, 0x83, 0, 0, title as u32, 0)
}

/// HDMV `Resume`: resume a suspended object. Does not close a pop-up menu.
pub fn resume() -> [u8; 12] {
    cmd(0x01, 0x04, 0, 0, 0, 0)
}

/// HDMV SETSYSTEM `PopUpMenuOff` (no operands): hides the pop-up menu.
pub fn popup_off() -> [u8; 12] {
    cmd(0x11, 0x00, 0x00, 0x07, 0, 0)
}

/// HDMV `LinkMK`: jump to a playlist mark without restarting the playlist.
pub fn link_mk(mark: u16) -> [u8; 12] {
    cmd(0x22, 0x85, 0, 0, mark as u32, 0)
}

/// HDMV `LinkMK` using a GPR value as the mark number.
pub fn link_mk_gpr(gpr: u16) -> [u8; 12] {
    cmd(0x22, 0x05, 0, 0, gpr as u32, 0)
}

pub fn nop() -> [u8; 12] {
    [0u8; 12]
}

/// HDMV SET MOVE from a PSR (e.g. PSR5 current chapter) into a GPR.
pub fn move_gpr_from_psr(gpr: u16, psr: u8) -> [u8; 12] {
    cmd(0x50, 0x00, 0, 0x01, gpr as u32, 0x8000_0000 | psr as u32)
}

/// HDMV SET MOVE GPR dst = GPR src.
pub fn move_gpr_reg(dst_gpr: u16, src_gpr: u16) -> [u8; 12] {
    cmd(0x50, 0x00, 0, 0x01, dst_gpr as u32, src_gpr as u32)
}

/// HDMV SET ADD immediate GPR = GPR + value.
pub fn add_gpr_imm(gpr: u16, value: u32) -> [u8; 12] {
    cmd(0x50, 0x40, 0, 0x03, gpr as u32, value)
}

/// HDMV SET ADD GPR dst = GPR dst + GPR src.
pub fn add_gpr_reg(dst_gpr: u16, src_gpr: u16) -> [u8; 12] {
    cmd(0x50, 0x00, 0, 0x03, dst_gpr as u32, src_gpr as u32)
}

/// HDMV SET MUL GPR dst = GPR dst * GPR src.
pub fn mul_gpr_reg(dst_gpr: u16, src_gpr: u16) -> [u8; 12] {
    cmd(0x50, 0x00, 0, 0x05, dst_gpr as u32, src_gpr as u32)
}

/// HDMV SET AND immediate: GPR dst = GPR dst & value.
pub fn and_gpr_imm(gpr: u16, value: u32) -> [u8; 12] {
    cmd(0x50, 0x40, 0, 0x09, gpr as u32, value)
}

/// HDMV SET SHR immediate: GPR dst = GPR dst >> bits.
pub fn shr_gpr_imm(gpr: u16, bits: u32) -> [u8; 12] {
    cmd(0x50, 0x40, 0, 0x0F, gpr as u32, bits)
}

/// HDMV `SetStream` with both stereo operands sourced from GPRs.
///
/// Non-immediate SetStream operand 1 packs flags and GPR indices:
/// bit 31 audio-enable, bits 27..16 audio-stream GPR, bit 15 PG-enable,
/// bit 14 subtitle display flag, bits 11..0 PG-stream GPR. The VM reads each
/// GPR's low 12 bits into the corresponding stream-number field.
pub fn set_streams_gprs(audio_gpr: u16, subtitle_gpr: u16, show_subtitle: bool) -> [u8; 12] {
    let mut dst =
        0x8000_8000u32 | ((audio_gpr as u32 & 0x0FFF) << 16) | (subtitle_gpr as u32 & 0x0FFF);
    if show_subtitle {
        dst |= 0x4000;
    }
    cmd(0x51, 0x40, 0x00, 0x01, dst, 0)
}

pub fn play_pl_mark(playlist: u16, mark: u16) -> [u8; 12] {
    cmd(0x42, 0xC2, 0, 0, playlist as u32, mark as u32)
}

/// Set a general-purpose register to an immediate unsigned value.
pub fn set_gpr(reg: u16, value: u32) -> [u8; 12] {
    // SET group / SET sub-group / MOVE option.
    cmd(0x50, 0x40, 0x00, 0x01, reg as u32, value)
}

/// Compare GPR == immediate. The immediately following command executes only
/// when the comparison is true; otherwise it is skipped.
pub fn if_gpr_equal(reg: u16, value: u32) -> [u8; 12] {
    // COMPARE group / EQ option.
    cmd(0x48, 0x40, 0x02, 0x00, reg as u32, value)
}

/// Compare GPR < immediate. The next command runs only when true.
pub fn if_gpr_less(reg: u16, value: u32) -> [u8; 12] {
    // COMPARE group / LT option.
    cmd(0x48, 0x40, 0x07, 0x00, reg as u32, value)
}

pub fn set_button(button: u16) -> [u8; 12] {
    // SETSYSTEM / SET_BUTTON_PAGE option lives in the low 5 bits of byte 3.
    cmd(0x51, 0xC0, 0x00, 0x03, 0x8000_0000 | button as u32, 0)
}

/// HDMV `SetStream` (SETSYSTEM / SET_STREAM, option 1).
///
/// `audio` selects the 1-based primary audio stream in PSR1; `subtitle`
/// selects the 1-based PSR2 PG stream (`0` turns subtitles off while leaving
/// the remembered stream number intact). libbluray semantics: bit 31 of the
/// destination operand enables the PSR1 write, bits 16–27 carry the audio
/// stream number; bits 15/14 carry the PSR2 valid/shown flags and low bits
/// carry the subtitle stream number. Passing `None` leaves that register
/// untouched (except that the PSR2 shown flag is always updated from bit 14).
pub fn set_streams(audio: Option<u8>, subtitle: Option<u8>) -> [u8; 12] {
    let mut dst = 0u32;
    if let Some(audio) = audio {
        dst |= 0x8000_0000 | ((audio as u32) << 16);
    }
    if let Some(subtitle) = subtitle {
        dst |= if subtitle == 0 {
            0
        } else {
            0xC000 | subtitle as u32
        };
    }
    cmd(0x51, 0xC0, 0x00, 0x01, dst, 0)
}

/// Select an audio stream and turn subtitles off (PSR1 + PSR2).
pub fn select_audio(audio: u8) -> [u8; 12] {
    set_streams(Some(audio), Some(0))
}

/// Select a subtitle stream (0 = off) without changing PSR1 audio selection.
pub fn select_subtitle(subtitle: u8) -> [u8; 12] {
    set_streams(None, Some(subtitle))
}

pub fn goto(pc: u16) -> [u8; 12] {
    cmd(0x20, 0x81, 0, 0, pc as u32, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::m2ts::{ClipScan, Entry};

    fn scan() -> ClipScan {
        ClipScan {
            packets: 100,
            first_pts: 90_000,
            end_pts: 270_000,
            pcr_pid: VIDEO_PID,
            entries: vec![
                Entry {
                    pts: 90_000,
                    spn: 0,
                    size: 1_000,
                },
                Entry {
                    pts: 180_000,
                    spn: 10,
                    size: 1_000,
                },
                Entry {
                    pts: 270_000,
                    spn: 20,
                    size: 1_000,
                },
            ],
        }
    }

    #[test]
    fn chapter_marks_snap_to_key_frames() {
        let marks = chapter_marks(&[0.0, 1.5, 2.0], &scan());
        assert_eq!(marks, vec![45_000, 90_000, 135_000]);
    }

    #[test]
    fn clpi_offsets_point_to_section_lengths() {
        let data = clpi(
            &scan(),
            &VideoAttr {
                video_format: 6,
                frame_rate: 1,
            },
            &[AudioAttr::ac3(2)],
            &[],
            false,
        );
        assert_eq!(&data[0..4], b"HDMV");
        assert_eq!(&data[4..8], VERSION);
        let offsets: Vec<u32> = data[8..28]
            .chunks_exact(4)
            .map(|c| u32::from_be_bytes(c.try_into().unwrap()))
            .collect();
        assert_eq!(offsets[0], 220);
        assert_eq!(offsets[1], 248);
        assert!(offsets[2] > offsets[1]);
        assert!(offsets[3] > offsets[2]);
        assert_eq!(u32::from_be_bytes(data[40..44].try_into().unwrap()), 176);
    }

    #[test]
    fn mpls_has_expected_magic_and_playlist_offsets() {
        let item = PlayItem {
            clip: "00001".to_string(),
            in_time: 45_000,
            out_time: 135_000,
            video: VideoAttr {
                video_format: 6,
                frame_rate: 1,
            },
            audio: vec![AudioAttr::ac3(2)],
            pg: vec![],
            ig: false,
            ig_subpath: None,
            still_mode: 0,
            still_time: 0,
            uo: 0,
        };
        let data = mpls(
            &[item],
            &[Mark {
                item: 0,
                time: 45_000,
            }],
            0,
        );
        assert_eq!(&data[0..4], b"MPLS");
        let list = u32::from_be_bytes(data[8..12].try_into().unwrap()) as usize;
        let mark = u32::from_be_bytes(data[12..16].try_into().unwrap()) as usize;
        assert_eq!(list, 58);
        assert!(mark > list);
        assert_eq!(
            u32::from_be_bytes(data[list..list + 4].try_into().unwrap()) as usize,
            mark - list - 4
        );
        let mark_len = u32::from_be_bytes(data[mark..mark + 4].try_into().unwrap()) as usize;
        assert_eq!(data.len(), mark + 4 + mark_len);
    }

    #[test]
    fn mpls_registers_popup_ig_stream_in_stn_table() {
        let item = PlayItem {
            clip: "00001".to_string(),
            in_time: 45_000,
            out_time: 135_000,
            video: VideoAttr {
                video_format: 6,
                frame_rate: 1,
            },
            audio: vec![AudioAttr::ac3(2)],
            pg: vec![*b"eng"],
            ig: true,
            ig_subpath: None,
            still_mode: 0,
            still_time: 0,
            uo: 0,
        };
        let data = mpls(
            &[item],
            &[Mark {
                item: 0,
                time: 45_000,
            }],
            0,
        );
        // STN entry for PID 0x1400 and coding type 0x91 + language "und".
        let pos = data
            .windows(13)
            .position(|w| {
                w == [0x01, 0x14, 0x00, 0, 0, 0, 0, 0, 0, 5, CODING_IG, b'u', b'n']
                    || (w[..9] == [0x01, 0x14, 0x00, 0, 0, 0, 0, 0, 0]
                        && w[9] == 5
                        && w[10] == CODING_IG)
            })
            .expect("STN_table IG entry");
        assert!(pos > 0);
        assert!(data[pos..].starts_with(&[0x01, 0x14, 0x00, 0, 0, 0, 0, 0, 0, 5, CODING_IG]));
        let clpi_data = clpi(
            &scan(),
            &VideoAttr {
                video_format: 6,
                frame_rate: 1,
            },
            &[AudioAttr::ac3(2)],
            &[*b"eng"],
            true,
        );
        assert!(clpi_data.windows(8).any(|w| {
            w[0] == 0x14 && w[1] == 0x00 && w[3] == CODING_IG && &w[4..7] == b"und" && w[7] == 0
        }));
    }

    #[test]
    fn mpls_ig_subpath_registers_preloaded_popup_clip() {
        let item = PlayItem {
            clip: "00001".to_string(),
            in_time: 45_000,
            out_time: 135_000,
            video: VideoAttr {
                video_format: 6,
                frame_rate: 1,
            },
            audio: vec![AudioAttr::ac3(2)],
            pg: vec![*b"eng"],
            ig: true,
            ig_subpath: Some(IgSubPath {
                subpath_id: 0,
                subclip_id: 0,
                clip: "00005".to_string(),
                in_time: 0,
                out_time: 18,
            }),
            still_mode: 0,
            still_time: 0,
            uo: 0,
        };
        let data = mpls(
            &[item],
            &[Mark {
                item: 0,
                time: 45_000,
            }],
            0,
        );
        let list = u32::from_be_bytes(data[8..12].try_into().unwrap()) as usize;
        assert_eq!(
            u16::from_be_bytes(data[list + 6..list + 8].try_into().unwrap()),
            1
        );
        assert_eq!(
            u16::from_be_bytes(data[list + 8..list + 10].try_into().unwrap()),
            1,
            "one SubPath"
        );
        // STN IG entry: stream_entry type 2 (sub-path 0, sub-clip 0, PID 0x1400).
        let stn_entry = [
            9u8, 2, 0, 0, 0x14, 0x00, 0, 0, 0, 0, 5, CODING_IG, b'u', b'n', b'd', 0,
        ];
        assert!(data.windows(stn_entry.len()).any(|w| w == stn_entry));
        // SubPath_type=3 with one SubPlayItem pointing at clip 00005.
        let subpath = [
            0, 0, 0, b'$', 0, 3, 0, 0, 0, 1, 0, 28, b'0', b'0', b'0', b'0', b'5', b'M', b'2', b'T',
            b'S', 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 18, 0, 0, 0, 0, 0, 0,
        ];
        assert!(data.windows(subpath.len()).any(|w| w == subpath));
    }

    #[test]
    fn clpi_ig_subclip_marks_application_type_and_ig_program() {
        let data = clpi_ig_subclip(32, 4, 0, 36);
        assert_eq!(&data[0..4], b"HDMV");
        assert_eq!(data[46], 1, "clip_stream_type");
        assert_eq!(data[47], 5, "sub-TS application_type for IG menu");
        assert_eq!(
            u32::from_be_bytes(data[8..12].try_into().unwrap()),
            220,
            "sequence info offset"
        );
        let prog = u32::from_be_bytes(data[12..16].try_into().unwrap()) as usize;
        assert_eq!(data[prog + 5], 1, "one program");
        assert_eq!(
            u16::from_be_bytes(data[prog + 10..prog + 12].try_into().unwrap()),
            PMT_PID
        );
        assert_eq!(data[prog + 12], 1, "one stream");
        assert_eq!(
            u16::from_be_bytes(data[prog + 14..prog + 16].try_into().unwrap()),
            IG_PID
        );
        // CPI EP_map entry: one IG stream (EP_stream_type 7) at ICS SPN 4.
        let cpi = u32::from_be_bytes(data[16..20].try_into().unwrap()) as usize;
        assert!(u32::from_be_bytes(data[cpi..cpi + 4].try_into().unwrap()) > 0);
        assert_eq!(
            u16::from_be_bytes(data[cpi + 4..cpi + 6].try_into().unwrap()),
            1,
            "CPI type 1"
        );
        assert_eq!(data[cpi + 7], 1, "one EP_map stream entry");
        assert_eq!(
            u16::from_be_bytes(data[cpi + 8..cpi + 10].try_into().unwrap()),
            IG_PID
        );
        assert_eq!((data[cpi + 11] >> 2) & 0x0F, 7, "EP_stream_type 7 for IG");
        assert_eq!(
            u32::from_be_bytes(data[cpi + 10 + 6..cpi + 10 + 10].try_into().unwrap()),
            14,
            "EP_map start address (2 + PID + 6-byte counts + 4-byte address)"
        );
    }

    #[test]
    fn audio_attributes_cover_common_codecs_and_channels() {
        assert_eq!(presentation_type(1), 1);
        assert_eq!(presentation_type(2), 3);
        assert_eq!(presentation_type(6), 6);
        assert_eq!(presentation_type(8), 6);
        assert_eq!(rate_code(CODING_AC3, 48_000).unwrap(), 1);
        assert_eq!(rate_code(CODING_LPCM, 96_000).unwrap(), 4);
        assert_eq!(rate_code(CODING_LPCM, 192_000).unwrap(), 5);
        assert_eq!(rate_code(CODING_DTSHD_MA, 96_000).unwrap(), 14);
        assert_eq!(rate_code(CODING_DTSHD_MA, 192_000).unwrap(), 12);
        assert!(rate_code(CODING_AC3, 44_100).is_err());
    }

    #[test]
    fn video_attributes_depend_on_resolution() {
        let hd = VideoAttr::from_fps_resolution((24000, 1001), OutputResolution::P1080).unwrap();
        assert_eq!((hd.video_format, hd.frame_rate), (6, 1));
        let hd25 = VideoAttr::from_fps_resolution((25, 1), OutputResolution::P1080).unwrap();
        assert_eq!((hd25.video_format, hd25.frame_rate), (4, 3));
        let sd = VideoAttr::from_fps_resolution((24000, 1001), OutputResolution::P720).unwrap();
        assert_eq!((sd.video_format, sd.frame_rate), (5, 1));
        let sd25 = VideoAttr::from_fps_resolution((25, 1), OutputResolution::P720).unwrap();
        assert_eq!((sd25.video_format, sd25.frame_rate), (5, 3));
    }

    #[test]
    fn gpr_commands_match_hdmv_bytecode_layout() {
        assert_eq!(
            set_gpr(0, 1),
            [0x50, 0x40, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0, 1]
        );
        assert_eq!(
            set_gpr(5, 0x1234),
            [0x50, 0x40, 0x00, 0x01, 0, 0, 0, 5, 0, 0, 0x12, 0x34]
        );
        assert_eq!(
            if_gpr_equal(0, 1),
            [0x48, 0x40, 0x02, 0x00, 0, 0, 0, 0, 0, 0, 0, 1]
        );
    }

    #[test]
    fn navigation_commands_place_options_in_the_right_header_byte() {
        assert_eq!(play_pl(7), [0x22, 0x80, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0]);
        assert_eq!(jump_title(7), [0x21, 0x81, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0]);
        assert_eq!(jump_object(13), [0x21, 0x80, 0, 0, 0, 0, 0, 13, 0, 0, 0, 0]);
        assert_eq!(
            play_pl_mark(2, 3),
            [0x42, 0xC2, 0, 0, 0, 0, 0, 2, 0, 0, 0, 3]
        );
        assert_eq!(
            set_button(5),
            [0x51, 0xC0, 0x00, 0x03, 0x80, 0, 0, 5, 0, 0, 0, 0]
        );
        assert_eq!(
            set_streams(Some(1), Some(2)),
            [0x51, 0xC0, 0x00, 0x01, 0x80, 0x01, 0xC0, 0x02, 0, 0, 0, 0]
        );
    }

    #[test]
    fn set_stream_helpers_encode_psr1_and_psr2_operands() {
        assert_eq!(
            select_audio(2),
            [0x51, 0xC0, 0x00, 0x01, 0x80, 0x02, 0x00, 0x00, 0, 0, 0, 0]
        );
        assert_eq!(
            select_subtitle(3),
            [0x51, 0xC0, 0x00, 0x01, 0x00, 0x00, 0xC0, 0x03, 0, 0, 0, 0]
        );
        assert_eq!(
            select_subtitle(0),
            [0x51, 0xC0, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0, 0, 0, 0]
        );
        // libbluray: subtitle off clears only the PSR2 shown flag when audio
        // is not being changed; audio selection sets bit 31 and stream << 16.
        assert_eq!(select_audio(2)[4..8], [0x80, 0x02, 0x00, 0x00]);
    }
}
