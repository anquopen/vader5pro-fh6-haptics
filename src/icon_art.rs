//! Procedural monochrome brand emblem: a steering wheel crossed with a gamepad
//! in Material 3 Expressive style. Shared by `build.rs` (Windows ICO resource)
//! and the runtime window icon / header painter.

/// Sizes packed into the generated Windows `.ico`.
pub const ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

const TILE: (u8, u8, u8) = (0x15, 0x15, 0x17);
const TILE_BORDER: (u8, u8, u8) = (0x2A, 0x2A, 0x30);
const EMBLEM: (u8, u8, u8) = (0xF4, 0xF4, 0xF6);

#[inline]
fn sd_round_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let dx = (px - cx).abs() - (hx - r);
    let dy = (py - cy).abs() - (hy - r);
    let ax = dx.max(0.0);
    let ay = dy.max(0.0);
    ax.hypot(ay) + dx.max(dy).min(0.0) - r
}

#[inline]
fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    (px - cx).hypot(py - cy) - r
}

#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay).max(1e-6)).clamp(0.0, 1.0);
    (pax - bax * h).hypot(pay - bay * h) - r
}

#[inline]
fn in_wheel(px: f32, py: f32) -> bool {
    // Steering wheel: outer rim, hub and two upper spokes.
    let cx = 0.0;
    let cy = -0.05;
    let ring = ((px - cx).hypot(py - cy) - 0.66).abs() <= 0.085;
    let hub = sd_circle(px, py, 0.0, -0.05, 0.16) <= 0.0;
    let left_spoke = sd_round_box(px, py, -0.36, -0.05, 0.29, 0.055, 0.055) <= 0.0;
    let right_spoke = sd_round_box(px, py, 0.36, -0.05, 0.29, 0.055, 0.055) <= 0.0;
    let lower_spoke = sd_round_box(px, py, 0.0, 0.08, 0.055, 0.17, 0.055) <= 0.0;
    ring || hub || left_spoke || right_spoke || lower_spoke
}

#[inline]
fn in_gamepad(px: f32, py: f32) -> bool {
    // Rounded controller body with two angled grips.
    let body = sd_round_box(px, py, 0.0, 0.36, 0.56, 0.20, 0.17) <= 0.0;
    let left_grip = sd_segment(px, py, -0.40, 0.42, -0.52, 0.60, 0.155) <= 0.0;
    let right_grip = sd_segment(px, py, 0.40, 0.42, 0.52, 0.60, 0.155) <= 0.0;
    body || left_grip || right_grip
}

#[inline]
fn in_gamepad_cutout(px: f32, py: f32) -> bool {
    // D-pad plus on the left, two face buttons on the right.
    let dpad_h = sd_round_box(px, py, -0.27, 0.34, 0.105, 0.036, 0.03) <= 0.0;
    let dpad_v = sd_round_box(px, py, -0.27, 0.34, 0.036, 0.105, 0.03) <= 0.0;
    let btn_a = sd_circle(px, py, 0.22, 0.30, 0.048) <= 0.0;
    let btn_b = sd_circle(px, py, 0.36, 0.41, 0.048) <= 0.0;
    dpad_h || dpad_v || btn_a || btn_b
}

/// Returns unpremultiplied RGBA for one normalized point `(px, py)` in `[-1, 1]`.
#[inline]
fn sample_rgba(px: f32, py: f32) -> [u8; 4] {
    let tile = sd_round_box(px, py, 0.0, 0.0, 0.92, 0.92, 0.26);
    if tile > 0.0 {
        return [0, 0, 0, 0];
    }
    let inner = sd_round_box(px, py, 0.0, 0.0, 0.86, 0.86, 0.23);
    if inner > 0.0 {
        return [TILE_BORDER.0, TILE_BORDER.1, TILE_BORDER.2, 0xFF];
    }
    if in_gamepad(px, py) {
        if in_gamepad_cutout(px, py) {
            return [TILE.0, TILE.1, TILE.2, 0xFF];
        }
        return [EMBLEM.0, EMBLEM.1, EMBLEM.2, 0xFF];
    }
    if in_wheel(px, py) {
        return [EMBLEM.0, EMBLEM.1, EMBLEM.2, 0xFF];
    }
    [TILE.0, TILE.1, TILE.2, 0xFF]
}

/// Renders the emblem as an RGBA8 buffer (`size * size * 4`) with 4x4 supersampling.
pub fn render_icon_rgba(size: u32) -> Vec<u8> {
    let size = size.max(4) as usize;
    let mut out = vec![0u8; size * size * 4];
    const SS: usize = 4;
    let inv_n = 1.0 / (SS * SS) as f32;
    for y in 0..size {
        for x in 0..size {
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;
            for sy in 0..SS {
                for sx in 0..SS {
                    let fx = (x as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32;
                    let fy = (y as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32;
                    let px = fx * 2.0 - 1.0;
                    let py = fy * 2.0 - 1.0;
                    let [r, g, b, a] = sample_rgba(px, py);
                    let af = a as f32 / 255.0;
                    // Premultiplied accumulation avoids dark fringes on edges.
                    acc_r += r as f32 * af;
                    acc_g += g as f32 * af;
                    acc_b += b as f32 * af;
                    acc_a += af;
                }
            }
            let i = (y * size + x) * 4;
            let alpha = acc_a * inv_n;
            if alpha > 0.001 {
                out[i] = (acc_r / acc_a).round().clamp(0.0, 255.0) as u8;
                out[i + 1] = (acc_g / acc_a).round().clamp(0.0, 255.0) as u8;
                out[i + 2] = (acc_b / acc_a).round().clamp(0.0, 255.0) as u8;
                out[i + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Packs RGBA pixels into a 32-bit bottom-up DIB with an AND mask (ICO entry).
fn encode_dib(rgba: &[u8], size: u32) -> Vec<u8> {
    let s = size as usize;
    let mask_row = ((size + 31) / 32) * 4;
    let mask_len = mask_row as usize * s;
    let mut out = Vec::with_capacity(40 + s * s * 4 + mask_len);
    push_u32(&mut out, 40); // BITMAPINFOHEADER size
    push_u32(&mut out, size); // width
    push_u32(&mut out, size * 2); // height = XOR + AND
    push_u16(&mut out, 1); // planes
    push_u16(&mut out, 32); // bit count
    push_u32(&mut out, 0); // BI_RGB
    push_u32(&mut out, (s * s * 4 + mask_len) as u32);
    push_u32(&mut out, 0); // x ppm
    push_u32(&mut out, 0); // y ppm
    push_u32(&mut out, 0); // colors used
    push_u32(&mut out, 0); // important colors
                           // XOR bitmap: bottom-up BGRA.
    for y in (0..s).rev() {
        for x in 0..s {
            let i = (y * s + x) * 4;
            out.push(rgba[i + 2]); // B
            out.push(rgba[i + 1]); // G
            out.push(rgba[i]); // R
            out.push(rgba[i + 3]); // A
        }
    }
    // AND mask: zeros (alpha channel handles transparency).
    out.resize(out.len() + mask_len, 0);
    out
}

/// Builds a complete Windows `.ico` containing all [`ICON_SIZES`].
pub fn render_icon_ico() -> Vec<u8> {
    let mut images: Vec<(u32, Vec<u8>)> = Vec::new();
    for size in ICON_SIZES {
        let rgba = render_icon_rgba(size);
        images.push((size, encode_dib(&rgba, size)));
    }
    let mut out = Vec::new();
    push_u16(&mut out, 0); // reserved
    push_u16(&mut out, 1); // type: icon
    push_u16(&mut out, images.len() as u16);
    let mut offset = 6u32 + 16u32 * images.len() as u32;
    for (size, data) in &images {
        let dim = if *size >= 256 { 0u8 } else { *size as u8 };
        out.push(dim); // width
        out.push(dim); // height
        out.push(0); // palette count
        out.push(0); // reserved
        push_u16(&mut out, 1); // planes
        push_u16(&mut out, 32); // bit count
        push_u32(&mut out, data.len() as u32);
        push_u32(&mut out, offset);
        offset += data.len() as u32;
    }
    for (_, data) in images {
        out.extend_from_slice(&data);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_buffer_has_expected_shape_and_transparent_corners() {
        let rgba = render_icon_rgba(32);
        assert_eq!(rgba.len(), 32 * 32 * 4);
        // Corner is outside the rounded tile -> fully transparent.
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
        // Center is inside the emblem (or dark cutout) -> opaque.
        let c = ((16 * 32) + 16) * 4;
        assert_eq!(rgba[c + 3], 255);
        // Some bright emblem pixels exist.
        assert!(rgba.chunks_exact(4).any(|p| p[0] > 200 && p[3] == 255));
        // Monochrome family: only the tile's subtle blue-grey tint (2/255) is allowed.
        assert!(rgba
            .chunks_exact(4)
            .filter(|p| p[3] > 200)
            .all(|p| p[0].abs_diff(p[1]) <= 4 && p[1].abs_diff(p[2]) <= 8));
    }

    #[test]
    fn ico_contains_all_sizes_with_valid_directory() {
        let ico = render_icon_ico();
        assert!(ico.len() > 50_000);
        assert_eq!(u16::from_le_bytes([ico[0], ico[1]]), 0);
        assert_eq!(u16::from_le_bytes([ico[2], ico[3]]), 1);
        assert_eq!(
            u16::from_le_bytes([ico[4], ico[5]]) as usize,
            ICON_SIZES.len()
        );
        for (i, size) in ICON_SIZES.iter().enumerate() {
            let e = 6 + i * 16;
            let dim = if *size >= 256 { 0 } else { *size as u8 };
            assert_eq!(ico[e], dim);
            assert_eq!(ico[e + 1], dim);
            let bytes = u32::from_le_bytes([ico[e + 8], ico[e + 9], ico[e + 10], ico[e + 11]]);
            let offset = u32::from_le_bytes([ico[e + 12], ico[e + 13], ico[e + 14], ico[e + 15]]);
            assert_eq!(
                &ico[offset as usize..offset as usize + 4],
                &40u32.to_le_bytes()
            );
            assert_eq!(
                bytes as usize,
                40 + (*size as usize) * (*size as usize) * 4
                    + (((size + 31) / 32) * 4 * size) as usize
            );
        }
    }
}
