//! In-movie HDMV pop-up menu (IG sub-path) generation.
//!
//! The pop-up bar is a preloaded interactive graphics stream stored in its
//! own clip and referenced from the movie playlist by an IG sub-path
//! (`SubPath_type = 3`). Button commands use standard HDMV navigation
//! commands and a few scratch GPRs:
//! - GPR20: selected audio stream number for `SetStream`
//! - GPR21: PG stream number / raw PSR2 while preserving subtitles
//! - GPR23: current chapter / next mark number for `LinkMK`
//! - GPR24: temporary next-value register
//! - GPR25: extracted subtitle display flag

use anyhow::Result;

use crate::hdmv::{self, VideoAttr};
use crate::ig::{Button, popup_ig_stream as make_popup_ig};
use crate::project::OutputResolution;
use crate::template::{self, MenuTheme, Rect};

pub const POPUP_AUDIO_GPR: u16 = 20;
pub const POPUP_SUBTITLE_GPR: u16 = 21;
pub const POPUP_CHAPTER_GPR: u16 = 23;
pub const POPUP_NEXT_GPR: u16 = 24;
pub const POPUP_FLAG_GPR: u16 = 25;

/// Apply the audio stream in GPR20 and the subtitle state in GPR21, keeping
/// the current subtitle display flag (GPR25 = PSR2 >> 31) intact.
fn apply_stream_selection_commands() -> Vec<[u8; 12]> {
    vec![
        hdmv::if_gpr_equal(POPUP_FLAG_GPR, 1),
        hdmv::set_streams_gprs(POPUP_AUDIO_GPR, POPUP_SUBTITLE_GPR, true),
        hdmv::if_gpr_equal(POPUP_FLAG_GPR, 0),
        hdmv::set_streams_gprs(POPUP_AUDIO_GPR, POPUP_SUBTITLE_GPR, false),
    ]
}

/// Audio cycle: PSR1's current stream N -> N+1, wrapping to 1. The current
/// subtitle stream/display state is read from PSR2 and preserved.
pub fn audio_cycle_commands(audio_count: usize) -> Vec<[u8; 12]> {
    let count = audio_count.clamp(1, 8) as u32;
    if count <= 1 {
        return vec![hdmv::nop()];
    }
    let mut commands = Vec::new();
    // GPR20 = current PSR1 audio stream.
    commands.push(hdmv::move_gpr_from_psr(POPUP_AUDIO_GPR, 1));
    // Default next stream is 1 (wraps from the last stream/unknown state).
    commands.push(hdmv::set_gpr(POPUP_NEXT_GPR, 1));
    for current in 1..count {
        commands.push(hdmv::if_gpr_equal(POPUP_AUDIO_GPR, current));
        commands.push(hdmv::set_gpr(POPUP_NEXT_GPR, current + 1));
    }
    commands.push(hdmv::move_gpr_reg(POPUP_AUDIO_GPR, POPUP_NEXT_GPR));
    // Preserve current subtitle selection and display flag from PSR2.
    commands.push(hdmv::move_gpr_from_psr(POPUP_SUBTITLE_GPR, 2));
    commands.push(hdmv::move_gpr_reg(POPUP_FLAG_GPR, POPUP_SUBTITLE_GPR));
    commands.push(hdmv::shr_gpr_imm(POPUP_FLAG_GPR, 31));
    commands.extend(apply_stream_selection_commands());
    commands
}

/// Subtitle cycle based on PSR2: Off -> 1 -> 2 -> ... -> N -> Off. Audio
/// selection (PSR1) is read and preserved; hidden-but-remembered subtitle
/// streams are treated as Off (state 0).
pub fn subtitle_cycle_commands(subtitle_count: usize) -> Vec<[u8; 12]> {
    let count = subtitle_count.min(8) as u32;
    if count == 0 {
        return vec![hdmv::nop()];
    }
    let mut commands = Vec::new();
    // GPR21 = PSR2 stream number, GPR25 = display flag (0/1).
    commands.push(hdmv::move_gpr_from_psr(POPUP_SUBTITLE_GPR, 2));
    commands.push(hdmv::move_gpr_reg(POPUP_FLAG_GPR, POPUP_SUBTITLE_GPR));
    commands.push(hdmv::shr_gpr_imm(POPUP_FLAG_GPR, 31));
    commands.push(hdmv::and_gpr_imm(POPUP_SUBTITLE_GPR, 0x0FFF));
    // Effective state is 0 when the display flag is off.
    commands.push(hdmv::mul_gpr_reg(POPUP_SUBTITLE_GPR, POPUP_FLAG_GPR));
    // Off (or any unknown state) switches to stream 1.
    commands.push(hdmv::set_gpr(POPUP_NEXT_GPR, 1));
    for current in 1..count {
        commands.push(hdmv::if_gpr_equal(POPUP_SUBTITLE_GPR, current));
        commands.push(hdmv::set_gpr(POPUP_NEXT_GPR, current + 1));
    }
    commands.push(hdmv::if_gpr_equal(POPUP_SUBTITLE_GPR, count));
    commands.push(hdmv::set_gpr(POPUP_NEXT_GPR, 0));
    commands.push(hdmv::move_gpr_reg(POPUP_SUBTITLE_GPR, POPUP_NEXT_GPR));
    // Preserve current audio stream from PSR1.
    commands.push(hdmv::move_gpr_from_psr(POPUP_AUDIO_GPR, 1));
    for state in 0..=count {
        commands.push(hdmv::if_gpr_equal(POPUP_SUBTITLE_GPR, state));
        commands.push(hdmv::set_streams_gprs(
            POPUP_AUDIO_GPR,
            POPUP_SUBTITLE_GPR,
            state != 0,
        ));
    }
    commands
}

/// Next Chapter: PSR5 is the 1-based current chapter number, which equals the
/// 0-based index of the next PlayList mark (all marks here are entry marks).
/// Only issue `LinkMK` when that mark exists; on the last chapter the button
/// is a harmless no-op instead of seeking out of range.
pub fn next_chapter_commands(mark_count: usize) -> Vec<[u8; 12]> {
    let count = mark_count.max(1) as u32;
    vec![
        hdmv::move_gpr_from_psr(POPUP_CHAPTER_GPR, 5),
        hdmv::if_gpr_less(POPUP_CHAPTER_GPR, count),
        hdmv::link_mk_gpr(POPUP_CHAPTER_GPR),
    ]
}

/// Resume closes the pop-up overlay and leaves movie playback untouched.
/// (`Resume` only restores a suspended MovieObject; it does not hide an IG
/// pop-up from a playing movie-object playlist.)
pub fn resume_commands() -> Vec<[u8; 12]> {
    vec![hdmv::popup_off()]
}

pub fn main_menu_commands() -> Vec<[u8; 12]> {
    // Hide the pop-up cleanly, then jump to title 0 (Top Menu).
    vec![hdmv::popup_off(), hdmv::jump_title(0)]
}

/// Logical 1920x1080 bottom-bar button layout (5 compact buttons).
pub fn popup_button_rects() -> [Rect; 5] {
    let w = 316u32;
    let h = 92u32;
    let gap = 16i32;
    let total = 5 * w as i32 + 4 * gap;
    let x0 = (1920 - total) / 2;
    std::array::from_fn(|i| Rect::new(x0 + i as i32 * (w as i32 + gap), 926, w, h))
}

pub fn popup_buttons(
    theme: MenuTheme,
    resolution: OutputResolution,
    audio_count: usize,
    subtitle_count: usize,
    mark_count: usize,
) -> Vec<Button> {
    let labels = ["Resume", "Next Chapter", "Audio", "Subtitles", "Main Menu"];
    let ids = [
        "resume",
        "next-chapter",
        "audio-cycle",
        "subtitle-cycle",
        "main-menu",
    ];
    let commands = [
        resume_commands(),
        next_chapter_commands(mark_count),
        audio_cycle_commands(audio_count),
        subtitle_cycle_commands(subtitle_count),
        main_menu_commands(),
    ];
    let rects = popup_button_rects();
    let mut buttons = Vec::with_capacity(5);
    for i in 0..5 {
        let normal = template::scale_button_to_rect(theme, labels[i], false, rects[i], resolution);
        let selected = template::scale_button_to_rect(theme, labels[i], true, rects[i], resolution);
        let scaled = rects[i].scaled(resolution);
        let mut button = Button::new(
            ids[i],
            scaled.x as u16,
            scaled.y as u16,
            normal,
            selected,
            commands[i].clone(),
        );
        let mut nav = [None; 4];
        nav[2] = Some(if i > 0 { i - 1 } else { 0 });
        nav[3] = Some(if i + 1 < 5 { i + 1 } else { 4 });
        nav[0] = Some(i);
        nav[1] = Some(i);
        button.nav = nav;
        buttons.push(button);
    }
    buttons
}

/// Generate the raw preloaded pop-up IG stream (`stream_model=1`,
/// `ui_model=1`, pop-up) at the target video resolution.
pub fn popup_ig_stream(
    theme: MenuTheme,
    resolution: OutputResolution,
    video: &VideoAttr,
    audio_count: usize,
    subtitle_count: usize,
    mark_count: usize,
) -> Result<Vec<u8>> {
    let buttons = popup_buttons(theme, resolution, audio_count, subtitle_count, mark_count);
    make_popup_ig(
        &buttons,
        video.frame_rate,
        0,
        resolution.width() as u16,
        resolution.height() as u16,
    )
}

/// Flatten a raw IG stream into individual segment payloads (`kind + len +
/// data`) for PES packetization. The `PG` magic and timestamps emitted by
/// `ig_stream` are stripped exactly as FFmpeg's `sup` demuxer does for menu
/// clips; each payload becomes one PES packet on the IG stream.
pub fn ig_segment_payloads(raw: &[u8]) -> Result<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        if pos + 13 > raw.len() || &raw[pos..pos + 2] != b"PG" {
            anyhow::bail!("malformed IG segment at offset {pos}");
        }
        let len = u16::from_be_bytes([raw[pos + 11], raw[pos + 12]]) as usize;
        let payload_start = pos + 10;
        let payload_end = pos + 13 + len;
        if payload_end > raw.len() {
            anyhow::bail!("truncated IG segment at offset {pos}");
        }
        out.push(raw[payload_start..payload_end].to_vec());
        pos = payload_end;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdmv::VideoAttr;
    use crate::project::OutputResolution;

    #[derive(Default)]
    struct VmResult {
        gpr: Vec<u32>,
        psr: Vec<u32>,
        links: Vec<u32>,
        popup_off: bool,
        titles: Vec<u32>,
    }

    fn run_vm(commands: &[[u8; 12]], mut vm: VmResult) -> VmResult {
        let mut pc = 0usize;
        while pc < commands.len() {
            let c = commands[pc];
            let op_cnt = c[0] >> 5;
            let grp = (c[0] >> 3) & 3;
            let sub = c[0] & 7;
            let imm1 = c[1] & 0x80 != 0;
            let imm2 = c[1] & 0x40 != 0;
            let branch = c[1] & 0x0F;
            let cmp = c[2] & 0x0F;
            let set = c[3] & 0x1F;
            let dst_raw = u32::from_be_bytes(c[4..8].try_into().unwrap());
            let src_raw = u32::from_be_bytes(c[8..12].try_into().unwrap());
            let fetch = |raw: u32, imm: bool| -> u32 {
                if imm {
                    raw
                } else if raw & 0x8000_0000 != 0 {
                    vm.psr[(raw & 0x7F) as usize]
                } else {
                    vm.gpr[(raw & 0xFFF) as usize]
                }
            };
            let fetch_stream = |raw: u32, imm: bool| -> u32 {
                if imm {
                    raw
                } else {
                    let flags = raw & 0xF000_F000;
                    let sub_val = vm.gpr[(raw & 0xFFF) as usize] & 0x0FFF;
                    let aud_val = vm.gpr[((raw >> 16) & 0xFFF) as usize] & 0x0FFF;
                    flags | sub_val | (aud_val << 16)
                }
            };
            let setstream = grp == 2 && sub == 1 && set == 1;
            let mut dst = if op_cnt > 0 {
                if setstream {
                    fetch_stream(dst_raw, imm1)
                } else {
                    fetch(dst_raw, imm1)
                }
            } else {
                0
            };
            let src = if op_cnt > 1 {
                if setstream {
                    fetch_stream(src_raw, imm2)
                } else {
                    fetch(src_raw, imm2)
                }
            } else {
                0
            };
            let mut skip = false;
            match (grp, sub) {
                (0, 0) if branch == 0 => {}
                (0, 1) if branch == 1 => {
                    vm.titles.push(dst);
                    break;
                }
                (0, 2) if branch == 5 => {
                    vm.links.push(dst);
                    break;
                }
                (1, _) => {
                    skip = match cmp {
                        2 => dst != src,
                        7 => !(dst < src),
                        _ => panic!("unsupported compare {cmp}"),
                    };
                }
                (2, 0) => {
                    let value = match set {
                        1 => src,
                        3 => dst.saturating_add(src),
                        5 => dst.saturating_mul(src),
                        9 => dst & src,
                        15 => dst >> src,
                        _ => panic!("unsupported set {set}"),
                    };
                    vm.gpr[(dst_raw & 0xFFF) as usize] = value;
                }
                (2, 1) if set == 1 => {
                    if dst & 0x8000_0000 != 0 {
                        vm.psr[1] = (dst >> 16) & 0xFFF;
                    }
                    if dst & 0x8000 != 0 {
                        let show = dst & 0x4000 != 0;
                        vm.psr[2] = (u32::from(show) << 31) | (dst & 0x0FFF);
                    }
                }
                (2, 1) if set == 7 => vm.popup_off = true,
                other => panic!("unsupported opcode {other:?}"),
            }
            let _ = &mut dst;
            pc += if skip { 2 } else { 1 };
        }
        vm
    }

    fn initial(psr1: u32, psr2: u32) -> VmResult {
        let mut vm = VmResult::default();
        vm.gpr = vec![0; 4096];
        vm.psr = vec![0; 128];
        vm.psr[1] = psr1;
        vm.psr[2] = psr2;
        vm
    }

    #[test]
    fn popup_command_bytecode_matches_hdmv_layout() {
        assert_eq!(resume_commands(), vec![hdmv::popup_off()]);
        assert_eq!(
            hdmv::popup_off(),
            [0x11, 0x00, 0x00, 0x07, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(hdmv::link_mk(4), [0x22, 0x85, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0]);
        assert_eq!(
            hdmv::link_mk_gpr(23),
            [0x22, 0x05, 0, 0, 0, 0, 0, 23, 0, 0, 0, 0]
        );
        assert_eq!(
            hdmv::move_gpr_from_psr(23, 5),
            [0x50, 0x00, 0, 0x01, 0, 0, 0, 23, 0x80, 0, 0, 5]
        );
        assert_eq!(
            hdmv::if_gpr_less(23, 4),
            [0x48, 0x40, 0x07, 0x00, 0, 0, 0, 23, 0, 0, 0, 4]
        );
        assert_eq!(
            hdmv::set_streams_gprs(20, 21, true),
            [0x51, 0x40, 0, 0x01, 0x80, 0x14, 0xC0, 0x15, 0, 0, 0, 0]
        );
        assert_eq!(
            hdmv::set_streams_gprs(20, 21, false),
            [0x51, 0x40, 0, 0x01, 0x80, 0x14, 0x80, 0x15, 0, 0, 0, 0]
        );
        assert_eq!(
            main_menu_commands(),
            vec![hdmv::popup_off(), hdmv::jump_title(0)]
        );
    }

    #[test]
    fn audio_button_cycles_and_preserves_subtitles() {
        let commands = audio_cycle_commands(2);
        // Track 1 -> track 2, subtitles off.
        let vm = run_vm(&commands, initial(1, 0));
        assert_eq!((vm.psr[1], vm.psr[2]), (2, 0));
        // Track 2 -> track 1, subtitle 2 still shown.
        let vm = run_vm(&commands, initial(2, 0x8000_0002));
        assert_eq!((vm.psr[1], vm.psr[2]), (1, 0x8000_0002));
        // Track 1 -> 2; subtitle 1 hidden stays hidden.
        let vm = run_vm(&commands, initial(1, 0x0000_0001));
        assert_eq!((vm.psr[1], vm.psr[2]), (2, 0x0000_0001));
        assert_eq!(audio_cycle_commands(1), vec![hdmv::nop()]);
    }

    #[test]
    fn subtitle_button_cycles_off_tracks_and_preserves_audio() {
        let commands = subtitle_cycle_commands(2);
        let vm = run_vm(&commands, initial(2, 0x0000_0000));
        assert_eq!((vm.psr[1], vm.psr[2]), (2, 0x8000_0001));
        let vm = run_vm(&commands, initial(2, 0x8000_0001));
        assert_eq!((vm.psr[1], vm.psr[2]), (2, 0x8000_0002));
        let vm = run_vm(&commands, initial(2, 0x8000_0002));
        assert_eq!((vm.psr[1], vm.psr[2]), (2, 0x0000_0000));
        // Hidden remembered stream 2 behaves like Off and enables stream 1.
        let vm = run_vm(&commands, initial(1, 0x0000_0002));
        assert_eq!((vm.psr[1], vm.psr[2]), (1, 0x8000_0001));
        assert_eq!(subtitle_cycle_commands(0), vec![hdmv::nop()]);
    }

    #[test]
    fn next_chapter_links_to_psr5_mark_and_noops_on_last_chapter() {
        let commands = next_chapter_commands(4);
        let mut vm = initial(1, 0);
        vm.psr[5] = 1;
        let out = run_vm(&commands, vm);
        assert_eq!(out.links, vec![1]);

        let mut vm = initial(1, 0);
        vm.psr[5] = 3;
        let out = run_vm(&commands, vm);
        assert_eq!(out.links, vec![3]);

        let mut vm = initial(1, 0);
        vm.psr[5] = 4; // last chapter (4 marks total: indices 0..3)
        let out = run_vm(&commands, vm);
        assert!(out.links.is_empty());

        let mut vm = initial(1, 0);
        vm.psr[5] = 0xffff;
        let out = run_vm(&commands, vm);
        assert!(out.links.is_empty());
    }

    #[test]
    fn popup_ig_stream_generates_preloaded_popup_segments() {
        let theme = MenuTheme::plain(crate::project::MenuTemplate::Classic);
        let video = VideoAttr::from_fps_resolution((24000, 1001), OutputResolution::P720).unwrap();
        let raw = popup_ig_stream(theme, OutputResolution::P720, &video, 2, 2, 4).unwrap();
        let segments = ig_segment_payloads(&raw).unwrap();
        assert_eq!(segments.len(), 18); // ICS + PDS + 5 buttons * 3 pictures + END
        assert_eq!(segments.first().unwrap()[0], crate::ig::ICS);
        assert_eq!(segments.last().unwrap()[0], crate::ig::END);
        // ICS: kind(1) len(2) width(2) height(2) fps(1) comp#(2) state(1)
        // seq(1) data_len(3) = 15 bytes before the model byte.
        let ics = &segments[0];
        assert_eq!(ics[15], 0xC0, "stream_model=1 preloaded, ui_model=1 pop-up");
        // Preloaded ICS has no 10-byte timeout fields: model, 3-byte user
        // timeout, num_pages.
        assert_eq!(&ics[16..20], &[0, 0, 0, 1]);
        assert_eq!(popup_button_rects().len(), 5);
        assert_eq!(
            popup_buttons(theme, OutputResolution::P1080, 2, 2, 4).len(),
            5
        );
    }
}
