use anyhow::{Result, bail};
use image::RgbaImage;
use std::collections::HashMap;

pub const ICS: u8 = 0x18;
pub const PDS: u8 = 0x14;
pub const ODS: u8 = 0x15;
pub const END: u8 = 0x80;
pub const NO_OBJECT: u16 = 0xFFFF;
pub const MAX_SEGMENT: usize = 65535;
pub const DIRECTIONS: [&str; 4] = ["up", "down", "left", "right"];

#[derive(Clone)]
pub struct Button {
    pub id: String,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub normal: Option<RgbaImage>,
    pub selected: RgbaImage,
    pub activated: Option<RgbaImage>,
    pub commands: Vec<[u8; 12]>,
    pub auto: bool,
    /// Optional explicit navigation, in up/down/left/right order.
    pub nav: [Option<usize>; 4],
}

impl Button {
    pub fn new(
        id: impl Into<String>,
        x: u16,
        y: u16,
        normal: RgbaImage,
        selected: RgbaImage,
        commands: Vec<[u8; 12]>,
    ) -> Self {
        let w = selected.width() as u16;
        let h = selected.height() as u16;
        Self {
            id: id.into(),
            x,
            y,
            w,
            h,
            normal: Some(normal),
            selected,
            activated: None,
            commands,
            auto: false,
            nav: [None, None, None, None],
        }
    }
}

/// Interactive graphics composition delivery/UI model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IgModel {
    /// Multiplexed into a clip, always-on (menu clips).
    AlwaysOnMultiplexed,
    /// Preloaded out-of-mux clip, pop-up UI (feature pop-up menus).
    PreloadedPopup,
}

pub fn ig_stream(
    buttons: &[Button],
    frame_rate_code: u8,
    default: usize,
    width: u16,
    height: u16,
) -> Result<Vec<u8>> {
    ig_stream_with_model(
        buttons,
        frame_rate_code,
        default,
        width,
        height,
        IgModel::AlwaysOnMultiplexed,
    )
}

/// Generate a preloaded pop-up menu interactive graphics stream.
pub fn popup_ig_stream(
    buttons: &[Button],
    frame_rate_code: u8,
    default: usize,
    width: u16,
    height: u16,
) -> Result<Vec<u8>> {
    ig_stream_with_model(
        buttons,
        frame_rate_code,
        default,
        width,
        height,
        IgModel::PreloadedPopup,
    )
}

pub fn ig_stream_with_model(
    buttons: &[Button],
    frame_rate_code: u8,
    default: usize,
    width: u16,
    height: u16,
    model: IgModel,
) -> Result<Vec<u8>> {
    if buttons.is_empty() {
        bail!("a menu needs at least one button");
    }
    if default >= buttons.len() {
        bail!(
            "default button {} is outside the menu ({} buttons)",
            default,
            buttons.len()
        );
    }
    let ids: Vec<&str> = buttons.iter().map(|b| b.id.as_str()).collect();
    let mut seen = HashMap::new();
    for (i, id) in ids.iter().enumerate() {
        if seen.insert(*id, i).is_some() {
            bail!("duplicate button id {id:?}");
        }
    }
    for b in buttons {
        if b.x as u32 + b.w as u32 > width as u32 || b.y as u32 + b.h as u32 > height as u32 {
            bail!("button {:?} is outside the menu frame", b.id);
        }
        let expected = b.w as usize * b.h as usize * 4;
        for (name, pic) in [
            ("normal", b.normal.as_ref()),
            ("selected", Some(&b.selected)),
            ("activated", b.activated.as_ref()),
        ] {
            if let Some(pic) = pic {
                if pic.width() != b.w as u32 || pic.height() != b.h as u32 {
                    bail!(
                        "button {:?} {name} picture is {}x{}, expected {}x{}",
                        b.id,
                        pic.width(),
                        pic.height(),
                        b.w,
                        b.h
                    );
                }
                if pic.as_raw().len() != expected {
                    bail!("button {:?} {name} picture has unexpected data", b.id);
                }
            }
        }
        for (direction, target) in b.nav.iter().enumerate() {
            if let Some(target) = target {
                if *target >= buttons.len() {
                    bail!(
                        "button {:?} navigation {} points outside the menu",
                        b.id,
                        direction
                    );
                }
            }
        }
    }

    let nav = auto_nav(buttons);
    let mut pictures: Vec<RgbaImage> = Vec::new();
    let has_normal = buttons.iter().any(|b| b.normal.is_some());
    for b in buttons {
        pictures.push(
            b.normal
                .clone()
                .unwrap_or_else(|| RgbaImage::new(b.w as u32, b.h as u32)),
        );
        pictures.push(b.selected.clone());
        pictures.push(b.activated.clone().unwrap_or_else(|| b.selected.clone()));
    }
    let (palette, indexed) = quantize(&pictures);

    let mut objects = Vec::new();
    let mut button_bodies = Vec::new();
    for (k, b) in buttons.iter().enumerate() {
        let mut oids = [NO_OBJECT; 3];
        for slot in 0..3 {
            let skip = slot == 0 && !has_normal;
            if skip {
                continue;
            }
            let oid = (3 * k + slot) as u16;
            objects.extend(objects_for(oid, &indexed[3 * k + slot], b.w, b.h)?);
            oids[slot] = oid;
        }
        let n_oid = oids[0];
        let mut body = Vec::new();
        body.extend_from_slice(&(k as u16).to_be_bytes());
        body.extend_from_slice(&((k + 1) as u16).to_be_bytes());
        body.push(if b.auto { 0x80 } else { 0 });
        body.extend_from_slice(&b.x.to_be_bytes());
        body.extend_from_slice(&b.y.to_be_bytes());
        for d in 0..4 {
            let to = nav[k][d].unwrap_or(k);
            body.extend_from_slice(&(to as u16).to_be_bytes());
        }
        body.extend_from_slice(&n_oid.to_be_bytes());
        body.extend_from_slice(&n_oid.to_be_bytes());
        body.push(0);
        body.push(0xFF);
        body.extend_from_slice(&oids[1].to_be_bytes());
        body.extend_from_slice(&oids[1].to_be_bytes());
        body.push(0);
        body.push(0xFF);
        body.extend_from_slice(&oids[2].to_be_bytes());
        body.extend_from_slice(&oids[2].to_be_bytes());
        body.extend_from_slice(&(b.commands.len() as u16).to_be_bytes());
        for cmd in &b.commands {
            body.extend_from_slice(cmd);
        }
        button_bodies.push((k as u16, body));
    }

    let mut page = Vec::new();
    page.extend_from_slice(&[0, 0]);
    page.extend_from_slice(&[0u8; 8]);
    page.extend_from_slice(&[0, 0]);
    page.extend_from_slice(&[0, 0]);
    page.push(0);
    page.extend_from_slice(&(default as u16).to_be_bytes());
    page.extend_from_slice(&NO_OBJECT.to_be_bytes());
    page.push(0);
    page.push(buttons.len() as u8);
    for (id, body) in &button_bodies {
        page.extend_from_slice(&id.to_be_bytes());
        page.push(1); // overlap group
        page.extend_from_slice(body);
    }

    let mut body = Vec::new();
    match model {
        // stream_model=0 (multiplexed), ui_model=0 (always-on), followed by
        // the two 33-bit timeout fields (both zero: never time out).
        IgModel::AlwaysOnMultiplexed => {
            body.push(0x00);
            body.extend_from_slice(&[0u8; 10]);
        }
        // stream_model=1 (non-multiplexed/preloaded), ui_model=1 (pop-up).
        // Preloaded streams omit the composition/selection timeout fields.
        IgModel::PreloadedPopup => body.push(0xC0),
    }
    body.extend_from_slice(&[0, 0, 0]);
    body.push(1);
    body.extend_from_slice(&page);

    let mut ics = Vec::new();
    ics.extend_from_slice(&width.to_be_bytes());
    ics.extend_from_slice(&height.to_be_bytes());
    ics.push(frame_rate_code << 4);
    ics.extend_from_slice(&0u16.to_be_bytes());
    ics.push(0x80);
    ics.push(0xC0);
    put_u24(&mut ics, body.len());
    ics.extend_from_slice(&body);

    let mut pds = Vec::new();
    pds.extend_from_slice(&[0, 0]);
    for color in &palette {
        pds.extend_from_slice(color);
    }

    let mut out = Vec::new();
    out.extend_from_slice(&segment(ICS, &ics));
    out.extend_from_slice(&segment(PDS, &pds));
    out.extend_from_slice(&objects);
    out.extend_from_slice(&segment(END, &[]));
    Ok(out)
}

fn objects_for(oid: u16, indexed: &[u8], w: u16, h: u16) -> Result<Vec<u8>> {
    let coded = rle(indexed, w as usize, h as usize);
    let mut payload = Vec::with_capacity(coded.len() + 4);
    payload.extend_from_slice(&w.to_be_bytes());
    payload.extend_from_slice(&h.to_be_bytes());
    payload.extend_from_slice(&coded);
    // Each ODS fragment carries object_id, version, sequence flags and a
    // 24-bit data-length field before its fragment payload. The decoder joins
    // fragments by stripping those 7 header bytes from later fragments, so the
    // first fragment's length must describe the whole concatenated payload.
    let chunk_size = MAX_SEGMENT - 7;
    let chunks: Vec<&[u8]> = payload.chunks(chunk_size).collect();
    let mut out = Vec::new();
    for (k, chunk) in chunks.iter().enumerate() {
        let flags =
            (if k == 0 { 0x80 } else { 0 }) | (if k == chunks.len() - 1 { 0x40 } else { 0 });
        let mut body = Vec::new();
        body.extend_from_slice(&oid.to_be_bytes());
        body.push(0);
        body.push(flags);
        let declared = if k == 0 { payload.len() } else { chunk.len() };
        put_u24(&mut body, declared);
        body.extend_from_slice(chunk);
        out.extend_from_slice(&segment(ODS, &body));
    }
    Ok(out)
}

fn segment(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"PG");
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.push(kind);
    out.extend_from_slice(&(data.len() as u16).to_be_bytes());
    out.extend_from_slice(data);
    out
}

fn put_u24(out: &mut Vec<u8>, v: usize) {
    out.push(((v >> 16) & 0xFF) as u8);
    out.push(((v >> 8) & 0xFF) as u8);
    out.push((v & 0xFF) as u8);
}

fn quantize(images: &[RgbaImage]) -> (Vec<[u8; 5]>, Vec<Vec<u8>>) {
    let mut bits = 5u8;
    let mut alpha_bits = 4u8;
    let (keys, map) = loop {
        let mut counts: HashMap<[u8; 4], u32> = HashMap::new();
        for img in images {
            for px in img.pixels() {
                let a = px.0[3];
                if a == 0 {
                    continue;
                }
                let key = quant_key(px.0, bits, alpha_bits);
                *counts.entry(key).or_insert(0) += 1;
            }
        }
        if counts.len() <= 255 || bits <= 1 {
            let mut ordered: Vec<([u8; 4], u32)> = counts.into_iter().collect();
            ordered.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            let mut map = HashMap::new();
            for (i, (key, _)) in ordered.iter().enumerate() {
                map.insert(*key, (i + 1) as u8);
            }
            let keys = ordered.into_iter().map(|(k, _)| k).collect::<Vec<_>>();
            break (keys, map);
        }
        if bits > 3 {
            bits -= 1;
        } else if alpha_bits > 2 {
            alpha_bits -= 1;
        } else {
            bits -= 1;
        }
    };

    let mut palette = vec![[0u8, 16, 128, 128, 0]];
    for key in &keys {
        let [r, g, b, a] = *key;
        let (y, cb, cr) = ycbcr([r, g, b]);
        palette.push([0, y, cr, cb, a]);
    }
    // The first byte of each palette entry is written by the caller's index;
    // fill it with the 1-based index.
    for (i, entry) in palette.iter_mut().enumerate().skip(1) {
        entry[0] = i as u8;
    }

    let mut indexed_images = Vec::new();
    for img in images {
        let mut out = Vec::with_capacity(img.width() as usize * img.height() as usize);
        for px in img.pixels() {
            if px.0[3] == 0 {
                out.push(0);
            } else {
                let key = quant_key(px.0, bits, alpha_bits);
                out.push(*map.get(&key).unwrap_or(&0));
            }
        }
        indexed_images.push(out);
    }
    (palette, indexed_images)
}

fn quant_key(rgba: [u8; 4], bits: u8, alpha_bits: u8) -> [u8; 4] {
    let shift = 8 - bits;
    let ashift = 8 - alpha_bits;
    let mask = if shift == 8 { 0 } else { 0xFFu8 << shift };
    let amask = if ashift == 8 { 0 } else { 0xFFu8 << ashift };
    [
        rgba[0] & mask,
        rgba[1] & mask,
        rgba[2] & mask,
        rgba[3] & amask,
    ]
}

fn ycbcr(rgb: [u8; 3]) -> (u8, u8, u8) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let cb = (b - y) / 1.8556;
    let cr = (r - y) / 1.5748;
    (
        (16.0 + 219.0 * y).round().clamp(0.0, 255.0) as u8,
        (128.0 + 224.0 * cb).round().clamp(0.0, 255.0) as u8,
        (128.0 + 224.0 * cr).round().clamp(0.0, 255.0) as u8,
    )
}

fn rle(idx: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for y in 0..h {
        let row = &idx[y * w..(y + 1) * w];
        let mut i = 0;
        while i < row.len() {
            let color = row[i];
            let mut n = 1;
            while i + n < row.len() && row[i + n] == color {
                n += 1;
            }
            let mut left = n;
            while left > 0 {
                let k = left.min(16383);
                if color == 0 {
                    if k < 64 {
                        out.extend_from_slice(&[0, k as u8]);
                    } else {
                        out.extend_from_slice(&[0, 0x40 | ((k >> 8) as u8), (k & 0xFF) as u8]);
                    }
                } else if k < 3 {
                    for _ in 0..k {
                        out.push(color);
                    }
                } else if k < 64 {
                    out.extend_from_slice(&[0, 0x80 | (k as u8), color]);
                } else {
                    out.extend_from_slice(&[0, 0xC0 | ((k >> 8) as u8), (k & 0xFF) as u8, color]);
                }
                left -= k;
            }
            i += n;
        }
        out.extend_from_slice(&[0, 0]);
    }
    out
}

fn auto_nav(buttons: &[Button]) -> Vec<[Option<usize>; 4]> {
    let centres: Vec<(f32, f32)> = buttons
        .iter()
        .map(|b| (b.x as f32 + b.w as f32 / 2.0, b.y as f32 + b.h as f32 / 2.0))
        .collect();
    let mut out = vec![[None; 4]; buttons.len()];
    for (i, b) in buttons.iter().enumerate() {
        for (d, dir) in DIRECTIONS.iter().enumerate() {
            if let Some(explicit) = b.nav[d] {
                out[i][d] = Some(explicit);
                continue;
            }
            let (cx, cy) = centres[i];
            let mut best = i;
            let mut best_score = f32::INFINITY;
            for (j, &(ox, oy)) in centres.iter().enumerate() {
                if j == i {
                    continue;
                }
                let (along, across) = match *dir {
                    "up" => (cy - oy, (ox - cx).abs()),
                    "down" => (oy - cy, (ox - cx).abs()),
                    "left" => (cx - ox, (oy - cy).abs()),
                    _ => (ox - cx, (oy - cy).abs()),
                };
                if along <= 0.0 {
                    continue;
                }
                let score = along + 2.0 * across;
                if score < best_score {
                    best_score = score;
                    best = j;
                }
            }
            out[i][d] = Some(best);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn ig_stream_has_ics_pds_ods_and_end() {
        let normal = RgbaImage::from_pixel(8, 8, Rgba([30, 90, 200, 255]));
        let selected = RgbaImage::from_pixel(8, 8, Rgba([240, 240, 240, 255]));
        let button = Button::new(
            "play",
            100,
            100,
            normal,
            selected,
            vec![crate::hdmv::jump_title(1)],
        );
        let data = ig_stream(&[button], 1, 0, 1920, 1080).unwrap();
        let mut pos = 0;
        let mut kinds = Vec::new();
        while pos < data.len() {
            assert_eq!(&data[pos..pos + 2], b"PG");
            let kind = data[pos + 10];
            let len = u16::from_be_bytes([data[pos + 11], data[pos + 12]]) as usize;
            kinds.push(kind);
            pos += 13 + len;
        }
        assert!(kinds.contains(&ICS));
        assert!(kinds.contains(&PDS));
        assert!(kinds.contains(&ODS));
        assert_eq!(kinds.last(), Some(&END));
    }
}
