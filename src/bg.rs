use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

use macroquad::prelude::*;

use crate::bundle::decode_base64;

const BG_SKY_JPG: &[u8] = include_bytes!("../assets/bg/sky.jpg");
const BG_MOUNTAIN_JPG: &[u8] = include_bytes!("../assets/bg/mountain.jpg");
const BG_FOREST_JPG: &[u8] = include_bytes!("../assets/bg/forest.jpg");
const BG_CAVE_JPG: &[u8] = include_bytes!("../assets/bg/cave.jpg");
const BG_CITY_JPG: &[u8] = include_bytes!("../assets/bg/city.jpg");

#[derive(Clone)]
pub struct BgImage {
    pub width: u16,
    pub height: u16,
    pub rgba: Arc<Vec<u8>>,
    pub texture: Option<Texture2D>,
    pub encoded_bytes: usize,
    pub is_preset: bool,
}

#[derive(Clone)]
struct DecodedBg {
    width: u16,
    height: u16,
    rgba: Arc<Vec<u8>>,
    encoded_bytes: usize,
}

impl DecodedBg {
    fn to_bg_image(&self) -> BgImage {
        BgImage::from_shared_rgba(self.width, self.height, Arc::clone(&self.rgba))
            .with_encoded_bytes(self.encoded_bytes)
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct BytesCacheKey {
    len: usize,
    hash1: u64,
    hash2: u64,
    fmt_tag: u8,
}

struct FileCacheEntry {
    len: u64,
    modified: Option<SystemTime>,
    decoded: DecodedBg,
}

#[derive(Default)]
struct BgDecodeCache {
    by_file: HashMap<PathBuf, FileCacheEntry>,
    by_bytes: HashMap<BytesCacheKey, DecodedBg>,
    decode_count: usize,
}

static BG_DECODE_CACHE: LazyLock<Mutex<BgDecodeCache>> =
    LazyLock::new(|| Mutex::new(BgDecodeCache::default()));

fn image_format_tag(fmt: Option<ImageFormat>) -> u8 {
    match fmt {
        None => 0,
        Some(ImageFormat::Png) => 1,
        Some(ImageFormat::Jpeg) => 2,
        Some(ImageFormat::Bmp) => 3,
        Some(ImageFormat::Tga) => 4,
        Some(ImageFormat::Gif) => 5,
        _ => 6,
    }
}

fn compute_bytes_cache_key(bytes: &[u8], fmt: Option<ImageFormat>) -> BytesCacheKey {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    let hash1 = hasher.finish();

    let mut fnv: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        fnv ^= b as u64;
        fnv = fnv.wrapping_mul(0x100000001b3);
    }

    BytesCacheKey {
        len: bytes.len(),
        hash1,
        hash2: fnv,
        fmt_tag: image_format_tag(fmt),
    }
}

#[cfg(test)]
pub fn bg_decode_count_for_test() -> usize {
    BG_DECODE_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .decode_count
}

impl BgImage {
    pub fn from_rgba(width: u16, height: u16, rgba: Vec<u8>) -> Self {
        Self {
            width,
            height,
            rgba: Arc::new(rgba),
            texture: None,
            encoded_bytes: 0,
            is_preset: false,
        }
    }

    pub fn from_shared_rgba(width: u16, height: u16, rgba: Arc<Vec<u8>>) -> Self {
        Self {
            width,
            height,
            rgba,
            texture: None,
            encoded_bytes: 0,
            is_preset: false,
        }
    }

    pub fn with_encoded_bytes(mut self, encoded_bytes: usize) -> Self {
        self.encoded_bytes = encoded_bytes;
        self
    }

    pub fn with_preset(mut self, is_preset: bool) -> Self {
        self.is_preset = is_preset;
        self
    }

    pub fn from_encoded_bytes(bytes: &[u8], fmt: Option<ImageFormat>) -> Result<Self, String> {
        let img = Image::from_file_with_format(bytes, fmt)
            .map_err(|e| format!("Failed to decode BG image: {:?}", e))?;
        Ok(Self::from_rgba(img.width, img.height, img.bytes).with_encoded_bytes(bytes.len()))
    }

    pub fn from_encoded_bytes_cached(bytes: &[u8], fmt: Option<ImageFormat>) -> Result<Self, String> {
        let key = compute_bytes_cache_key(bytes, fmt);
        let mut cache = BG_DECODE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = cache.by_bytes.get(&key) {
            return Ok(entry.to_bg_image());
        }
        let img = Image::from_file_with_format(bytes, fmt)
            .map_err(|e| format!("Failed to decode BG image: {:?}", e))?;
        let decoded = DecodedBg {
            width: img.width,
            height: img.height,
            rgba: Arc::new(img.bytes),
            encoded_bytes: bytes.len(),
        };
        cache.decode_count += 1;
        cache.by_bytes.insert(key, decoded.clone());
        Ok(decoded.to_bg_image())
    }

    pub fn build_texture(&mut self) {
        if self.texture.is_none() && self.width > 0 && self.height > 0 && !self.rgba.is_empty() {
            let tex = Texture2D::from_rgba8(self.width, self.height, &self.rgba);
            tex.set_filter(FilterMode::Linear);
            self.texture = Some(tex);
        }
    }
}

pub fn detect_image_format_from_path(path: &str) -> Option<ImageFormat> {
    let lower = path.trim().to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some(ImageFormat::Png)
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some(ImageFormat::Jpeg)
    } else if lower.ends_with(".bmp") {
        Some(ImageFormat::Bmp)
    } else if lower.ends_with(".tga") {
        Some(ImageFormat::Tga)
    } else if lower.ends_with(".gif") {
        Some(ImageFormat::Gif)
    } else {
        None
    }
}

/// `@BG` 画像をアスペクト比を維持したまま `(max_w, max_h)` 以内にリサイズして再エンコードする。
/// 既に収まっている場合は元のバイト列をそのまま返す。
pub fn resize_bg_bytes_to_fit(
    bytes: &[u8],
    fmt: Option<ImageFormat>,
    max_w: u32,
    max_h: u32,
) -> Result<Vec<u8>, String> {
    let max_w = max_w.max(1);
    let max_h = max_h.max(1);
    let img = Image::from_file_with_format(bytes, fmt)
        .map_err(|e| format!("Failed to decode @BG image for resize: {:?}", e))?;
    if img.width == 0 || img.height == 0 {
        return Err("BG image has zero dimensions".to_string());
    }
    if (img.width as u32) <= max_w && (img.height as u32) <= max_h {
        return Ok(bytes.to_vec());
    }

    let scale = (max_w as f64 / img.width as f64).min(max_h as f64 / img.height as f64);
    let new_w = ((img.width as f64 * scale).round() as u32).max(1);
    let new_h = ((img.height as f64 * scale).round() as u32).max(1);

    let src_rgba = image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes)
        .ok_or_else(|| "Failed to construct RGBA buffer for @BG resize".to_string())?;
    let resized = image::imageops::resize(
        &src_rgba,
        new_w,
        new_h,
        image::imageops::FilterType::Lanczos3,
    );

    let is_jpeg = fmt == Some(ImageFormat::Jpeg) || bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    let all_opaque = resized.pixels().all(|p| p[3] == 255);

    let mut out = Vec::new();
    if is_jpeg && all_opaque {
        let mut rgb = Vec::with_capacity((new_w as usize) * (new_h as usize) * 3);
        for p in resized.pixels() {
            rgb.push(p[0]);
            rgb.push(p[1]);
            rgb.push(p[2]);
        }
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
        encoder
            .encode(&rgb, new_w, new_h, image::ColorType::Rgb8)
            .map_err(|e| format!("Failed to encode resized JPEG @BG: {}", e))?;
    } else {
        let mut encoder = png::Encoder::new(&mut out, new_w, new_h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("Failed to write resized PNG @BG header: {}", e))?;
        writer
            .write_image_data(resized.as_raw())
            .map_err(|e| format!("Failed to encode resized PNG @BG: {}", e))?;
    }
    Ok(out)
}

fn validate_png_header(bytes: &[u8]) -> Result<(u16, u16), String> {
    const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 24 || bytes[0..8] != PNG_MAGIC || &bytes[12..16] != b"IHDR" {
        return Err("Invalid PNG header".to_string());
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if w == 0 || h == 0 {
        return Err("PNG has zero dimensions".to_string());
    }
    Ok((w.min(u16::MAX as u32) as u16, h.min(u16::MAX as u32) as u16))
}

fn validate_jpeg_header(bytes: &[u8]) -> Result<(u16, u16), String> {
    if bytes.len() < 3 || bytes[0] != 0xFF || bytes[1] != 0xD8 || bytes[2] != 0xFF {
        return Err("Invalid JPEG header".to_string());
    }
    // Scan JPEG markers for SOF0..SOF15 (excluding DHT 0xC4, JPG 0xC8, DAC 0xCC) to extract dimensions.
    let mut i = 2usize;
    while i + 1 < bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0x00 || marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
            continue;
        }
        if marker == 0xDA {
            // Start of Scan: image data follows, stop header scan.
            break;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 {
            break;
        }
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            if i + 7 <= bytes.len() {
                let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]);
                let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]);
                if w > 0 && h > 0 {
                    return Ok((w, h));
                }
            }
            break;
        }
        i = i.saturating_add(seg_len);
    }
    Ok((0, 0))
}

fn validate_gif_header(bytes: &[u8]) -> Result<(u16, u16), String> {
    if bytes.len() < 10 || (&bytes[0..6] != b"GIF87a" && &bytes[0..6] != b"GIF89a") {
        return Err("Invalid GIF header".to_string());
    }
    let w = u16::from_le_bytes([bytes[6], bytes[7]]);
    let h = u16::from_le_bytes([bytes[8], bytes[9]]);
    if w == 0 || h == 0 {
        return Err("GIF has zero dimensions".to_string());
    }
    Ok((w, h))
}

fn validate_bmp_header(bytes: &[u8]) -> Result<(u16, u16), String> {
    if bytes.len() < 26 || &bytes[0..2] != b"BM" {
        return Err("Invalid BMP header".to_string());
    }
    Ok((0, 0))
}

fn validate_tga_header(bytes: &[u8]) -> Result<(u16, u16), String> {
    if bytes.len() < 18 {
        return Err("Invalid TGA header".to_string());
    }
    let image_type = bytes[2];
    if !matches!(image_type, 1 | 2 | 3 | 9 | 10 | 11) {
        return Err("Unsupported TGA image type".to_string());
    }
    let w = u16::from_le_bytes([bytes[12], bytes[13]]);
    let h = u16::from_le_bytes([bytes[14], bytes[15]]);
    if w == 0 || h == 0 {
        return Err("TGA has zero dimensions".to_string());
    }
    Ok((w, h))
}

pub fn validate_image_header(bytes: &[u8], fmt: Option<ImageFormat>) -> Result<(u16, u16), String> {
    match fmt {
        Some(ImageFormat::Png) => validate_png_header(bytes),
        Some(ImageFormat::Jpeg) => validate_jpeg_header(bytes),
        Some(ImageFormat::Gif) => validate_gif_header(bytes),
        Some(ImageFormat::Bmp) => validate_bmp_header(bytes),
        Some(ImageFormat::Tga) => validate_tga_header(bytes),
        Some(_) | None => validate_png_header(bytes)
            .or_else(|_| validate_jpeg_header(bytes))
            .or_else(|_| validate_gif_header(bytes))
            .or_else(|_| validate_bmp_header(bytes))
            .map_err(|_| "Unrecognized image header".to_string()),
    }
}

fn validate_image_file_header(path: &Path, fmt: Option<ImageFormat>) -> Result<(u16, u16), String> {
    let mut file = std::fs::File::open(path)
        .map_err(|e| format!("Failed to open file: {}", e))?;
    let mut buf = [0u8; 64];
    let n = file
        .read(&mut buf)
        .map_err(|e| format!("Failed to read header: {}", e))?;
    let res = validate_image_header(&buf[..n], fmt)?;
    if res == (0, 0) && (fmt == Some(ImageFormat::Jpeg) || buf[..n].starts_with(&[0xFF, 0xD8, 0xFF])) {
        // Read up to 64KB to locate JPEG SOF marker past EXIF/APP segments.
        let mut ext_buf = Vec::with_capacity(64 * 1024);
        ext_buf.extend_from_slice(&buf[..n]);
        let mut rest = [0u8; 64 * 1024];
        if let Ok(m) = file.read(&mut rest) {
            ext_buf.extend_from_slice(&rest[..m]);
            if let Ok(dims) = validate_jpeg_header(&ext_buf) {
                return Ok(dims);
            }
        }
    }
    Ok(res)
}

fn load_bg_file_cached(path: &Path, fmt: Option<ImageFormat>) -> Result<BgImage, String> {
    let canon_path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let meta = std::fs::metadata(path).ok();
    let file_len = meta.as_ref().map(|m| m.len());
    let file_modified = meta.as_ref().and_then(|m| m.modified().ok());

    if let Some(len) = file_len {
        let cache = BG_DECODE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = cache.by_file.get(&canon_path)
            && entry.len == len
            && entry.modified == file_modified
        {
            return Ok(entry.decoded.to_bg_image());
        }
    }

    let bytes = std::fs::read(path).map_err(|e| format!("Failed to read file: {}", e))?;
    let img = BgImage::from_encoded_bytes_cached(&bytes, fmt)?;

    if let Some(len) = file_len {
        let mut cache = BG_DECODE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        cache.by_file.insert(
            canon_path,
            FileCacheEntry {
                len,
                modified: file_modified,
                decoded: DecodedBg {
                    width: img.width,
                    height: img.height,
                    rgba: Arc::clone(&img.rgba),
                    encoded_bytes: img.encoded_bytes,
                },
            },
        );
    }

    Ok(img)
}

/// `@BG <name_or_id> <path_or_base64>` ブロックをパースして `HashMap<String, BgImage>` を返す。
/// キーは先頭の `:` を除いた正規化文字列（例: `"sky"`, `"300"`）。
pub fn parse_tail_bgs(tail_data: &str, base_dir: Option<&Path>) -> HashMap<String, BgImage> {
    parse_tail_bgs_with_options(tail_data, base_dir, false)
}

/// `skip_decode` が `true` の場合（`--no-draw` 時）、外部 `@BG` 画像や Base64 画像の
/// ピクセルデコードをスキップし、ファイルの存在・ヘッダ形式の簡易検証のみを行う。
pub fn parse_tail_bgs_with_options(
    tail_data: &str,
    base_dir: Option<&Path>,
    skip_decode: bool,
) -> HashMap<String, BgImage> {
    let mut bgs = HashMap::new();
    let mut current_key: Option<String> = None;
    let mut current_lines: Vec<String> = Vec::new();

    let flush = |key_opt: &mut Option<String>,
                 lines: &mut Vec<String>,
                 out: &mut HashMap<String, BgImage>| {
        let Some(key) = key_opt.take() else {
            lines.clear();
            return;
        };
        let joined = lines.join("");
        lines.clear();
        let trimmed = joined.trim();
        if trimmed.is_empty() {
            return;
        }

        let path_candidate = if let Some(dir) = base_dir {
            dir.join(trimmed)
        } else {
            PathBuf::from(trimmed)
        };

        if path_candidate.is_file() {
            let fmt = detect_image_format_from_path(trimmed);
            if skip_decode {
                match validate_image_file_header(&path_candidate, fmt) {
                    Ok((w, h)) => {
                        let file_len = std::fs::metadata(&path_candidate)
                            .map(|m| m.len() as usize)
                            .unwrap_or(0);
                        out.insert(
                            key,
                            BgImage::from_rgba(w, h, Vec::new()).with_encoded_bytes(file_len),
                        );
                    }
                    Err(e) => {
                        eprintln!(
                            "Warning: Invalid @BG {} ({}): {}",
                            key,
                            path_candidate.display(),
                            e
                        );
                    }
                }
            } else {
                match load_bg_file_cached(&path_candidate, fmt) {
                    Ok(bg) => {
                        out.insert(key, bg);
                    }
                    Err(e) => {
                        eprintln!(
                            "Warning: Failed to load @BG {} ({}): {}",
                            key,
                            path_candidate.display(),
                            e
                        );
                    }
                }
            }
        } else if let Ok(bytes) = decode_base64(trimmed) {
            if skip_decode {
                match validate_image_header(&bytes, None) {
                    Ok((w, h)) => {
                        out.insert(
                            key,
                            BgImage::from_rgba(w, h, Vec::new()).with_encoded_bytes(bytes.len()),
                        );
                    }
                    Err(e) => {
                        eprintln!("Warning: Invalid Base64 @BG {}: {}", key, e);
                    }
                }
            } else {
                match BgImage::from_encoded_bytes_cached(&bytes, None) {
                    Ok(bg) => {
                        out.insert(key, bg);
                    }
                    Err(e) => {
                        eprintln!("Warning: Failed to decode Base64 @BG {}: {}", key, e);
                    }
                }
            }
        }
    };

    for raw_line in tail_data.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("@BG") {
            flush(&mut current_key, &mut current_lines, &mut bgs);
            let mut parts = rest.split_whitespace();
            if let Some(raw_name) = parts.next() {
                let norm = raw_name.trim_start_matches(':').to_string();
                if !norm.is_empty() {
                    current_key = Some(norm);
                    let rest_joined: String = parts.collect::<Vec<_>>().join(" ");
                    if !rest_joined.is_empty() {
                        current_lines.push(rest_joined);
                    }
                }
            }
        } else if line.starts_with('@') {
            flush(&mut current_key, &mut current_lines, &mut bgs);
        } else if current_key.is_some() {
            current_lines.push(line.to_string());
        }
    }
    flush(&mut current_key, &mut current_lines, &mut bgs);
    bgs
}

pub fn is_preset_bg_name(name: &str) -> bool {
    matches!(
        name,
        "training"
            | "checker"
            | "space"
            | "cyber"
            | "sky"
            | "mountain"
            | "forest"
            | "cave"
            | "city"
    )
}

pub fn generate_preset_bg(name: &str) -> Option<BgImage> {
    let img = match name {
        "training" | "checker" => Some(gen_preset_training()),
        "space" => Some(gen_preset_space()),
        "cyber" => Some(gen_preset_cyber()),
        "sky" => BgImage::from_encoded_bytes_cached(BG_SKY_JPG, Some(ImageFormat::Jpeg)).ok(),
        "mountain" => {
            BgImage::from_encoded_bytes_cached(BG_MOUNTAIN_JPG, Some(ImageFormat::Jpeg)).ok()
        }
        "forest" => {
            BgImage::from_encoded_bytes_cached(BG_FOREST_JPG, Some(ImageFormat::Jpeg)).ok()
        }
        "cave" => BgImage::from_encoded_bytes_cached(BG_CAVE_JPG, Some(ImageFormat::Jpeg)).ok(),
        "city" => BgImage::from_encoded_bytes_cached(BG_CITY_JPG, Some(ImageFormat::Jpeg)).ok(),
        _ => None,
    };
    img.map(|b| b.with_preset(true))
}

#[inline]
fn hash2_u32(ix: i32, iy: i32, seed: i32) -> f32 {
    let mut n = (ix.wrapping_mul(374761393))
        .wrapping_add(iy.wrapping_mul(668265263))
        .wrapping_add(seed.wrapping_mul(1442695041)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    n ^= n >> 16;
    (n as f32) / (u32::MAX as f32)
}

#[inline]
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn periodic_noise2_xy(u: f32, v: f32, px: i32, py: i32, seed: i32) -> f32 {
    let x = u * px as f32;
    let y = v * py as f32;
    let ix0 = x.floor() as i32;
    let iy0 = y.floor() as i32;
    let fx = smooth(x - ix0 as f32);
    let fy = smooth(y - iy0 as f32);
    let ix0_m = ix0.rem_euclid(px);
    let ix1_m = (ix0 + 1).rem_euclid(px);
    let iy0_m = iy0.rem_euclid(py);
    let iy1_m = (iy0 + 1).rem_euclid(py);
    let v00 = hash2_u32(ix0_m, iy0_m, seed);
    let v10 = hash2_u32(ix1_m, iy0_m, seed);
    let v01 = hash2_u32(ix0_m, iy1_m, seed);
    let v11 = hash2_u32(ix1_m, iy1_m, seed);
    lerp(lerp(v00, v10, fx), lerp(v01, v11, fx), fy)
}

fn periodic_fbm2_xy(u: f32, v: f32, base_p: i32, octaves: i32, seed: i32) -> f32 {
    let mut val = 0.0f32;
    let mut amp = 0.5f32;
    let mut freq = 1i32;
    let mut norm = 0.0f32;
    for i in 0..octaves {
        let p = base_p * freq;
        val += amp * periodic_noise2_xy(u, v, p, p, seed + i * 31);
        norm += amp;
        amp *= 0.5;
        freq *= 2;
    }
    val / norm
}

#[inline]
fn bayer4(x: u32, y: u32) -> f32 {
    const M: [f32; 16] = [
        0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0,
    ];
    (M[((y & 3) * 4 + (x & 3)) as usize] / 16.0 - 0.5) * 2.0
}

/// トレモ用グリッド市松模様（256x256・上下左右完全シームレス）
fn gen_preset_training() -> BgImage {
    const W: usize = 256;
    const H: usize = 256;
    let mut rgba = vec![0u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let cell_x = x / 32;
            let cell_y = y / 32;
            let is_light = (cell_x + cell_y) % 2 == 0;
            let is_major = (x % 64 == 0) || (y % 64 == 0);
            let is_minor = (x % 16 == 0) || (y % 16 == 0);

            let (mut r, mut g, mut b) = if is_light {
                (52u8, 58u8, 70u8)
            } else {
                (40u8, 45u8, 56u8)
            };

            if is_major {
                r = r.saturating_add(24);
                g = g.saturating_add(26);
                b = b.saturating_add(32);
            } else if is_minor {
                r = r.saturating_add(8);
                g = g.saturating_add(9);
                b = b.saturating_add(12);
            }

            let idx = (y * W + x) * 4;
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = 255;
        }
    }
    BgImage::from_rgba(W as u16, H as u16, rgba)
}

/// 深宇宙・星雲・星団（256x256・上下左右完全シームレス、縦/横STG両対応）
fn gen_preset_space() -> BgImage {
    const W: usize = 256;
    const H: usize = 256;
    let mut rgba = vec![0u8; W * H * 4];

    for y in 0..H {
        let v = y as f32 / H as f32;
        for x in 0..W {
            let u = x as f32 / W as f32;
            // 周期星雲ノイズ（上下左右シームレス）
            let neb1 = periodic_fbm2_xy(u, v, 3, 4, 701);
            let neb2 = periodic_fbm2_xy(u + 0.31, v + 0.17, 4, 4, 733);
            let cloud1 = ((neb1 - 0.48) * 3.2).clamp(0.0, 1.0);
            let cloud2 = ((neb2 - 0.52) * 3.5).clamp(0.0, 1.0);

            let mut r = 6.0 + cloud1 * 28.0 + cloud2 * 48.0;
            let mut g = 8.0 + cloud1 * 22.0 + cloud2 * 18.0;
            let mut b = 22.0 + cloud1 * 68.0 + cloud2 * 56.0;

            // 星の生成（256x256 シームレスハッシュ）
            let h = hash2_u32(x as i32, y as i32, 907);
            if h > 0.9965 {
                let bright = ((h - 0.9965) / 0.0035).clamp(0.0, 1.0);
                let tint = hash2_u32(x as i32, y as i32, 911);
                let (sr, sg, sb) = if tint < 0.3 {
                    (180.0, 210.0, 255.0)
                } else if tint < 0.7 {
                    (255.0, 252.0, 245.0)
                } else {
                    (255.0, 220.0, 175.0)
                };
                let k = 0.45 + 0.55 * bright;
                r = lerp(r, sr, k);
                g = lerp(g, sg, k);
                b = lerp(b, sb, k);
            } else if h > 0.990 {
                r += 42.0;
                g += 46.0;
                b += 65.0;
            }

            let d = bayer4(x as u32, y as u32);
            let idx = (y * W + x) * 4;
            rgba[idx] = (r + d).clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = (g + d).clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = (b + d).clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = 255;
        }
    }
    BgImage::from_rgba(W as u16, H as u16, rgba)
}

/// 遠近ネオングリッド＋地平線グロー（256x256・横シームレス）
fn gen_preset_cyber() -> BgImage {
    const W: usize = 256;
    const H: usize = 256;
    let mut rgba = vec![0u8; W * H * 4];
    let horizon = 0.54f32;

    for y in 0..H {
        let v = y as f32 / (H - 1) as f32;
        for x in 0..W {
            let u = x as f32 / W as f32;

            let (mut r, mut g, mut b) = if v < horizon {
                // 上半分：夜空＋地平線ネオングロー＋微細星
                let t = (v / horizon).clamp(0.0, 1.0);
                let glow = (t * t * t).clamp(0.0, 1.0);
                let mut sr = lerp(10.0, 74.0, glow);
                let mut sg = lerp(8.0, 20.0, glow);
                let mut sb = lerp(34.0, 118.0, glow);

                let h = hash2_u32(x as i32, y as i32, 503);
                if h > 0.994 && t < 0.75 {
                    let k = 1.0 - t / 0.75;
                    sr += 150.0 * k;
                    sg += 170.0 * k;
                    sb += 220.0 * k;
                }
                (sr, sg, sb)
            } else {
                // 下半分：パース付きネオングリッド（X=256周期でシームレス）
                let dy = (v - horizon).max(0.004);
                let depth = 0.14 / dy;
                // X 方向は画面幅 256 に対して 8 分割の格子がパースで広がる
                let world_x = (u - 0.5) * depth * 8.0;
                let gx = (world_x - world_x.floor()).min(1.0 - (world_x - world_x.floor()));
                let gz = (depth - depth.floor()).min(1.0 - (depth - depth.floor()));

                let line_w_x = (0.045 * (0.5 + depth * 0.25)).clamp(0.02, 0.14);
                let line_w_z = 0.06;
                let lx = (1.0 - (gx / line_w_x)).clamp(0.0, 1.0);
                let lz = (1.0 - (gz / line_w_z)).clamp(0.0, 1.0);
                let grid = lx.max(lz);
                let fog = ((v - horizon) / (1.0 - horizon)).clamp(0.0, 1.0);
                let grid_strength = grid * (0.25 + 0.75 * fog);

                let base_r = lerp(42.0, 12.0, fog);
                let base_g = lerp(14.0, 10.0, fog);
                let base_b = lerp(78.0, 36.0, fog);

                (
                    lerp(base_r, 40.0, grid_strength),
                    lerp(base_g, 235.0, grid_strength),
                    lerp(base_b, 255.0, grid_strength),
                )
            };

            // 地平線ライン
            let h_dist = (v - horizon).abs();
            if h_dist < 0.02 {
                let k = 1.0 - h_dist / 0.02;
                r = lerp(r, 255.0, k * 0.85);
                g = lerp(g, 90.0, k * 0.85);
                b = lerp(b, 220.0, k * 0.85);
            }

            let d = bayer4(x as u32, y as u32);
            let idx = (y * W + x) * 4;
            rgba[idx] = (r + d).clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = (g + d).clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = (b + d).clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = 255;
        }
    }
    BgImage::from_rgba(W as u16, H as u16, rgba)
}
