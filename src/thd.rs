use anyhow::{Context, Result, bail};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

// AC-3 frame size table (16-bit words) from the ATSC A/52 syntax.
const AC3_FRAME_SIZES: [[u16; 3]; 38] = [
    [64, 69, 96],
    [64, 70, 96],
    [80, 87, 120],
    [80, 88, 120],
    [96, 104, 144],
    [96, 105, 144],
    [112, 121, 168],
    [112, 122, 168],
    [128, 139, 192],
    [128, 140, 192],
    [160, 174, 240],
    [160, 175, 240],
    [192, 208, 288],
    [192, 209, 288],
    [224, 243, 336],
    [224, 244, 336],
    [256, 278, 384],
    [256, 279, 384],
    [320, 348, 480],
    [320, 349, 480],
    [384, 417, 576],
    [384, 418, 576],
    [448, 487, 672],
    [448, 488, 672],
    [512, 557, 768],
    [512, 558, 768],
    [640, 696, 960],
    [640, 697, 960],
    [768, 835, 1152],
    [768, 836, 1152],
    [896, 975, 1344],
    [896, 976, 1344],
    [1024, 1114, 1536],
    [1024, 1115, 1536],
    [1152, 1253, 1728],
    [1152, 1254, 1728],
    [1280, 1393, 1920],
    [1280, 1394, 1920],
];

/// Build a Blu-ray TrueHD elementary stream containing both the AC-3 core
/// frames and the TrueHD/MLP access units. tsMuxeR's `A_AC3` reader uses the
/// interleaved AC-3 frames as the compatibility core and writes the AC-3 core
/// as PES extended stream id 0x76 and TrueHD data as 0x72.
///
/// Raw FFmpeg `-f truehd` output contains only TrueHD access units (40 samples
/// at 48 kHz, 80 at 96 kHz, 160 at 192 kHz — always 40 sample-times at 48 kHz).
/// AC-3 core frames cover 1536 sample-times at 48 kHz; they are interleaved at
/// their sample-clock boundaries.
pub fn interleave_truehd_ac3(truehd: &Path, ac3_core: &Path, out: &Path) -> Result<()> {
    let mut hd_reader =
        TrueHdFrameReader::new(BufReader::new(File::open(truehd).with_context(|| {
            format!("could not open TrueHD stream {}", truehd.display())
        })?));
    let mut ac3_reader =
        Ac3FrameReader::new(BufReader::new(File::open(ac3_core).with_context(|| {
            format!("could not open AC-3 core stream {}", ac3_core.display())
        })?));
    let Some(first_hd) = hd_reader.next_frame()? else {
        bail!("{} contains no TrueHD access units", truehd.display());
    };
    let _au_samples_48k = truehd_samples_per_au_48k(&first_hd)?;

    let mut writer = BufWriter::with_capacity(
        1 << 20,
        File::create(out).with_context(|| format!("could not create {}", out.display()))?,
    );
    let mut hd_next = Some(first_hd);
    let mut ac3_next = ac3_reader.next_frame()?;
    let mut hd_samples_48k: u64 = 0;
    let mut next_ac3_boundary: u64 = 0;
    loop {
        if ac3_next.is_some() && hd_samples_48k >= next_ac3_boundary {
            if let Some(frame) = ac3_next.take() {
                writer.write_all(&frame)?;
            }
            ac3_next = ac3_reader.next_frame()?;
            next_ac3_boundary += 1536;
        } else if let Some(frame) = hd_next.take() {
            writer.write_all(&frame)?;
            hd_samples_48k += 40;
            hd_next = hd_reader.next_frame()?;
        } else if let Some(frame) = ac3_next.take() {
            writer.write_all(&frame)?;
            ac3_next = ac3_reader.next_frame()?;
            next_ac3_boundary += 1536;
        } else {
            break;
        }
    }
    writer.flush()?;
    Ok(())
}

/// Every supported TrueHD/MLP access unit represents 40 samples at 48 kHz
/// (80 at 96 kHz, 160 at 192 kHz). Verify the major-sync rate code.
fn truehd_samples_per_au_48k(frame: &[u8]) -> Result<u64> {
    if frame.len() < 12 {
        bail!("TrueHD access unit is too short for its major sync header");
    }
    if frame[4..7] != [0xf8, 0x72, 0x6f] {
        bail!("TrueHD access unit major sync is missing");
    }
    let ratebits = match frame[7] {
        0xba => (frame[8] >> 4) & 0x0f,
        0xbb => (frame[9] >> 4) & 0x0f,
        other => bail!("unexpected MLP stream type {other:#04x}"),
    };
    if !matches!(ratebits, 0..=2) {
        bail!("unsupported TrueHD/MLP sample-rate code {ratebits}");
    }
    Ok(40)
}

struct TrueHdFrameReader<R: Read> {
    reader: R,
}

impl<R: Read> TrueHdFrameReader<R> {
    fn new(reader: R) -> Self {
        Self { reader }
    }

    fn next_frame(&mut self) -> Result<Option<Vec<u8>>> {
        let mut first = [0u8; 1];
        if self.reader.read(&mut first)? == 0 {
            return Ok(None);
        }
        let mut second = [0u8; 1];
        self.reader
            .read_exact(&mut second)
            .context("truncated TrueHD access-unit length")?;
        let words = (((first[0] as usize) << 8) | second[0] as usize) & 0x0fff;
        let len = words * 2;
        if len < 4 {
            bail!("invalid TrueHD access-unit length {len}");
        }
        let mut frame = vec![0u8; len];
        frame[0] = first[0];
        frame[1] = second[0];
        self.reader
            .read_exact(&mut frame[2..])
            .context("truncated TrueHD access unit")?;
        Ok(Some(frame))
    }
}

struct Ac3FrameReader<R: Read> {
    reader: R,
}

impl<R: Read> Ac3FrameReader<R> {
    fn new(reader: R) -> Self {
        Self { reader }
    }

    fn next_frame(&mut self) -> Result<Option<Vec<u8>>> {
        let mut first = [0u8; 1];
        if self.reader.read(&mut first)? == 0 {
            return Ok(None);
        }
        let mut head = [0u8; 5];
        head[0] = first[0];
        self.reader
            .read_exact(&mut head[1..])
            .context("truncated AC-3 core frame header")?;
        if head[0] != 0x0b || head[1] != 0x77 {
            bail!("AC-3 core sync word missing at frame boundary");
        }
        let fscod = (head[4] >> 6) as usize;
        let frmsizecod = (head[4] & 0x3f) as usize;
        if fscod == 3 || frmsizecod > 37 {
            bail!("invalid AC-3 core frame header");
        }
        let len = AC3_FRAME_SIZES[frmsizecod][fscod] as usize * 2;
        if len < 5 {
            bail!("invalid AC-3 core frame size {len}");
        }
        let mut frame = vec![0u8; len];
        frame[..5].copy_from_slice(&head);
        self.reader
            .read_exact(&mut frame[5..])
            .context("truncated AC-3 core frame")?;
        Ok(Some(frame))
    }
}

/// Read just the first major-sync access unit from a raw TrueHD/MLP file to
/// validate the stream before core generation.
pub fn validate_truehd_stream(path: &Path) -> Result<()> {
    let mut reader = TrueHdFrameReader::new(BufReader::new(File::open(path)?));
    let Some(frame) = reader.next_frame()? else {
        bail!("{} contains no TrueHD access units", path.display());
    };
    truehd_samples_per_au_48k(&frame)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn truehd_au(size: usize) -> Vec<u8> {
        let mut au = vec![0u8; size];
        let words = (size / 2) as u16;
        au[0] = (words >> 8) as u8;
        au[1] = words as u8;
        au[4..8].copy_from_slice(&[0xf8, 0x72, 0x6f, 0xba]);
        au[8] = 0x00; // 48 kHz
        au
    }

    fn ac3_frame() -> Vec<u8> {
        // frmsizecod 0, fscod 0 -> 64 words = 128 bytes.
        let mut frame = vec![0u8; 128];
        frame[0] = 0x0b;
        frame[1] = 0x77;
        frame[4] = 0x00;
        frame
    }

    #[test]
    fn interleaves_core_and_truehd_by_sample_clock() {
        let dir = tempfile::tempdir().unwrap();
        let hd_path = dir.path().join("in.thd");
        let ac3_path = dir.path().join("core.ac3");
        let out_path = dir.path().join("combined.thd");
        let au = truehd_au(20);
        let ac3 = ac3_frame();
        let mut hd = Vec::new();
        for _ in 0..80 {
            hd.extend_from_slice(&au);
        }
        let mut core = Vec::new();
        for _ in 0..2 {
            core.extend_from_slice(&ac3);
        }
        std::fs::write(&hd_path, hd).unwrap();
        std::fs::write(&ac3_path, core).unwrap();

        interleave_truehd_ac3(&hd_path, &ac3_path, &out_path).unwrap();
        let out = std::fs::read(&out_path).unwrap();
        assert_eq!(out.len(), 128 * 2 + 20 * 80);
        assert_eq!(&out[..5], &ac3[..5]);
        // The first AC-3 frame is followed by 39 TrueHD access units (1560
        // sample-times), then the second AC-3 boundary arrives.
        assert_eq!(&out[128 + 39 * 20..128 + 39 * 20 + 2], &[0x0b, 0x77]);
    }
}
