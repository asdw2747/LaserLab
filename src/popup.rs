//! In-movie HDMV pop-up menu (IG stream) generation.
//!
//! The pop-up bar is a lightweight interactive graphics stream muxed into a
//! feature `.m2ts` alongside the video/audio/PGS tracks. Its buttons use
//! standard HDMV commands and three scratch GPRs:
//! - GPR20: current audio stream state (0 before first use, then 1..=N)
//! - GPR21: subtitle PSR2 bitfield/state (0=Off, 0xC000|N=subtitle N)
//! - GPR22: temporary combined SetStream operand
//! - GPR23: temporary next-chapter value (PSR5 + 1) for `LinkMK`

use anyhow::Result;

use crate::hdmv::{self, VideoAttr};
use crate::ig::{Button, ig_stream};
use crate::project::OutputResolution;
use crate::template::{self, MenuTheme, Rect};

pub const POPUP_AUDIO_GPR: u16 = 20;
pub const POPUP_SUBTITLE_GPR: u16 = 21;
pub const POPUP_SETSTREAM_GPR: u16 = 22;
pub const POPUP_CHAPTER_GPR: u16 = 23;
pub const POPUP_NEXT_GPR: u16 = 24;

/// Audio cycle: 1 -> 2 -> ... -> N -> 1, keeping the current subtitle
/// selection bitfield (GPR21) intact in the combined SetStream operand.
pub fn audio_cycle_commands(audio_count: usize) -> Vec<[u8; 12]> {
    let count = audio_count.clamp(1, 8) as u32;
    if count <= 1 {
        return vec![hdmv::nop()];
    }
    let mut commands = Vec::new();
    // Compute the next state into a temp GPR without mutating GPR20, so the
    // sequential compare/skip-next chains cannot cascade during one click.
    // State 0 is the initial value before the first click; it maps to stream 2
    // (the stream after the default stream 1).
    let transitions: Vec<(u32, u32)> = std::iter::once((0, 2))
        .chain(std::iter::once((1, 2)))
        .chain((2..=count).map(|current| {
            let next = if current == count { 1 } else { current + 1 };
            (current, next)
        }))
        .collect();
    for (from, to) in transitions {
        commands.push(hdmv::if_gpr_equal(POPUP_AUDIO_GPR, from));
        commands.push(hdmv::set_gpr(POPUP_NEXT_GPR, to));
    }
    commands.push(hdmv::move_gpr_reg(POPUP_AUDIO_GPR, POPUP_NEXT_GPR));
    // Build the audio bitfield in GPR22 for the updated stream number.
    for stream in 1..=count {
        commands.push(hdmv::if_gpr_equal(POPUP_AUDIO_GPR, stream));
        commands.push(hdmv::set_gpr(
            POPUP_SETSTREAM_GPR,
            0x8000_0000 | (stream << 16),
        ));
    }
    // Add subtitle flags/stream bits (disjoint low bits) and apply once.
    commands.push(hdmv::add_gpr_reg(POPUP_SETSTREAM_GPR, POPUP_SUBTITLE_GPR));
    commands.push(hdmv::set_streams_gpr(POPUP_SETSTREAM_GPR));
    commands
}

/// Subtitle cycle: Off -> 1 -> 2 -> ... -> N -> Off using a PSR2 bitfield
/// stored in GPR21. Audio is left untouched (bit 31 clear).
pub fn subtitle_cycle_commands(subtitle_count: usize) -> Vec<[u8; 12]> {
    let count = subtitle_count.min(8) as u32;
    if count == 0 {
        return vec![hdmv::set_streams(None, Some(0))];
    }
    let states: Vec<u32> = std::iter::once(0)
        .chain((1..=count).map(|stream| 0xC000 | stream))
        .collect();
    let mut commands = Vec::new();
    for (index, &state) in states.iter().enumerate() {
        let next = states[(index + 1) % states.len()];
        commands.push(hdmv::if_gpr_equal(POPUP_SUBTITLE_GPR, state));
        commands.push(hdmv::set_gpr(POPUP_NEXT_GPR, next));
    }
    commands.push(hdmv::move_gpr_reg(POPUP_SUBTITLE_GPR, POPUP_NEXT_GPR));
    commands.push(hdmv::set_streams_gpr(POPUP_SUBTITLE_GPR));
    commands
}

/// Next Chapter: GPR23 = PSR5 (current chapter) + 1, then LinkMK GPR23.
pub fn next_chapter_commands() -> Vec<[u8; 12]> {
    vec![
        hdmv::move_gpr_from_psr(POPUP_CHAPTER_GPR, 5),
        hdmv::add_gpr_imm(POPUP_CHAPTER_GPR, 1),
        hdmv::link_mk_gpr(POPUP_CHAPTER_GPR),
    ]
}

pub fn resume_commands() -> Vec<[u8; 12]> {
    vec![hdmv::resume()]
}

pub fn main_menu_commands() -> Vec<[u8; 12]> {
    // Title 0 is the disc's Top Menu / root menu object.
    vec![hdmv::jump_title(0)]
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
        next_chapter_commands(),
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

/// Generate the raw IG stream (with PGS-style `PG` segment headers) for the
/// pop-up bar at the target video resolution.
pub fn popup_ig_stream(
    theme: MenuTheme,
    resolution: OutputResolution,
    video: &VideoAttr,
    audio_count: usize,
    subtitle_count: usize,
) -> Result<Vec<u8>> {
    let buttons = popup_buttons(theme, resolution, audio_count, subtitle_count);
    ig_stream(
        &buttons,
        video.frame_rate,
        0,
        resolution.width() as u16,
        resolution.height() as u16,
    )
}

/// Flatten a raw IG stream into individual segment payloads (`kind + len +
/// data`) for PES packetization. The `PG` magic and zeroed timestamps emitted
/// by `ig_stream` are stripped exactly as FFmpeg's `sup` demuxer does for menu
/// clips; each payload becomes one PES packet on the movie stream.
pub fn ig_segment_payloads(raw: &[u8]) -> Result<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        if pos + 13 > raw.len() || &raw[pos..pos + 2] != b"PG" {
            anyhow::bail!("malformed IG segment at offset {pos}");
        }
        let kind = raw[pos + 10];
        let len = u16::from_be_bytes([raw[pos + 11], raw[pos + 12]]) as usize;
        let payload_start = pos + 10;
        let payload_end = pos + 13 + len;
        if payload_end > raw.len() {
            anyhow::bail!("truncated IG segment at offset {pos}");
        }
        // Include kind + length + data (the form FFmpeg places in PES payloads).
        out.push(raw[payload_start..payload_end].to_vec());
        let _ = kind;
        pos = payload_end;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdmv::VideoAttr;
    use crate::project::OutputResolution;

    #[test]
    fn popup_command_bytecode_matches_hdmv_layout() {
        assert_eq!(
            resume_commands(),
            vec![[0x01, 0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]]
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
            hdmv::add_gpr_imm(23, 1),
            [0x50, 0x40, 0, 0x03, 0, 0, 0, 23, 0, 0, 0, 1]
        );
        assert_eq!(
            hdmv::set_streams_gpr(22),
            [0x51, 0x40, 0, 0x01, 0, 0, 0, 22, 0, 0, 0, 0]
        );
        assert_eq!(main_menu_commands(), vec![hdmv::jump_title(0)]);
    }

    #[test]
    fn popup_cycles_wrap_audio_and_subtitles() {
        let audio = audio_cycle_commands(3);
        // Includes SetStream and temp-GPR updates/wrap to 1 without cascading.
        assert!(audio.contains(&hdmv::set_streams_gpr(POPUP_SETSTREAM_GPR)));
        assert!(audio.contains(&hdmv::set_gpr(POPUP_NEXT_GPR, 1)));
        assert!(audio.contains(&hdmv::set_gpr(POPUP_NEXT_GPR, 2)));
        assert!(audio.contains(&hdmv::set_gpr(POPUP_NEXT_GPR, 3)));
        assert!(audio.contains(&hdmv::move_gpr_reg(POPUP_AUDIO_GPR, POPUP_NEXT_GPR)));
        assert!(!audio.contains(&hdmv::set_gpr(POPUP_AUDIO_GPR, 1)));
        assert!(audio.contains(&hdmv::add_gpr_reg(POPUP_SETSTREAM_GPR, POPUP_SUBTITLE_GPR)));
        assert_eq!(audio_cycle_commands(1), vec![hdmv::nop()]);

        let subs = subtitle_cycle_commands(2);
        assert!(subs.contains(&hdmv::set_gpr(POPUP_NEXT_GPR, 0xC001)));
        assert!(subs.contains(&hdmv::set_gpr(POPUP_NEXT_GPR, 0xC002)));
        assert!(subs.contains(&hdmv::set_gpr(POPUP_NEXT_GPR, 0)));
        assert!(subs.contains(&hdmv::move_gpr_reg(POPUP_SUBTITLE_GPR, POPUP_NEXT_GPR)));
        assert!(!subs.contains(&hdmv::set_gpr(POPUP_SUBTITLE_GPR, 0xC001)));
        assert!(subs.contains(&hdmv::set_streams_gpr(POPUP_SUBTITLE_GPR)));
    }

    #[test]
    fn popup_ig_stream_generates_expected_segments_and_buttons() {
        let theme = MenuTheme::plain(crate::project::MenuTemplate::Classic);
        let video = VideoAttr::from_fps_resolution((24000, 1001), OutputResolution::P1080).unwrap();
        let raw = popup_ig_stream(theme, OutputResolution::P1080, &video, 2, 2).unwrap();
        let segments = ig_segment_payloads(&raw).unwrap();
        assert_eq!(segments.len(), 18); // ICS + PDS + 5 buttons * 3 pictures + END
        assert_eq!(segments.first().unwrap()[0], crate::ig::ICS);
        assert_eq!(segments.last().unwrap()[0], crate::ig::END);
        assert_eq!(popup_button_rects().len(), 5);
        assert_eq!(popup_buttons(theme, OutputResolution::P1080, 2, 2).len(), 5);
    }
}
