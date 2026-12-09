//! Procedurally drawn app icon (gradient tile + chat bubble with a "T"),
//! so the app ships without any binary assets.

use std::path::Path;

const STOPS: [(f32, [f32; 3]); 5] = [
    (0.00, [254.0, 218.0, 117.0]),
    (0.25, [250.0, 126.0, 30.0]),
    (0.50, [214.0, 41.0, 118.0]),
    (0.75, [150.0, 47.0, 191.0]),
    (1.00, [79.0, 91.0, 213.0]),
];

fn gradient(t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    for w in STOPS.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let k = (t - t0) / (t1 - t0);
            return [
                c0[0] + (c1[0] - c0[0]) * k,
                c0[1] + (c1[1] - c0[1]) * k,
                c0[2] + (c1[2] - c0[2]) * k,
            ];
        }
    }
    STOPS[4].1
}

fn in_rounded_square(x: f32, y: f32, r: f32) -> bool {
    let cx = x.clamp(r, 1.0 - r);
    let cy = y.clamp(r, 1.0 - r);
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

fn in_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let sign = |p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)| {
        (p1.0 - p3.0) * (p2.1 - p3.1) - (p2.0 - p3.0) * (p1.1 - p3.1)
    };
    let d1 = sign(p, a, b);
    let d2 = sign(p, b, c);
    let d3 = sign(p, c, a);
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

/// Is this (normalised) point part of the white foreground glyph?
fn in_glyph(x: f32, y: f32) -> bool {
    let (cx, cy) = (0.5, 0.47);
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    let ring = (0.215..=0.30).contains(&d);
    let tail = in_triangle((x, y), (0.27, 0.60), (0.40, 0.72), (0.19, 0.83));
    let t_bar = (0.385..=0.615).contains(&x) && (0.355..=0.415).contains(&y);
    let t_stem = (0.47..=0.53).contains(&x) && (0.355..=0.60).contains(&y);
    ring || tail || t_bar || t_stem
}

/// Render the icon as straight RGBA8 at `size`×`size`.
pub fn rgba(size: u32) -> Vec<u8> {
    const SS: u32 = 4; // 4x4 supersampling for smooth edges
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let s = size as f32;
    for py in 0..size {
        for px in 0..size {
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / s;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / s;
                    if !in_rounded_square(x, y, 0.23) {
                        continue;
                    }
                    let c = if in_glyph(x, y) {
                        [255.0, 255.0, 255.0]
                    } else {
                        gradient((x + (1.0 - y)) / 2.0)
                    };
                    r += c[0];
                    g += c[1];
                    b += c[2];
                    a += 1.0;
                }
            }
            let n = (SS * SS) as f32;
            if a > 0.0 {
                out.extend_from_slice(&[
                    (r / a) as u8,
                    (g / a) as u8,
                    (b / a) as u8,
                    (a / n * 255.0) as u8,
                ]);
            } else {
                out.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    out
}

/// Encode the icon as PNG bytes.
pub fn png_bytes(size: u32) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, size, size);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(std::io::Error::other)?;
        writer
            .write_image_data(&rgba(size))
            .map_err(std::io::Error::other)?;
    }
    Ok(out)
}

/// Write the icon as a PNG file (the taskbar/app registration points at it).
pub fn write_png(path: &Path, size: u32) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, png_bytes(size)?)
}

/// A Windows .ico holding the icon at several sizes (PNG-compressed entries).
/// Used by build.rs to embed the icon in the .exe.
#[allow(dead_code)]
pub fn ico_bytes() -> std::io::Result<Vec<u8>> {
    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| png_bytes(s)).collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, img) in sizes.iter().zip(&images) {
        let dim = if *s >= 256 { 0u8 } else { *s as u8 }; // 0 means 256
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in &images {
        out.extend_from_slice(img);
    }
    Ok(out)
}
