pub mod bg;
pub mod bundle;
#[cfg(not(target_arch = "wasm32"))]
pub mod cli;
#[cfg(not(target_arch = "wasm32"))]
pub mod llm;
#[cfg(not(target_arch = "wasm32"))]
pub mod preview;
pub mod emoji;
pub mod sound;
pub mod save;
pub mod surface;
pub mod config;
pub mod font;
pub mod gamepad;

pub use config::*;
pub use font::*;
pub use gamepad::*;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Equation};
use macroquad::prelude::*;
use mrubyedge::rite;
use mrubyedge::yamrb::helpers::{
    mrb_call_block_breakable, mrb_define_cmethod, mrb_define_module_cmethod,
    mrb_define_singleton_cmethod, mrb_funcall,
};
use mrubyedge::yamrb::value::{RObject, RValue};
use mrubyedge::yamrb::vm::VM;

// ==========================================
// Base64 エンコード / デコード
// ==========================================
pub use bundle::{decode_base64, encode_base64};

// ==========================================
// リソース管理 & 描画処理
// ==========================================
pub type PaletteRgba = [[u8; 4]; 16];

#[derive(Clone)]
pub struct SpriteData {
    pub width: u16,
    pub height: u16,
    /// RGBA ピクセルデータ (width * height * 4 bytes)
    pub rgba: Vec<u8>,
    /// パレットインデックスデータ (0..15 or None)
    pub indexed: Vec<Option<u8>>,
    /// 関連付けられたパレットID (デフォルト 0)
    pub palette_id: i32,
    pub texture: Option<Texture2D>,
    /// パレット置換・透過設定 `(pal_map, palt_mask, palette_rgba)` ごとの変換済みテクスチャキャッシュ
    pub pal_cache: RefCell<HashMap<([u8; 16], u16, PaletteRgba), Texture2D>>,
}

impl SpriteData {
    pub fn from_rgba(width: u16, height: u16, rgba: Vec<u8>) -> Self {
        let total_pixels = width as usize * height as usize;
        let mut indexed = Vec::with_capacity(total_pixels);
        for px in rgba.chunks_exact(4) {
            indexed.push(rgba_to_palette_opt(px));
        }
        Self {
            width,
            height,
            rgba,
            indexed,
            palette_id: 0,
            texture: None,
            pal_cache: RefCell::new(HashMap::new()),
        }
    }

    /// 16進数テキスト行 (`0`..`F`, `.` は透明) からスプライトを生成する（基本 16x16）
    pub fn from_lines(lines: &[&str]) -> Self {
        Self::from_lines_with_palette_and_dims(lines, &PALETTE_RGBA, 0, None)
    }

    /// 指定したパレットRGBAを使って16進数テキスト行からスプライトを生成する
    pub fn from_lines_with_palette(lines: &[&str], palette: &PaletteRgba, palette_id: i32) -> Self {
        Self::from_lines_with_palette_and_dims(lines, palette, palette_id, None)
    }

    /// 指定したパレットRGBAおよび指定サイズを使って16進数テキスト行からスプライトを生成する
    pub fn from_lines_with_palette_and_dims(
        lines: &[&str],
        palette: &PaletteRgba,
        palette_id: i32,
        explicit_dims: Option<(u16, u16)>,
    ) -> Self {
        let (width, height) = if let Some((w, h)) = explicit_dims {
            (w.max(1) as usize, h.max(1) as usize)
        } else {
            let max_cols = lines
                .iter()
                .map(|l| l.chars().count())
                .max()
                .unwrap_or(0);
            let h = lines.len();
            if max_cols == 0 && h == 0 {
                (SPRITE_SIZE, SPRITE_SIZE)
            } else {
                (max_cols.max(1), h.max(1))
            }
        };
        let mut rgba = vec![0u8; width * height * 4];
        let mut indexed = vec![None; width * height];

        for (y, line) in lines.iter().take(height).enumerate() {
            for (x, ch) in line.chars().take(width).enumerate() {
                let color_idx = match ch {
                    '.' | ' ' => None,
                    c if c.is_ascii_hexdigit() => c.to_digit(16).map(|d| d as usize),
                    _ => None,
                };
                let px_idx = y * width + x;
                if let Some(idx) = color_idx {
                    let off = px_idx * 4;
                    rgba[off..off + 4].copy_from_slice(&palette[idx & 0x0F]);
                    indexed[px_idx] = Some((idx & 0x0F) as u8);
                }
            }
        }

        Self {
            width: width as u16,
            height: height as u16,
            rgba,
            indexed,
            palette_id,
            texture: None,
            pal_cache: RefCell::new(HashMap::new()),
        }
    }

    /// Base64 デコード後のバイト列（PNG バイナリ、または 4bit パック済み 16x16 パレットデータ）から生成
    pub fn from_compressed_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            let img = Image::from_file_with_format(bytes, Some(ImageFormat::Png))
                .map_err(|e| format!("Failed to decode PNG sprite: {:?}", e))?;
            return Ok(Self::from_rgba(img.width, img.height, img.bytes));
        }

        let total_pixels = SPRITE_SIZE * SPRITE_SIZE;
        // 128 bytes (4bit nibbles: 0=透明, 1..15=パレット色) または 160 bytes (128B nibbles + 32B 透過ビットマスク)
        if bytes.len() == total_pixels / 2 || bytes.len() == total_pixels / 2 + total_pixels / 8 {
            let has_mask = bytes.len() == total_pixels / 2 + total_pixels / 8;
            let mask_slice = if has_mask {
                &bytes[total_pixels / 2..]
            } else {
                &[][..]
            };
            let mut rgba = vec![0u8; total_pixels * 4];
            for i in 0..total_pixels {
                let nibble = if i % 2 == 0 {
                    (bytes[i / 2] >> 4) & 0x0F
                } else {
                    bytes[i / 2] & 0x0F
                };
                let opaque = if has_mask {
                    ((mask_slice[i / 8] >> (7 - (i % 8))) & 1) != 0
                } else {
                    nibble != 0
                };
                if opaque {
                    let off = i * 4;
                    rgba[off..off + 4].copy_from_slice(&PALETTE_RGBA[nibble as usize]);
                }
            }
            return Ok(Self::from_rgba(
                SPRITE_SIZE as u16,
                SPRITE_SIZE as u16,
                rgba,
            ));
        }

        // 256 bytes (1 byte per pixel: 0..15=パレット色, >=16=透明)
        if bytes.len() == total_pixels {
            let mut rgba = vec![0u8; total_pixels * 4];
            for (i, &b) in bytes.iter().enumerate() {
                if b < 16 {
                    let off = i * 4;
                    rgba[off..off + 4].copy_from_slice(&PALETTE_RGBA[b as usize]);
                }
            }
            return Ok(Self::from_rgba(
                SPRITE_SIZE as u16,
                SPRITE_SIZE as u16,
                rgba,
            ));
        }

        Err(format!(
            "Unsupported binary sprite format ({} bytes). Expected PNG or 16x16 packed palette bytes.",
            bytes.len()
        ))
    }

    pub fn from_base64(b64_text: &str) -> Result<Self, String> {
        let bytes = decode_base64(b64_text)?;
        Self::from_compressed_bytes(&bytes)
    }

    /// 16x16 パレットインデックスを 160 bytes (128B 4bit カラー + 32B 不透明マスク) にパックして Base64 化する
    pub fn encode_16x16_palette_b64(lines: &[&str]) -> String {
        let total_pixels = SPRITE_SIZE * SPRITE_SIZE;
        let mut buf = vec![0u8; total_pixels / 2 + total_pixels / 8];
        for (y, line) in lines.iter().take(SPRITE_SIZE).enumerate() {
            for (x, ch) in line.chars().take(SPRITE_SIZE).enumerate() {
                let i = y * SPRITE_SIZE + x;
                let color_idx = match ch {
                    '.' | ' ' => None,
                    c if c.is_ascii_hexdigit() => c.to_digit(16).map(|d| d as u8),
                    _ => None,
                };
                if let Some(idx) = color_idx {
                    if i % 2 == 0 {
                        buf[i / 2] |= (idx & 0x0F) << 4;
                    } else {
                        buf[i / 2] |= idx & 0x0F;
                    }
                    buf[total_pixels / 2 + i / 8] |= 1 << (7 - (i % 8));
                }
            }
        }
        encode_base64(&buf)
    }

    pub fn build_texture(&mut self) {
        let image = Image {
            bytes: self.rgba.clone(),
            width: self.width,
            height: self.height,
        };
        let texture = Texture2D::from_image(&image);
        texture.set_filter(FilterMode::Nearest);
        self.texture = Some(texture);
        self.pal_cache.borrow_mut().clear();
    }

    /// パレット置換マップ `pal_map`、透過ビットマスク `palt_mask`、およびターゲットパレット `target_palette` を適用した RGBA ピクセル配列を生成する
    pub fn apply_palette(&self, pal_map: &[u8; 16], palt_mask: u16, target_palette: &PaletteRgba) -> Vec<u8> {
        let is_identity_pal = *pal_map == DEFAULT_PAL_MAP && *target_palette == PALETTE_RGBA;
        if is_identity_pal && palt_mask == 0 {
            return self.rgba.clone();
        }
        let mut out = self.rgba.clone();
        for (i, px) in out.chunks_exact_mut(4).enumerate() {
            if px[3] == 0 {
                continue;
            }
            let src_idx = if let Some(indexed) = self.indexed.get(i).copied().flatten() {
                indexed as usize
            } else {
                nearest_palette_index(px[0], px[1], px[2])
            };
            if (palt_mask & (1 << src_idx)) != 0 {
                px[0] = 0;
                px[1] = 0;
                px[2] = 0;
                px[3] = 0;
            } else {
                let dst_idx = (pal_map[src_idx] & 0x0F) as usize;
                let dst_rgba = target_palette[dst_idx];
                px[0] = dst_rgba[0];
                px[1] = dst_rgba[1];
                px[2] = dst_rgba[2];
                px[3] = dst_rgba[3];
            }
        }
        out
    }

    /// パレット変換済みの `Texture2D` を取得またはオンデマンド生成してキャッシュから返す
    pub fn get_or_build_pal_texture(
        &self,
        pal_map: &[u8; 16],
        palt_mask: u16,
        target_palette: &PaletteRgba,
    ) -> Option<Texture2D> {
        let is_identity_pal = *pal_map == DEFAULT_PAL_MAP && *target_palette == PALETTE_RGBA;
        if is_identity_pal && palt_mask == 0 {
            return self.texture.clone();
        }
        let key = (*pal_map, palt_mask, *target_palette);
        if let Some(tex) = self.pal_cache.borrow().get(&key) {
            return Some(tex.clone());
        }
        let transformed_rgba = self.apply_palette(pal_map, palt_mask, target_palette);
        let image = Image {
            bytes: transformed_rgba,
            width: self.width,
            height: self.height,
        };
        let texture = Texture2D::from_image(&image);
        texture.set_filter(FilterMode::Nearest);
        let mut cache = self.pal_cache.borrow_mut();
        if cache.len() >= 32 {
            cache.clear();
        }
        cache.insert(key, texture.clone());
        Some(texture)
    }
}

// ==========================================
// スプライトバンク管理 (256x256 シート)
// ==========================================
pub const BANK_WIDTH: usize = 256;
pub const BANK_HEIGHT: usize = 256;
pub const BANK_PIXELS: usize = BANK_WIDTH * BANK_HEIGHT;
pub const BANK_RGBA_BYTES: usize = BANK_PIXELS * 4;

pub fn rgba_to_palette_opt(rgba: &[u8]) -> Option<u8> {
    if rgba.len() < 4 || rgba[3] < 128 {
        None
    } else {
        Some(nearest_palette_index(rgba[0], rgba[1], rgba[2]) as u8)
    }
}

#[derive(Clone)]
pub struct BankData {
    pub id: i32,
    pub width: u16,
    pub height: u16,
    /// シートの有効サイズ（ピクセル単位、デフォルト 256x256、@SHEET 192x176 等では 192x176）
    pub sheet_width: u16,
    pub sheet_height: u16,
    /// RGBA ピクセルデータ (256 * 256 * 4 bytes)
    pub rgba: Vec<u8>,
    /// パレットインデックスデータ (256 * 256 elements, 0..15 or None)
    pub indexed: Vec<Option<u8>>,
    pub texture: RefCell<Option<Texture2D>>,
    pub dirty: std::cell::Cell<bool>,
    /// パレット置換・透過設定ごとの変換済みテクスチャキャッシュ
    pub pal_cache: RefCell<HashMap<([u8; 16], u16, PaletteRgba), Texture2D>>,
}

impl Default for BankData {
    fn default() -> Self {
        Self::new(0)
    }
}

impl BankData {
    pub fn new(id: i32) -> Self {
        Self {
            id,
            width: BANK_WIDTH as u16,
            height: BANK_HEIGHT as u16,
            sheet_width: BANK_WIDTH as u16,
            sheet_height: BANK_HEIGHT as u16,
            rgba: vec![0u8; BANK_RGBA_BYTES],
            indexed: vec![None; BANK_PIXELS],
            texture: RefCell::new(None),
            dirty: std::cell::Cell::new(false),
            pal_cache: RefCell::new(HashMap::new()),
        }
    }

    pub fn from_image(id: i32, img: &Image) -> Self {
        let mut bank = Self::new(id);
        let copy_w = (img.width as usize).min(BANK_WIDTH);
        let copy_h = (img.height as usize).min(BANK_HEIGHT);
        bank.sheet_width = copy_w as u16;
        bank.sheet_height = copy_h as u16;
        for y in 0..copy_h {
            let src_start = (y * img.width as usize) * 4;
            let src_end = src_start + copy_w * 4;
            let dst_start = (y * BANK_WIDTH) * 4;
            let dst_end = dst_start + copy_w * 4;
            if src_end <= img.bytes.len() && dst_end <= bank.rgba.len() {
                bank.rgba[dst_start..dst_end].copy_from_slice(&img.bytes[src_start..src_end]);
            }
            for x in 0..copy_w {
                let p_off = (y * img.width as usize + x) * 4;
                if p_off + 4 <= img.bytes.len() {
                    let col = rgba_to_palette_opt(&img.bytes[p_off..p_off + 4]);
                    bank.indexed[y * BANK_WIDTH + x] = col;
                }
            }
        }
        bank
    }

    pub fn from_png_bytes(id: i32, bytes: &[u8]) -> Result<Self, String> {
        let img = Image::from_file_with_format(bytes, Some(ImageFormat::Png))
            .map_err(|e| format!("Failed to decode PNG for bank {}: {:?}", id, e))?;
        Ok(Self::from_image(id, &img))
    }

    pub fn from_base64_png(id: i32, b64_text: &str) -> Result<Self, String> {
        let bytes = decode_base64(b64_text)?;
        Self::from_png_bytes(id, &bytes)
    }

    pub fn from_file_or_base64(id: i32, text_or_path: &str, base_dir: Option<&Path>) -> Result<Self, String> {
        let trimmed = text_or_path.trim();
        let path_candidate = if let Some(dir) = base_dir {
            dir.join(trimmed)
        } else {
            PathBuf::from(trimmed)
        };
        if path_candidate.is_file() {
            let bytes = std::fs::read(&path_candidate)
                .map_err(|e| format!("Failed to read PNG file {}: {}", path_candidate.display(), e))?;
            return Self::from_png_bytes(id, &bytes);
        }
        Self::from_base64_png(id, trimmed)
    }

    pub fn write_16x16(&mut self, slot_id: usize, src_rgba: &[u8]) {
        self.write_tile(slot_id, (self.sheet_width / 16).max(1) as usize, src_rgba);
    }

    pub fn write_16x16_indexed(&mut self, slot_id: usize, src_rgba: &[u8], src_indexed: &[Option<u8>]) {
        self.write_tile_indexed(slot_id, (self.sheet_width / 16).max(1) as usize, src_rgba, src_indexed);
    }

    pub fn write_tile(&mut self, slot_id: usize, cols: usize, src_rgba: &[u8]) {
        self.write_tile_indexed_internal(slot_id, cols, src_rgba, None);
    }

    pub fn write_tile_indexed(&mut self, slot_id: usize, cols: usize, src_rgba: &[u8], src_indexed: &[Option<u8>]) {
        self.write_tile_indexed_internal(slot_id, cols, src_rgba, Some(src_indexed));
    }

    pub fn write_rect_indexed(
        &mut self,
        slot_x: usize,
        slot_y: usize,
        w: usize,
        h: usize,
        src_rgba: &[u8],
        src_indexed: Option<&[Option<u8>]>,
    ) {
        if slot_x >= BANK_WIDTH || slot_y >= BANK_HEIGHT || w == 0 || h == 0 {
            return;
        }
        let copy_w = w.min(BANK_WIDTH - slot_x);
        let copy_h = h.min(BANK_HEIGHT - slot_y);

        for y in 0..copy_h {
            let src_start = y * w * 4;
            let src_end = src_start + copy_w * 4;
            let dst_start = ((slot_y + y) * BANK_WIDTH + slot_x) * 4;
            let dst_end = dst_start + copy_w * 4;
            if src_end <= src_rgba.len() && dst_end <= self.rgba.len() {
                self.rgba[dst_start..dst_end].copy_from_slice(&src_rgba[src_start..src_end]);
            }
            for x in 0..copy_w {
                let px_idx = y * w + x;
                let col = if let Some(indexed) = src_indexed {
                    indexed.get(px_idx).copied().flatten()
                } else {
                    let p_off = src_start + x * 4;
                    if p_off + 4 <= src_rgba.len() {
                        rgba_to_palette_opt(&src_rgba[p_off..p_off + 4])
                    } else {
                        None
                    }
                };
                self.indexed[(slot_y + y) * BANK_WIDTH + slot_x + x] = col;
            }
        }
        self.dirty.set(true);
        self.pal_cache.borrow_mut().clear();
    }

    fn write_tile_indexed_internal(
        &mut self,
        slot_id: usize,
        cols: usize,
        src_rgba: &[u8],
        src_indexed: Option<&[Option<u8>]>,
    ) {
        let cols = cols.max(1);
        let slot_x = (slot_id % cols) * 16;
        let slot_y = (slot_id / cols) * 16;
        self.write_rect_indexed(slot_x, slot_y, 16, 16, src_rgba, src_indexed);
    }

    pub fn clear_16x16(&mut self, slot_id: usize) {
        let slot_x = (slot_id % 16) * 16;
        let slot_y = (slot_id / 16) * 16;
        if slot_y + 16 > BANK_HEIGHT {
            return;
        }
        for y in 0..16 {
            for x in 0..16 {
                let off = ((slot_y + y) * BANK_WIDTH + slot_x + x) * 4;
                self.rgba[off..off + 4].copy_from_slice(&[0, 0, 0, 0]);
                self.indexed[(slot_y + y) * BANK_WIDTH + slot_x + x] = None;
            }
        }
        self.dirty.set(true);
        self.pal_cache.borrow_mut().clear();
    }

    pub fn update_pixels(&mut self, pixels: &[Option<u8>]) {
        for (i, opt_c) in pixels.iter().take(BANK_PIXELS).enumerate() {
            self.indexed[i] = *opt_c;
            let off = i * 4;
            if off + 4 <= self.rgba.len() {
                if let Some(c) = opt_c {
                    let idx = (*c as usize).min(15);
                    self.rgba[off..off + 4].copy_from_slice(&PALETTE_RGBA[idx]);
                } else {
                    self.rgba[off..off + 4].copy_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
        self.dirty.set(true);
        self.pal_cache.borrow_mut().clear();
    }

    pub fn set_pixel(&mut self, x: usize, y: usize, col: Option<u8>) {
        if x >= BANK_WIDTH || y >= BANK_HEIGHT {
            return;
        }
        let idx = y * BANK_WIDTH + x;
        self.indexed[idx] = col;
        let off = idx * 4;
        if off + 4 <= self.rgba.len() {
            if let Some(c) = col {
                let idx = (c as usize).min(15);
                self.rgba[off..off + 4].copy_from_slice(&PALETTE_RGBA[idx]);
            } else {
                self.rgba[off..off + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
        self.dirty.set(true);
        self.pal_cache.borrow_mut().clear();
    }

    pub fn update_rect(&mut self, x: usize, y: usize, w: usize, h: usize, pixels: &[Option<u8>]) {
        for row in 0..h {
            let gy = y + row;
            if gy >= BANK_HEIGHT {
                break;
            }
            for col in 0..w {
                let gx = x + col;
                if gx >= BANK_WIDTH {
                    break;
                }
                let src_idx = row * w + col;
                if src_idx < pixels.len() {
                    let opt_c = pixels[src_idx];
                    let idx = gy * BANK_WIDTH + gx;
                    self.indexed[idx] = opt_c;
                    let dst_off = idx * 4;
                    if dst_off + 4 <= self.rgba.len() {
                        if let Some(c) = opt_c {
                            let idx = (c as usize).min(15);
                            self.rgba[dst_off..dst_off + 4].copy_from_slice(&PALETTE_RGBA[idx]);
                        } else {
                            self.rgba[dst_off..dst_off + 4].copy_from_slice(&[0, 0, 0, 0]);
                        }
                    }
                }
            }
        }
        self.dirty.set(true);
        self.pal_cache.borrow_mut().clear();
    }

    pub fn get_pixel(&self, x: usize, y: usize) -> Option<u8> {
        if x < BANK_WIDTH && y < BANK_HEIGHT {
            self.indexed[y * BANK_WIDTH + x]
        } else {
            None
        }
    }

    pub fn get_rect(&self, x: usize, y: usize, w: usize, h: usize) -> Vec<Option<u8>> {
        let mut result = vec![None; w * h];
        for row in 0..h {
            let gy = y + row;
            if gy >= BANK_HEIGHT {
                break;
            }
            if x < BANK_WIDTH {
                let copy_len = w.min(BANK_WIDTH - x);
                let src_start = gy * BANK_WIDTH + x;
                let dst_start = row * w;
                result[dst_start..dst_start + copy_len]
                    .copy_from_slice(&self.indexed[src_start..src_start + copy_len]);
            }
        }
        result
    }

    pub fn get_pixels(&self) -> Vec<Option<u8>> {
        self.indexed.clone()
    }

    pub fn ensure_texture(&self) {
        #[cfg(test)]
        {
            return;
        }
        #[cfg(not(test))]
        {
            if !self.dirty.get() && self.texture.borrow().is_some() {
                return;
            }
            let image = Image {
                bytes: self.rgba.clone(),
                width: self.width,
                height: self.height,
            };
            let mut tex_ref = self.texture.borrow_mut();
            if let Some(ref tex) = *tex_ref {
                tex.update(&image);
            } else {
                let tex = Texture2D::from_image(&image);
                tex.set_filter(FilterMode::Nearest);
                *tex_ref = Some(tex);
            }
            self.dirty.set(false);
            self.pal_cache.borrow_mut().clear();
        }
    }

    pub fn build_texture(&self) {
        self.dirty.set(true);
        self.ensure_texture();
    }

    pub fn apply_palette(&self, pal_map: &[u8; 16], palt_mask: u16, target_palette: &PaletteRgba) -> Vec<u8> {
        let is_identity_pal = *pal_map == DEFAULT_PAL_MAP && *target_palette == PALETTE_RGBA;
        if is_identity_pal && palt_mask == 0 {
            return self.rgba.clone();
        }
        let mut out = self.rgba.clone();
        for (i, px) in out.chunks_exact_mut(4).enumerate() {
            if px[3] == 0 {
                continue;
            }
            let src_idx = if let Some(indexed) = self.indexed.get(i).copied().flatten() {
                indexed as usize
            } else {
                nearest_palette_index(px[0], px[1], px[2])
            };
            if (palt_mask & (1 << src_idx)) != 0 {
                px[0] = 0;
                px[1] = 0;
                px[2] = 0;
                px[3] = 0;
            } else {
                let dst_idx = (pal_map[src_idx] & 0x0F) as usize;
                let dst_rgba = target_palette[dst_idx];
                px[0] = dst_rgba[0];
                px[1] = dst_rgba[1];
                px[2] = dst_rgba[2];
                px[3] = dst_rgba[3];
            }
        }
        out
    }

    pub fn get_or_build_pal_texture(
        &self,
        pal_map: &[u8; 16],
        palt_mask: u16,
        target_palette: &PaletteRgba,
    ) -> Option<Texture2D> {
        self.ensure_texture();
        let is_identity_pal = *pal_map == DEFAULT_PAL_MAP && *target_palette == PALETTE_RGBA;
        if is_identity_pal && palt_mask == 0 {
            return self.texture.borrow().clone();
        }
        let key = (*pal_map, palt_mask, *target_palette);
        if let Some(tex) = self.pal_cache.borrow().get(&key) {
            return Some(tex.clone());
        }
        let transformed_rgba = self.apply_palette(pal_map, palt_mask, target_palette);
        let image = Image {
            bytes: transformed_rgba,
            width: self.width,
            height: self.height,
        };
        let texture = Texture2D::from_image(&image);
        texture.set_filter(FilterMode::Nearest);
        let mut cache = self.pal_cache.borrow_mut();
        if cache.len() >= 32 {
            cache.clear();
        }
        cache.insert(key, texture.clone());
        Some(texture)
    }

    pub fn to_png_bytes(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, self.width as u32, self.height as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            let mut writer = encoder
                .write_header()
                .map_err(|e| format!("PNG write_header error: {:?}", e))?;
            writer
                .write_image_data(&self.rgba)
                .map_err(|e| format!("PNG write_image_data error: {:?}", e))?;
        }
        Ok(out)
    }

    pub fn to_base64_png(&self) -> Result<String, String> {
        let bytes = self.to_png_bytes()?;
        Ok(encode_base64(&bytes))
    }
}

/// PNG スプライトシート (Base64) を指定タイルサイズ (デフォルト 16x16) で分割して `sprites` に登録する
/// 戻り値: (登録タイル数, シート幅, シート高さ)
pub fn decode_png_sheet_into_sprites(
    b64_text: &str,
    start_id: i32,
    tile_w: u16,
    tile_h: u16,
    sprites: &mut HashMap<i32, SpriteData>,
) -> Result<(usize, u16, u16), String> {
    let bytes = decode_base64(b64_text)?;
    let img = Image::from_file_with_format(&bytes, Some(ImageFormat::Png))
        .map_err(|e| format!("Failed to decode @SHEET PNG: {:?}", e))?;
    let tw = tile_w.max(1) as usize;
    let th = tile_h.max(1) as usize;
    let img_w = img.width as usize;
    let img_h = img.height as usize;

    let cols = img_w / tw;
    let rows = img_h / th;
    let mut count = 0usize;

    for ry in 0..rows {
        for rx in 0..cols {
            let mut tile_rgba = vec![0u8; tw * th * 4];
            for y in 0..th {
                let src_y = ry * th + y;
                let src_x = rx * tw;
                let src_off = (src_y * img_w + src_x) * 4;
                let dst_off = y * tw * 4;
                let row_bytes = tw * 4;
                tile_rgba[dst_off..dst_off + row_bytes]
                    .copy_from_slice(&img.bytes[src_off..src_off + row_bytes]);
            }
            let id = start_id + count as i32;
            sprites.insert(id, SpriteData::from_rgba(tw as u16, th as u16, tile_rgba));
            count += 1;
        }
    }

    Ok((count, img.width, img.height))
}

#[derive(Debug, Clone)]
pub struct ParsedSpriteDef {
    pub explicit_id: Option<i32>,
    pub name: Option<String>,
    pub pal_id: Option<i32>,
    pub dims: Option<(u16, u16)>,
    pub emojis: Vec<String>,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum ParsedResource {
    Sprite(ParsedSpriteDef),
    Bank(i32, Vec<String>),
    Base64Sprite(i32, Vec<String>),
    PngSheet {
        start_id: i32,
        tile_w: u16,
        tile_h: u16,
        sheet_w: Option<u16>,
        sheet_h: Option<u16>,
        file_path: Option<String>,
        lines: Vec<String>,
    },
}

pub fn parse_tile_dims(s: &str) -> Option<(u16, u16)> {
    let lower = s.trim().to_ascii_lowercase();
    let (w_str, h_str) = lower.split_once('x')?;
    let w = w_str.trim().parse::<u16>().ok()?;
    let h = h_str.trim().parse::<u16>().ok()?;
    if w > 0 && h > 0 { Some((w, h)) } else { None }
}

/// テキスト行を `---` 区切りで複数フレームに分割し、
/// ヘッダー指定サイズ（または全フレームの最大幅×最大高さ）にパディングして正規化する
pub fn normalize_animation_text_frames(
    raw_lines: &[String],
    explicit_dims: Option<(u16, u16)>,
) -> (Vec<Vec<String>>, u16, u16) {
    let mut frames: Vec<Vec<String>> = Vec::new();
    let mut cur_frame: Vec<String> = Vec::new();

    for line in raw_lines {
        let trimmed = line.trim();
        if trimmed.starts_with("---") && trimmed.chars().all(|c| c == '-') {
            frames.push(std::mem::take(&mut cur_frame));
        } else {
            cur_frame.push(line.clone());
        }
    }
    frames.push(cur_frame);

    if frames.is_empty() {
        frames.push(Vec::new());
    }

    let (target_w, target_h) = if let Some((w, h)) = explicit_dims {
        (w.max(1), h.max(1))
    } else {
        let max_cols = frames
            .iter()
            .flat_map(|f| f.iter())
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(0);
        let max_rows = frames.iter().map(|f| f.len()).max().unwrap_or(0);
        if max_cols == 0 && max_rows == 0 {
            (SPRITE_SIZE as u16, SPRITE_SIZE as u16)
        } else {
            (max_cols.max(1) as u16, max_rows.max(1) as u16)
        }
    };

    let mut normalized_frames = Vec::with_capacity(frames.len());
    for f in frames {
        let mut padded = Vec::with_capacity(target_h as usize);
        for row_idx in 0..target_h as usize {
            if let Some(row) = f.get(row_idx) {
                let char_count = row.chars().count();
                if char_count < target_w as usize {
                    let mut s = row.clone();
                    for _ in 0..(target_w as usize - char_count) {
                        s.push('.');
                    }
                    padded.push(s);
                } else if char_count > target_w as usize {
                    let truncated: String = row.chars().take(target_w as usize).collect();
                    padded.push(truncated);
                } else {
                    padded.push(row.clone());
                }
            } else {
                padded.push(".".repeat(target_w as usize));
            }
        }
        normalized_frames.push(padded);
    }

    (normalized_frames, target_w, target_h)
}

/// `@SPRITE` 直後のヘッダー引数を解析する
pub fn parse_sprite_header(rest: &str) -> ParsedSpriteDef {
    let parts: Vec<&str> = rest.split_whitespace().collect();
    let mut explicit_id = None;
    let mut name = None;
    let mut pal_id = None;
    let mut dims = None;
    let mut emojis = Vec::new();

    let mut i = 0;
    if i < parts.len() {
        let first = parts[i];
        if let Ok(id) = first.parse::<i32>() {
            explicit_id = Some(id);
            i += 1;
        } else if first.starts_with(':') {
            name = Some(first.trim_start_matches(':').to_string());
            i += 1;
        } else if !first.starts_with("pal:")
            && !first.starts_with("p:")
            && !first.starts_with("pal=")
            && !first.starts_with("p=")
            && parse_tile_dims(first).is_none()
            && emoji::resolve_emoji_codepoint(first).is_none()
            && !first.starts_with('#')
        {
            name = Some(first.to_string());
            i += 1;
        }
    }

    while i < parts.len() {
        let tok = parts[i];
        if tok.starts_with('#') {
            break;
        }
        if let Some(val_str) = tok
            .strip_prefix("pal:")
            .or_else(|| tok.strip_prefix("p:"))
            .or_else(|| tok.strip_prefix("pal="))
            .or_else(|| tok.strip_prefix("p="))
        {
            if let Ok(pid) = val_str.parse::<i32>() {
                pal_id = Some(pid);
            }
        } else if let Some(d) = parse_tile_dims(tok) {
            dims = Some(d);
        } else if emoji::resolve_emoji_codepoint(tok).is_some() {
            emojis.push(tok.to_string());
        }
        i += 1;
    }

    ParsedSpriteDef {
        explicit_id,
        name,
        pal_id,
        dims,
        emojis,
        lines: Vec::new(),
    }
}

/// パレット行（例: "3: #008840", "B = #58F878", "#008840 #112233"）を解析してパレットに適用する
fn parse_palette_line(line: &str, pal: &mut PaletteRgba, next_auto_idx: &mut usize) {
    let mut parts: Vec<&str> = Vec::new();
    for tok in line.split_whitespace() {
        if tok.starts_with('#') && config::parse_hex_color(tok).is_none() {
            // # から始まりカラーコードでないものはコメント行とみなす
            break;
        }
        parts.push(tok);
    }
    if parts.is_empty() {
        return;
    }

    let mut i = 0;
    while i < parts.len() {
        let tok = parts[i];

        // 1. "idx:col" や "idx=col"
        if let Some((idx_str, col_str)) = tok.split_once(':').or_else(|| tok.split_once('=')) {
            let idx_str = idx_str.trim();
            let col_str = col_str.trim();
            let idx_opt = idx_str
                .parse::<usize>()
                .ok()
                .or_else(|| usize::from_str_radix(idx_str, 16).ok());

            if let Some(idx) = idx_opt {
                if idx < 16 {
                    if !col_str.is_empty() {
                        if let Some(rgba) = config::parse_hex_color(col_str) {
                            pal[idx] = rgba;
                            *next_auto_idx = idx + 1;
                            i += 1;
                            continue;
                        }
                    } else if i + 1 < parts.len() {
                        // "3:" の次に "#008840" が来るケース
                        let next_tok = parts[i + 1];
                        if let Some(rgba) = config::parse_hex_color(next_tok) {
                            pal[idx] = rgba;
                            *next_auto_idx = idx + 1;
                            i += 2;
                            continue;
                        }
                    }
                }
            }
        }

        // 2. "idx" の次に "#008840" が来るケース（例: "3 #008840" または "3 = #008840"）
        if let Ok(idx) = tok.parse::<usize>().or_else(|_| usize::from_str_radix(tok, 16)) {
            if idx < 16 {
                let mut next_i = i + 1;
                if next_i < parts.len() && (parts[next_i] == ":" || parts[next_i] == "=") {
                    next_i += 1;
                }
                if next_i < parts.len() {
                    if let Some(rgba) = config::parse_hex_color(parts[next_i]) {
                        pal[idx] = rgba;
                        *next_auto_idx = idx + 1;
                        i = next_i + 1;
                        continue;
                    }
                }
            }
        }

        // 3. 単独カラーコード（例: "#008840", "0x008840"）
        if let Some(rgba) = config::parse_hex_color(tok) {
            if *next_auto_idx < 16 {
                pal[*next_auto_idx] = rgba;
                *next_auto_idx += 1;
                i += 1;
                continue;
            }
        }

        i += 1;
    }
}

/// `data_section` 内の `@PALETTE [id]` ブロックを走査し、IDごとの16色パレットを抽出する
pub fn parse_tail_palettes(data_section: &str) -> HashMap<i32, PaletteRgba> {
    let mut palettes = HashMap::new();
    let mut current_id: Option<i32> = None;
    let mut current_pal = PALETTE_RGBA;
    let mut next_auto_idx = 0usize;

    for raw_line in data_section.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(rest) = line.strip_prefix("@PALETTE") {
            if let Some(id) = current_id {
                palettes.insert(id, current_pal);
            }
            let mut parts = rest.split_whitespace();
            let mut pal_id = 1;
            let mut start_idx = 0;

            if let Some(first) = parts.next() {
                if let Ok(id) = first.parse::<i32>() {
                    pal_id = id;
                    start_idx = 1;
                }
            }
            if pal_id == 0 {
                eprintln!("[warn] @PALETTE 0 is reserved as the system palette (PICO-8 16-color) and cannot be overridden. Custom palettes must use ID >= 1.");
                current_id = None;
                continue;
            }
            current_id = Some(pal_id);
            current_pal = palettes.get(&pal_id).copied().unwrap_or(PALETTE_RGBA);
            next_auto_idx = 0;

            let all_parts: Vec<&str> = rest.split_whitespace().collect();
            let inline_line = all_parts[start_idx..].join(" ");
            parse_palette_line(&inline_line, &mut current_pal, &mut next_auto_idx);
            continue;
        }

        if current_id.is_none() {
            continue;
        }

        if line.starts_with('@') {
            if let Some(id) = current_id.take() {
                palettes.insert(id, current_pal);
            }
            continue;
        }

        parse_palette_line(line, &mut current_pal, &mut next_auto_idx);
    }

    if let Some(id) = current_id {
        palettes.insert(id, current_pal);
    }

    palettes.insert(0, PALETTE_RGBA);

    palettes
}

/// `__END__` 以降のスプライトおよびバンク定義、パレット定義をパースする
pub fn parse_tail_resources_full(
    data_section: &str,
    base_dir: Option<&Path>,
) -> (
    HashMap<i32, SpriteData>,
    HashMap<i32, BankData>,
    HashMap<i32, PaletteRgba>,
    HashMap<String, Vec<i32>>,
) {
    let palettes = parse_tail_palettes(data_section);
    let mut sprites = HashMap::new();
    let mut banks = HashMap::new();
    banks.insert(0, BankData::new(0));
    let mut name_table: HashMap<String, Vec<i32>> = HashMap::new();
    let mut emoji_atlas = emoji::EmojiAtlas::new();

    let mut parsed_resources: Vec<ParsedResource> = Vec::new();
    let mut current_block: Option<ParsedResource> = None;

    let flush_block = |current: &mut Option<ParsedResource>, resources: &mut Vec<ParsedResource>| {
        if let Some(block) = current.take() {
            resources.push(block);
        }
    };

    for raw_line in data_section.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        if let Some(rest) = line.strip_prefix("@BANK") {
            flush_block(&mut current_block, &mut parsed_resources);
            let mut parts = rest.split_whitespace();
            if let Some(id_str) = parts.next()
                && let Ok(id) = id_str.parse::<i32>()
            {
                let inline_content: String = parts.collect::<Vec<_>>().join(" ");
                let lines = if !inline_content.is_empty() {
                    vec![inline_content]
                } else {
                    Vec::new()
                };
                current_block = Some(ParsedResource::Bank(id, lines));
            }
        } else if let Some(rest) = line
            .strip_prefix("@SPRITE_B64")
            .or_else(|| line.strip_prefix("@PNG"))
            .or_else(|| line.strip_prefix("@B64"))
        {
            flush_block(&mut current_block, &mut parsed_resources);
            let mut parts = rest.split_whitespace();
            if let Some(id_str) = parts.next()
                && let Ok(id) = id_str.parse::<i32>()
            {
                let inline_b64: String = parts.collect::<Vec<_>>().join("");
                let lines = if !inline_b64.is_empty() {
                    vec![inline_b64]
                } else {
                    Vec::new()
                };
                current_block = Some(ParsedResource::Base64Sprite(id, lines));
            }
        } else if let Some(rest) = line.strip_prefix("@SHEET") {
            flush_block(&mut current_block, &mut parsed_resources);
            let mut parts = rest.split_whitespace();
            if let Some(id_str) = parts.next()
                && let Ok(start_id) = id_str.parse::<i32>()
            {
                let mut tile_w = SPRITE_SIZE as u16;
                let mut tile_h = SPRITE_SIZE as u16;
                let mut sheet_w = None;
                let mut sheet_h = None;
                let mut file_path = None;
                let mut dims_tokens = Vec::new();
                for tok in parts {
                    if let Some(dims) = parse_tile_dims(tok) {
                        dims_tokens.push(dims);
                    } else if file_path.is_none() {
                        file_path = Some(tok.to_string());
                    }
                }

                if dims_tokens.len() >= 2 {
                    tile_w = dims_tokens[0].0;
                    tile_h = dims_tokens[0].1;
                    sheet_w = Some(dims_tokens[1].0);
                    sheet_h = Some(dims_tokens[1].1);
                } else if dims_tokens.len() == 1 {
                    let d = dims_tokens[0];
                    if d.0 > 32 || d.1 > 32 {
                        sheet_w = Some(d.0);
                        sheet_h = Some(d.1);
                    } else {
                        tile_w = d.0;
                        tile_h = d.1;
                    }
                }

                current_block = Some(ParsedResource::PngSheet {
                    start_id,
                    tile_w,
                    tile_h,
                    sheet_w,
                    sheet_h,
                    file_path,
                    lines: Vec::new(),
                });
            }
        } else if let Some(rest) = line.strip_prefix("@SPRITE") {
            flush_block(&mut current_block, &mut parsed_resources);
            let sp_def = parse_sprite_header(rest);
            current_block = Some(ParsedResource::Sprite(sp_def));
        } else if line.starts_with('@') {
            flush_block(&mut current_block, &mut parsed_resources);
        } else if let Some(ref mut block) = current_block {
            match block {
                ParsedResource::Sprite(def) => def.lines.push(line.to_string()),
                ParsedResource::Bank(_, lines) => lines.push(line.to_string()),
                ParsedResource::Base64Sprite(_, lines) => lines.push(line.to_string()),
                ParsedResource::PngSheet { lines, .. } => lines.push(line.to_string()),
            }
        }
    }
    flush_block(&mut current_block, &mut parsed_resources);

    let mut used = [[false; 16]; 16];
    let mut occupied_slots: HashMap<(usize, usize), (i32, u16, u16)> = HashMap::new();

    let place_sprite_at_slot = |slot_id: i32,
                                sp: SpriteData,
                                sprites: &mut HashMap<i32, SpriteData>,
                                banks: &mut HashMap<i32, BankData>,
                                used: &mut [[bool; 16]; 16],
                                occupied_slots: &mut HashMap<(usize, usize), (i32, u16, u16)>,
                                warn_overlap: bool| {
        if (0..=255).contains(&slot_id) {
            let slot_x = (slot_id as usize % 16) * 16;
            let slot_y = (slot_id as usize / 16) * 16;
            let tiles_w = (sp.width as usize + 15) / 16;
            let tiles_h = (sp.height as usize + 15) / 16;
            let start_tx = slot_x / 16;
            let start_ty = slot_y / 16;

            for ty in start_ty..(start_ty + tiles_h).min(16) {
                for tx in start_tx..(start_tx + tiles_w).min(16) {
                    used[ty][tx] = true;
                    if warn_overlap {
                        if let Some(&(prev_id, prev_w, prev_h)) = occupied_slots.get(&(tx, ty)) {
                            if prev_id != slot_id {
                                eprintln!(
                                    "Warning: @SPRITE {} ({}x{}) overlaps with @SPRITE {} ({}x{}) at tile ({}, {})",
                                    slot_id, sp.width, sp.height, prev_id, prev_w, prev_h, tx, ty
                                );
                            }
                        } else {
                            occupied_slots.insert((tx, ty), (slot_id, sp.width, sp.height));
                        }
                    } else {
                        occupied_slots.insert((tx, ty), (slot_id, sp.width, sp.height));
                    }
                }
            }

            let bank0 = banks.entry(0).or_insert_with(|| BankData::new(0));
            bank0.write_rect_indexed(
                slot_x,
                slot_y,
                sp.width as usize,
                sp.height as usize,
                &sp.rgba,
                Some(&sp.indexed),
            );
        }
        sprites.insert(slot_id, sp);
    };

    let generate_frames_for_def = |def: &ParsedSpriteDef, palettes: &HashMap<i32, PaletteRgba>, atlas: &mut emoji::EmojiAtlas| -> Vec<SpriteData> {
        let pal_id = def.pal_id.unwrap_or(0);
        let pal = palettes.get(&pal_id).unwrap_or(&PALETTE_RGBA);

        if !def.emojis.is_empty() {
            let mut frames = Vec::new();
            for em in &def.emojis {
                if let Some(sp) = atlas.extract_sprite(em) {
                    frames.push(sp);
                }
            }
            if !frames.is_empty() {
                return frames;
            }
        }

        if !def.lines.is_empty() {
            let (norm_frames, norm_w, norm_h) = normalize_animation_text_frames(&def.lines, def.dims);
            let mut frames = Vec::with_capacity(norm_frames.len());
            for f in &norm_frames {
                let refs: Vec<&str> = f.iter().map(|s| s.as_str()).collect();
                let sp = SpriteData::from_lines_with_palette_and_dims(&refs, pal, pal_id, Some((norm_w, norm_h)));
                frames.push(sp);
            }
            return frames;
        }

        let (w, h) = def.dims.unwrap_or((SPRITE_SIZE as u16, SPRITE_SIZE as u16));
        vec![SpriteData::from_rgba(w, h, vec![0u8; w as usize * h as usize * 4])]
    };

    for res in &parsed_resources {
        match res {
            ParsedResource::Bank(id, lines) => {
                let joined = lines.join("\n");
                match BankData::from_file_or_base64(*id, &joined, base_dir) {
                    Ok(bank) => {
                        banks.insert(*id, bank);
                    }
                    Err(e) => {
                        eprintln!("Warning: Failed to load @BANK {}: {}", id, e);
                    }
                }
            }
            ParsedResource::Base64Sprite(id, lines) => {
                let joined = lines.join("");
                let trimmed_path = joined.trim();
                let path_candidate = if let Some(dir) = base_dir {
                    dir.join(trimmed_path)
                } else {
                    PathBuf::from(trimmed_path)
                };
                if !trimmed_path.is_empty() && path_candidate.is_file() {
                    let lower = trimmed_path.to_ascii_lowercase();
                    let fmt = if lower.ends_with(".png") {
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
                    };
                    match std::fs::read(&path_candidate) {
                        Ok(bytes) => match Image::from_file_with_format(&bytes, fmt) {
                            Ok(img) => {
                                let sp = SpriteData::from_rgba(img.width, img.height, img.bytes);
                                place_sprite_at_slot(*id, sp, &mut sprites, &mut banks, &mut used, &mut occupied_slots, true);
                            }
                            Err(e) => {
                                eprintln!("Warning: Failed to decode @PNG {} ({}): {:?}", id, path_candidate.display(), e);
                            }
                        },
                        Err(e) => {
                            eprintln!("Warning: Failed to read @PNG {} ({}): {}", id, path_candidate.display(), e);
                        }
                    }
                } else if let Ok(sp) = SpriteData::from_base64(&joined) {
                    place_sprite_at_slot(*id, sp, &mut sprites, &mut banks, &mut used, &mut occupied_slots, true);
                }
            }
            ParsedResource::PngSheet {
                start_id,
                tile_w,
                tile_h,
                sheet_w,
                sheet_h,
                file_path,
                lines,
            } => {
                let joined = lines.join("");
                let b64_str = if let Some(path_str) = file_path {
                    let path_candidate = if let Some(dir) = base_dir {
                        dir.join(path_str)
                    } else {
                        PathBuf::from(path_str)
                    };
                    if path_candidate.is_file() {
                        if let Ok(bytes) = std::fs::read(&path_candidate) {
                            encode_base64(&bytes)
                        } else {
                            joined
                        }
                    } else {
                        joined
                    }
                } else {
                    joined
                };

                if let Ok((_count, img_w, img_h)) = decode_png_sheet_into_sprites(&b64_str, *start_id, *tile_w, *tile_h, &mut sprites) {
                    let final_w = sheet_w.unwrap_or(img_w);
                    let final_h = sheet_h.unwrap_or(img_h);
                    let cols = (final_w / (*tile_w).max(1)).max(1) as usize;
                    let bank0 = banks.entry(0).or_insert_with(|| BankData::new(0));
                    bank0.sheet_width = final_w;
                    bank0.sheet_height = final_h;
                    for (id, sp) in sprites.iter() {
                        if (0..=255).contains(id) && *id >= *start_id {
                            bank0.write_tile((*id - start_id) as usize, cols, &sp.rgba);
                            let tx = (*id as usize) % 16;
                            let ty = (*id as usize) / 16;
                            used[ty][tx] = true;
                        }
                    }
                }
            }
            ParsedResource::Sprite(def) => {
                if let Some(start_id) = def.explicit_id {
                    let frames = generate_frames_for_def(def, &palettes, &mut emoji_atlas);
                    let mut assigned_ids = Vec::new();
                    for (frame_idx, sp) in frames.into_iter().enumerate() {
                        let slot_id = start_id + frame_idx as i32;
                        place_sprite_at_slot(slot_id, sp, &mut sprites, &mut banks, &mut used, &mut occupied_slots, true);
                        assigned_ids.push(slot_id);
                    }
                    if let Some(ref name) = def.name {
                        let clean_name = name.trim_start_matches(':').to_string();
                        name_table.insert(clean_name.clone(), assigned_ids.clone());
                        name_table.insert(format!(":{}", clean_name), assigned_ids.clone());
                    }
                }
            }
        }
    }

    for res in &parsed_resources {
        if let ParsedResource::Sprite(def) = res {
            if def.explicit_id.is_none() {
                let frames = generate_frames_for_def(def, &palettes, &mut emoji_atlas);
                let mut assigned_ids = Vec::new();

                for sp in frames {
                    let tiles_w = (sp.width as usize + 15) / 16;
                    let tiles_h = (sp.height as usize + 15) / 16;
                    let mut found_slot: Option<(i32, usize, usize)> = None;

                    for candidate_id in 1..256 {
                        let tx = candidate_id % 16;
                        let ty = candidate_id / 16;
                        if tx + tiles_w <= 16 && ty + tiles_h <= 16 {
                            let mut fits = true;
                            for dy in 0..tiles_h {
                                for dx in 0..tiles_w {
                                    if used[ty + dy][tx + dx] {
                                        fits = false;
                                        break;
                                    }
                                }
                                if !fits {
                                    break;
                                }
                            }
                            if fits {
                                found_slot = Some((candidate_id as i32, tx, ty));
                                break;
                            }
                        }
                    }

                    if let Some((slot_id, _, _)) = found_slot {
                        place_sprite_at_slot(slot_id, sp, &mut sprites, &mut banks, &mut used, &mut occupied_slots, false);
                        assigned_ids.push(slot_id);
                    } else {
                        eprintln!("Warning: No available slot for sprite {:?}", def.name);
                    }
                }

                if let Some(ref name) = def.name {
                    let clean_name = name.trim_start_matches(':').to_string();
                    name_table.insert(clean_name.clone(), assigned_ids.clone());
                    name_table.insert(format!(":{}", clean_name), assigned_ids.clone());
                }
            }
        }
    }

    (sprites, banks, palettes, name_table)
}

/// `__END__` 以降のスプライト定義をパースする（後方互換ラッパー）
pub fn parse_tail_resources(data_section: &str) -> HashMap<i32, SpriteData> {
    parse_tail_resources_full(data_section, None).0
}

/// タイルマップ管理構造体（1セル = 16x16 スプライト番号、`-1` は空タイル）
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tilemap {
    pub cells: HashMap<(i32, i32), i32>,
    pub width: i32,
    pub height: i32,
}

#[allow(dead_code)]
fn parse_map_tile_token(tok: &str) -> i32 {
    if matches!(tok, "." | ".." | "_" | "-") {
        return -1;
    }
    if let Some(hex) = tok.strip_prefix("0x").or_else(|| tok.strip_prefix("0X")) {
        return i32::from_str_radix(hex, 16).unwrap_or(-1);
    }
    if let Ok(v) = tok.parse::<i32>() {
        return v;
    }
    i32::from_str_radix(tok, 16).unwrap_or(-1)
}

impl Tilemap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, x: i32, y: i32) -> i32 {
        self.cells.get(&(x, y)).copied().unwrap_or(-1)
    }

    pub fn set(&mut self, x: i32, y: i32, val: i32) {
        if val < 0 {
            self.cells.remove(&(x, y));
        } else {
            self.cells.insert((x, y), val);
        }
        if x >= 0 && x + 1 > self.width {
            self.width = x + 1;
        }
        if y >= 0 && y + 1 > self.height {
            self.height = y + 1;
        }
    }

    pub fn remove(&mut self, x: i32, y: i32) {
        self.cells.remove(&(x, y));
    }

    /// 1行分のテキスト（空白・カンマ区切りトークン、または1文字1タイルの16進文字列 `0`..`F`/`.`）を行 `y` に反映する
    pub fn parse_row_line(&mut self, start_x: i32, y: i32, line: &str) {
        static EMPTY_ALIASES: std::sync::LazyLock<HashMap<char, i32>> = std::sync::LazyLock::new(HashMap::new);
        static EMPTY_NAMES: std::sync::LazyLock<HashMap<String, Vec<i32>>> = std::sync::LazyLock::new(HashMap::new);
        self.parse_row_line_with_symbols(start_x, y, line, &EMPTY_ALIASES, &EMPTY_NAMES);
    }

    /// エイリアスおよびスプライト名テーブルを考慮して行 `y` に反映する
    pub fn parse_row_line_with_symbols(
        &mut self,
        start_x: i32,
        y: i32,
        line: &str,
        aliases: &HashMap<char, i32>,
        names: &HashMap<String, Vec<i32>>,
    ) {
        let mut ignored = Vec::new();
        self.parse_row_line_with_symbols_tracking(
            start_x,
            y,
            line,
            aliases,
            names,
            "default",
            &mut ignored,
        );
    }

    /// エイリアスおよびスプライト名テーブルを考慮して行 `y` に反映し、未解決トークンを記録する
    pub fn parse_row_line_with_symbols_tracking(
        &mut self,
        start_x: i32,
        y: i32,
        line: &str,
        aliases: &HashMap<char, i32>,
        names: &HashMap<String, Vec<i32>>,
        map_name: &str,
        unresolved: &mut Vec<UnresolvedMapToken>,
    ) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        if trimmed.starts_with('#') && !aliases.contains_key(&'#') {
            return;
        }
        if trimmed.contains(|c: char| c.is_ascii_whitespace() || c == ',') {
            let mut x = start_x;
            for token in trimmed.split(|c: char| c.is_ascii_whitespace() || c == ',') {
                let tok = token.trim();
                if tok.is_empty() {
                    continue;
                }
                let val = if matches!(tok, "." | ".." | "_" | "-") {
                    -1
                } else if let Some(hex) = tok.strip_prefix("0x").or_else(|| tok.strip_prefix("0X")) {
                    match i32::from_str_radix(hex, 16) {
                        Ok(v) => v,
                        Err(_) => {
                            unresolved.push(UnresolvedMapToken {
                                map_name: map_name.to_string(),
                                x,
                                y,
                                token: tok.to_string(),
                            });
                            -1
                        }
                    }
                } else if let Ok(v) = tok.parse::<i32>() {
                    v
                } else if let Some(ids) = names.get(tok).or_else(|| {
                    if let Some(stripped) = tok.strip_prefix(':') {
                        names.get(stripped)
                    } else {
                        names.get(&format!(":{}", tok))
                    }
                }) {
                    ids.first().copied().unwrap_or(-1)
                } else if tok.chars().count() == 1 && let Some(&id) = aliases.get(&tok.chars().next().unwrap()) {
                    id
                } else {
                    match i32::from_str_radix(tok, 16) {
                        Ok(v) => v,
                        Err(_) => {
                            unresolved.push(UnresolvedMapToken {
                                map_name: map_name.to_string(),
                                x,
                                y,
                                token: tok.to_string(),
                            });
                            -1
                        }
                    }
                };
                self.set(x, y, val);
                x += 1;
            }
        } else {
            for (dx, ch) in trimmed.chars().enumerate() {
                let x = start_x + dx as i32;
                let val = if let Some(&id) = aliases.get(&ch) {
                    id
                } else {
                    match ch {
                        '.' | '_' | '-' => -1,
                        c if c.is_ascii_hexdigit() => c.to_digit(16).map(|v| v as i32).unwrap_or(-1),
                        _ => {
                            unresolved.push(UnresolvedMapToken {
                                map_name: map_name.to_string(),
                                x,
                                y,
                                token: ch.to_string(),
                            });
                            -1
                        }
                    }
                };
                self.set(x, y, val);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedMapToken {
    pub map_name: String,
    pub x: i32,
    pub y: i32,
    pub token: String,
}

#[derive(Debug, Clone)]
pub struct TilemapStore {
    pub maps: HashMap<String, Rc<RefCell<Tilemap>>>,
    pub order: Vec<String>,
    pub current: String,
    pub initial_maps: HashMap<String, Tilemap>,
    pub objects_by_map: HashMap<String, Vec<MapObject>>,
    pub unresolved_tokens: Vec<UnresolvedMapToken>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectTileOverlap {
    pub map_name: String,
    pub obj_type: String,
    pub x: i32,
    pub y: i32,
    pub tile_id: i32,
}

pub fn normalize_map_name(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches(':');
    if trimmed.is_empty() {
        "default".to_string()
    } else {
        trimmed.to_string()
    }
}

impl TilemapStore {
    pub fn new_empty() -> Self {
        let mut maps = HashMap::new();
        let default_map = Tilemap::new();
        maps.insert("default".to_string(), Rc::new(RefCell::new(default_map.clone())));
        let mut initial_maps = HashMap::new();
        initial_maps.insert("default".to_string(), default_map);
        Self {
            maps,
            order: Vec::new(),
            current: "default".to_string(),
            initial_maps,
            objects_by_map: HashMap::new(),
            unresolved_tokens: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub fn find_object_tile_overlaps(&self) -> Vec<ObjectTileOverlap> {
        let mut overlaps = Vec::new();
        let mut map_names: Vec<&String> = self.objects_by_map.keys().collect();
        map_names.sort();
        for map_name in map_names {
            let Some(objs) = self.objects_by_map.get(map_name) else {
                continue;
            };
            let Some(tmap_rc) = self.maps.get(map_name) else {
                continue;
            };
            let tmap = tmap_rc.borrow();
            for obj in objs {
                if let Some(&tile_id) = tmap.cells.get(&(obj.x, obj.y))
                    && tile_id >= 0
                {
                    overlaps.push(ObjectTileOverlap {
                        map_name: map_name.clone(),
                        obj_type: obj.obj_type.clone(),
                        x: obj.x,
                        y: obj.y,
                        tile_id,
                    });
                }
            }
        }
        overlaps
    }

    pub fn current_map(&self) -> Rc<RefCell<Tilemap>> {
        self.maps
            .get(&self.current)
            .or_else(|| self.maps.get("default"))
            .expect("default tilemap must exist")
            .clone()
    }

    pub fn default_map(&self) -> Rc<RefCell<Tilemap>> {
        self.maps
            .get("default")
            .expect("default tilemap must exist")
            .clone()
    }

    pub fn resolve_map(&self, name: Option<&str>) -> Result<Rc<RefCell<Tilemap>>, mrubyedge::Error> {
        let target = match name {
            None => &self.current,
            Some(n) => n,
        };
        if let Some(m) = self.maps.get(target) {
            Ok(m.clone())
        } else {
            Err(mrubyedge::Error::ArgumentError(format!(
                "unknown map :{}",
                target
            )))
        }
    }

    pub fn has_map_or_objects(&self, name: &str) -> bool {
        name == "default"
            || self.maps.contains_key(name)
            || self.objects_by_map.contains_key(name)
    }

    pub fn reset_map(&mut self, name: Option<&str>) -> Result<(), mrubyedge::Error> {
        let target = name.unwrap_or(&self.current).to_string();
        if target == "all" && name.is_some() {
            for (k, cell) in &self.maps {
                let init = self.initial_maps.get(k).cloned().unwrap_or_default();
                *cell.borrow_mut() = init;
            }
            return Ok(());
        }
        let cell = self.resolve_map(Some(&target))?;
        let init = self.initial_maps.get(&target).cloned().unwrap_or_default();
        *cell.borrow_mut() = init;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum MapPropValue {
    Integer(i64),
    Float(f64),
    String(String),
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MapObject {
    pub obj_type: String,
    pub x: i32,
    pub y: i32,
    pub props: HashMap<String, MapPropValue>,
}

pub fn tokenize_object_line(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;

    for ch in line.chars() {
        if ch == '"' {
            in_quote = !in_quote;
            cur.push(ch);
        } else if ch.is_whitespace() && !in_quote {
            if !cur.is_empty() {
                tokens.push(cur.clone());
                cur.clear();
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

pub fn parse_prop_value(val_str: &str) -> MapPropValue {
    let s = val_str.trim();
    if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
        return MapPropValue::String(s[1..s.len() - 1].to_string());
    }
    if s == "true" {
        return MapPropValue::Bool(true);
    }
    if s == "false" {
        return MapPropValue::Bool(false);
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if let Ok(v) = i64::from_str_radix(hex, 16) {
            return MapPropValue::Integer(v);
        }
    }
    if let Ok(i) = s.parse::<i64>() {
        return MapPropValue::Integer(i);
    }
    if let Ok(f) = s.parse::<f64>() {
        return MapPropValue::Float(f);
    }
    MapPropValue::String(s.to_string())
}

/// `__END__` や `.map` の `@OBJECTS` セクションをパースして `Vec<MapObject>` を生成する
pub fn parse_tail_objects(data_section: &str) -> Vec<MapObject> {
    let mut objects = Vec::new();
    let mut in_objects = false;

    for raw_line in data_section.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        if let Some(rest) = line.strip_prefix("@OBJECTS")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            in_objects = true;
            continue;
        } else if line.starts_with('@') {
            in_objects = false;
        } else if in_objects {
            let tokens = tokenize_object_line(line);
            if tokens.len() < 3 {
                continue;
            }
            let obj_type = tokens[0].clone();
            let x = tokens[1].parse::<i32>().unwrap_or(0);
            let y = tokens[2].parse::<i32>().unwrap_or(0);
            let mut props = HashMap::new();

            for tok in &tokens[3..] {
                let mut parts = tok.splitn(2, '=');
                let key = parts.next().unwrap_or("").trim();
                if key.is_empty() {
                    continue;
                }
                if let Some(val) = parts.next() {
                    props.insert(key.to_string(), parse_prop_value(val));
                } else {
                    props.insert(key.to_string(), MapPropValue::Bool(true));
                }
            }

            objects.push(MapObject {
                obj_type,
                x,
                y,
                props,
            });
        }
    }

    objects
}

impl MapObject {
    pub fn to_ruby_hash(&self) -> Rc<RObject> {
        let mut pairs: Vec<(String, Rc<RObject>)> = Vec::new();
        pairs.push(("type".to_string(), Rc::new(RObject::symbol(mrubyedge::yamrb::value::RSym::new(self.obj_type.clone())))));
        pairs.push(("x".to_string(), Rc::new(RObject::integer(self.x as i64))));
        pairs.push(("y".to_string(), Rc::new(RObject::integer(self.y as i64))));
        for (k, v) in &self.props {
            let robj = match v {
                MapPropValue::Integer(n) => Rc::new(RObject::integer(*n)),
                MapPropValue::Float(f) => Rc::new(RObject::float(*f)),
                MapPropValue::String(s) => Rc::new(RObject::string(s.clone())),
                MapPropValue::Bool(b) => Rc::new(RObject::boolean(*b)),
            };
            pairs.push((k.clone(), robj));
        }

        let mut hash = mrubyedge::yamrb::value::RHash::default();
        for (k, v) in pairs {
            let sym_obj = Rc::new(RObject::symbol(mrubyedge::yamrb::value::RSym::new(k)));
            if let Ok(hkey) = sym_obj.as_hash_key() {
                hash.insert(hkey, (sym_obj, v));
            }
        }
        Rc::new(RObject::hash(hash))
    }
}

fn try_resolve_alias_target(target_str: &str, names: &HashMap<String, Vec<i32>>) -> Option<i32> {
    let clean = target_str.trim();
    if clean.is_empty() {
        return None;
    }
    // 1. 整数ID
    if let Ok(id) = clean.parse::<i32>() {
        return Some(id);
    }
    // 2. シンボルまたはスプライト名 (:wall or wall)
    let sym_key = if let Some(stripped) = clean.strip_prefix(':') {
        stripped
    } else {
        clean
    };
    if let Some(ids) = names.get(sym_key).or_else(|| names.get(&format!(":{}", sym_key))) {
        if let Some(&first) = ids.first() {
            return Some(first);
        }
    }
    None
}

/// `@MAP` セクション内の1文字エイリアス宣言（例: `W = :wall`, `C = :chest  $ = :coin`）を解析する
pub fn parse_alias_declarations(
    line: &str,
    names: &HashMap<String, Vec<i32>>,
    aliases: &mut HashMap<char, i32>,
) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    if !trimmed.contains('=') && !trimmed.contains(':') {
        return false;
    }

    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let mut i = 0;
    let mut found_any = false;
    let mut all_valid = true;

    while i < tokens.len() {
        let tok = tokens[i];

        // 1. "key=val" や "key:val"（1トークン内にある場合）
        if let Some((lhs, rhs)) = tok.split_once('=').or_else(|| {
            if tok.starts_with(':') {
                None
            } else {
                tok.split_once(':')
            }
        }) {
            let lhs_trim = lhs.trim();
            let rhs_trim = rhs.trim();

            if lhs_trim.chars().count() == 1 {
                let alias_char = lhs_trim.chars().next().unwrap();
                let target_str = if !rhs_trim.is_empty() {
                    rhs_trim
                } else if i + 1 < tokens.len() {
                    i += 1;
                    tokens[i]
                } else {
                    ""
                };

                if let Some(target_id) = try_resolve_alias_target(target_str, names) {
                    aliases.insert(alias_char, target_id);
                    found_any = true;
                    i += 1;
                    continue;
                }
            }
        } else if tok.chars().count() == 1 && i + 1 < tokens.len() {
            // 2. "key = val", "key : val", "key =val", "key :val"
            let alias_char = tok.chars().next().unwrap();
            let next_tok = tokens[i + 1];

            if next_tok == "=" || next_tok == ":" {
                if i + 2 < tokens.len() {
                    let target_str = tokens[i + 2];
                    if let Some(target_id) = try_resolve_alias_target(target_str, names) {
                        aliases.insert(alias_char, target_id);
                        found_any = true;
                        i += 3;
                        continue;
                    }
                }
            } else if let Some(stripped) = next_tok.strip_prefix('=').or_else(|| next_tok.strip_prefix(':')) {
                let target_str = if !stripped.is_empty() {
                    stripped
                } else if i + 2 < tokens.len() {
                    tokens[i + 2]
                } else {
                    ""
                };
                if let Some(target_id) = try_resolve_alias_target(target_str, names) {
                    aliases.insert(alias_char, target_id);
                    found_any = true;
                    i += if stripped.is_empty() { 3 } else { 2 };
                    continue;
                }
            }
        }

        // 行末コメント（例: `# = :wall # 壁`）への対応
        if found_any && tok.starts_with('#') {
            break;
        }

        all_valid = false;
        break;
    }

    found_any && all_valid
}

/// `__END__` 以降の `@MAP [offset_x] [offset_y]` セクションをパースして `Tilemap` を生成する（後方互換ラッパー）
pub fn parse_tail_map(data_section: &str) -> Tilemap {
    let (_, _, _, name_table) = parse_tail_resources_full(data_section, None);
    static EMPTY_ALIASES: std::sync::LazyLock<HashMap<char, i32>> = std::sync::LazyLock::new(HashMap::new);
    parse_tail_map_with_symbols(data_section, &EMPTY_ALIASES, &name_table).0
}

/// `@MAP [:name] [offset_x] [offset_y]` ヘッダの引数を解析する
fn parse_map_section_header(rest: &str) -> (String, i32, i32) {
    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.is_empty() || parts[0].starts_with('#') {
        return ("default".to_string(), 0, 0);
    }
    if let Ok(ox) = parts[0].parse::<i32>() {
        let oy = parts
            .get(1)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0);
        return ("default".to_string(), ox, oy);
    }
    let name = normalize_map_name(parts[0]);
    let ox = parts
        .get(1)
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0);
    let oy = parts
        .get(2)
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0);
    (name, ox, oy)
}

/// `@OBJECTS [:name]` ヘッダの引数を解析する
fn parse_objects_section_header(rest: &str, last_map_name: &str) -> String {
    let parts: Vec<&str> = rest.split_whitespace().collect();
    match parts.first() {
        Some(tok) if !tok.starts_with('#') => normalize_map_name(tok),
        _ => last_map_name.to_string(),
    }
}

/// 1行分の `@OBJECTS` データを `MapObject` に変換する
fn parse_object_data_line(line: &str) -> Option<MapObject> {
    let tokens = tokenize_object_line(line);
    if tokens.len() < 3 {
        return None;
    }
    let obj_type = tokens[0].clone();
    let x = tokens[1].parse::<i32>().unwrap_or(0);
    let y = tokens[2].parse::<i32>().unwrap_or(0);
    let mut props = HashMap::new();

    for tok in &tokens[3..] {
        let mut parts = tok.splitn(2, '=');
        let key = parts.next().unwrap_or("").trim();
        if key.is_empty() {
            continue;
        }
        if let Some(val) = parts.next() {
            props.insert(key.to_string(), parse_prop_value(val));
        } else {
            props.insert(key.to_string(), MapPropValue::Bool(true));
        }
    }

    Some(MapObject {
        obj_type,
        x,
        y,
        props,
    })
}

fn is_known_tail_directive(line: &str) -> bool {
    const DIRECTIVES: &[&str] = &[
        "@MAP",
        "@OBJECTS",
        "@SPRITE_B64",
        "@SPRITE",
        "@PALETTE",
        "@SFX",
        "@BGM",
        "@MUSIC",
        "@BANK",
        "@SHEET",
        "@CONFIG",
        "@BG",
        "@PNG",
        "@B64",
        "@ANIM",
    ];
    DIRECTIVES.iter().any(|dir| {
        line.strip_prefix(dir)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
    })
}

fn looks_like_at_alias_line(line: &str) -> bool {
    if !line.starts_with('@') || is_known_tail_directive(line) {
        return false;
    }
    let rest = line[1..].trim_start();
    rest.starts_with('=') || rest.starts_with(':')
}

fn looks_like_hash_alias_line(line: &str) -> bool {
    if !line.starts_with('#') {
        return false;
    }
    let after = &line[1..];
    if after.trim_start().starts_with('=') {
        return true;
    }
    after.starts_with(':')
        && after[1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

/// 複数名前付き `@MAP` と `@OBJECTS` を一括パースし、`TilemapStore` と最新のエイリアステーブルを返す
pub fn parse_tail_maps_and_objects(
    data_section: &str,
    initial_aliases: &HashMap<char, i32>,
    names: &HashMap<String, Vec<i32>>,
) -> (TilemapStore, HashMap<char, i32>) {
    enum Section {
        None,
        Map {
            name: String,
            offset_x: i32,
            cur_y: i32,
        },
        Objects {
            map_name: String,
        },
    }

    let mut raw_maps: HashMap<String, Tilemap> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut objects_by_map: HashMap<String, Vec<MapObject>> = HashMap::new();
    let mut unresolved_tokens: Vec<UnresolvedMapToken> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut aliases = initial_aliases.clone();
    let mut section = Section::None;
    let mut last_map_name = "default".to_string();

    for raw_line in data_section.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(rest) = line.strip_prefix("@MAP")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            let (name, offset_x, offset_y) = parse_map_section_header(rest);
            if !raw_maps.contains_key(&name) {
                order.push(name.clone());
                raw_maps.insert(name.clone(), Tilemap::new());
            }
            last_map_name = name.clone();
            section = Section::Map {
                name,
                offset_x,
                cur_y: offset_y,
            };
            continue;
        } else if let Some(rest) = line.strip_prefix("@OBJECTS")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            let map_name = parse_objects_section_header(rest, &last_map_name);
            section = Section::Objects { map_name };
            continue;
        } else if line.starts_with('@') {
            if let Section::Map { ref name, .. } = section
                && looks_like_at_alias_line(line)
            {
                warnings.push(format!(
                    "[WARNING] Map :{}: `@` cannot be used as a tile alias (`{}`); lines starting with `@` are treated as section directives and terminate `@MAP`",
                    name, line
                ));
            }
            section = Section::None;
            continue;
        }

        match &mut section {
            Section::Map {
                name,
                offset_x,
                cur_y,
            } => {
                let had_hash_alias = aliases.contains_key(&'#');
                let hash_alias_syntax = looks_like_hash_alias_line(line);
                // エイリアス宣言行であれば aliases を更新して行カウントは進めない
                if parse_alias_declarations(line, names, &mut aliases) {
                    if hash_alias_syntax || (!had_hash_alias && aliases.contains_key(&'#')) {
                        warnings.push(format!(
                            "[WARNING] Map :{}: `#` is discouraged as a tile alias (`{}`); lines starting with `#` are easily confused with comments—prefer another character",
                            name, line
                        ));
                    }
                    continue;
                }
                if hash_alias_syntax {
                    warnings.push(format!(
                        "[WARNING] Map :{}: `#` is discouraged as a tile alias (`{}`); lines starting with `#` are easily confused with comments—prefer another character",
                        name, line
                    ));
                    continue;
                }

                if line.starts_with('#') {
                    let is_hash_alias = aliases.contains_key(&'#');
                    let has_sep = line.contains(|c: char| c.is_ascii_whitespace() || c == ',');
                    let is_map_data = is_hash_alias
                        && if has_sep {
                            line.split(|c: char| c.is_ascii_whitespace() || c == ',').all(|token| {
                                let tok = token.trim();
                                tok.is_empty()
                                    || tok == "."
                                    || tok == ".."
                                    || tok == "_"
                                    || tok == "-"
                                    || tok.parse::<i32>().is_ok()
                                    || names.contains_key(tok)
                                    || names.contains_key(&format!(":{}", tok))
                                    || (tok.chars().count() == 1
                                        && aliases.contains_key(&tok.chars().next().unwrap()))
                            })
                        } else {
                            line.chars().all(|ch| {
                                matches!(ch, '.' | '_' | '-')
                                    || ch.is_ascii_hexdigit()
                                    || aliases.contains_key(&ch)
                            })
                        };
                    if !is_map_data {
                        continue;
                    }
                }

                let tmap = raw_maps.entry(name.clone()).or_insert_with(Tilemap::new);
                tmap.parse_row_line_with_symbols_tracking(
                    *offset_x,
                    *cur_y,
                    line,
                    &aliases,
                    names,
                    name,
                    &mut unresolved_tokens,
                );
                *cur_y += 1;
                if *cur_y > tmap.height {
                    tmap.height = *cur_y;
                }
            }
            Section::Objects { map_name } => {
                if line.starts_with('#') {
                    continue;
                }
                if let Some(obj) = parse_object_data_line(line) {
                    objects_by_map.entry(map_name.clone()).or_default().push(obj);
                }
            }
            Section::None => {}
        }
    }

    if !raw_maps.contains_key("default") {
        raw_maps.insert("default".to_string(), Tilemap::new());
    }

    let initial_maps = raw_maps.clone();
    let maps = raw_maps
        .into_iter()
        .map(|(k, v)| (k, Rc::new(RefCell::new(v))))
        .collect();

    let store = TilemapStore {
        maps,
        order,
        current: "default".to_string(),
        initial_maps,
        objects_by_map,
        unresolved_tokens,
        warnings,
    };
    (store, aliases)
}

/// エイリアスおよびスプライト名テーブルを考慮して `Tilemap` と最新のエイリアステーブルを生成する
pub fn parse_tail_map_with_symbols(
    data_section: &str,
    initial_aliases: &HashMap<char, i32>,
    names: &HashMap<String, Vec<i32>>,
) -> (Tilemap, HashMap<char, i32>) {
    let (store, aliases) = parse_tail_maps_and_objects(data_section, initial_aliases, names);
    let default_map = store.default_map().borrow().clone();
    (default_map, aliases)
}

/// Rubyグローバル変数 `$MAP`（文字列配列または2次元整数配列）から `Tilemap` に反映する
pub fn parse_ruby_map_global(vm: &VM, tilemap: &mut Tilemap) {
    let Some(map_obj) = vm.globals.get("$MAP") else {
        return;
    };
    let RValue::Array(ref rows_cell) = map_obj.value else {
        return;
    };

    for (y, row_item) in rows_cell.borrow().iter().enumerate() {
        match &row_item.value {
            RValue::String(_, _) => {
                if let Ok(line) = String::try_from(row_item.as_ref()) {
                    tilemap.parse_row_line(0, y as i32, &line);
                }
            }
            RValue::Array(cols_cell) => {
                for (x, cell_item) in cols_cell.borrow().iter().enumerate() {
                    let val = match cell_item.value {
                        RValue::Integer(v) => v as i32,
                        RValue::Float(v) => v as i32,
                        _ => 0,
                    };
                    tilemap.set(x as i32, y as i32, val);
                }
            }
            _ => {}
        }
    }
}

/// Rubyオブジェクトの2次元配列または文字列配列 (`$SPRITES`) からスプライトをパースする
pub fn parse_ruby_sprites_global(
    vm: &VM,
    sprites: &mut HashMap<i32, SpriteData>,
    emoji_atlas: &emoji::EmojiAtlas,
) {
    let Some(sprites_obj) = vm.globals.get("$SPRITES") else {
        return;
    };
    let RValue::Array(ref list_cell) = sprites_obj.value else {
        return;
    };

    for (idx, item) in list_cell.borrow().iter().enumerate() {
        match &item.value {
            RValue::Array(rows_cell) => {
                let mut lines_owned = Vec::new();
                for row in rows_cell.borrow().iter() {
                    if let Ok(s) = String::try_from(row.as_ref()) {
                        lines_owned.push(s);
                    }
                }
                if !lines_owned.is_empty() {
                    let line_refs: Vec<&str> = lines_owned.iter().map(|s| s.as_str()).collect();
                    sprites.insert(idx as i32, SpriteData::from_lines(&line_refs));
                }
            }
            RValue::String(_, _) => {
                if let Ok(s) = String::try_from(item.as_ref()) {
                    let trimmed = s.trim();
                    if let Some(sp) = emoji_atlas.extract_sprite(trimmed) {
                        sprites.insert(idx as i32, sp);
                    } else if let Ok(sp) = SpriteData::from_base64(trimmed) {
                        sprites.insert(idx as i32, sp);
                    }
                }
            }
            _ => {}
        }
    }
}

// ==========================================
// Ruby エンジン API の登録
// ==========================================
fn arg_i32(args: &[Rc<RObject>], index: usize, default: i32) -> i32 {
    args.get(index)
        .and_then(|v| match &v.value {
            RValue::Integer(i) => Some(*i as i32),
            RValue::Float(f) => Some(*f as i32),
            _ => i32::try_from(v.as_ref()).ok(),
        })
        .unwrap_or(default)
}

fn arg_f32(args: &[Rc<RObject>], index: usize, default: f32) -> f32 {
    args.get(index)
        .and_then(|v| match &v.value {
            RValue::Integer(i) => Some(*i as f32),
            RValue::Float(f) => Some(*f as f32),
            _ => f64::try_from(v.as_ref()).ok().map(|f| f as f32),
        })
        .unwrap_or(default)
}

fn arg_bool(args: &[Rc<RObject>], index: usize, default: bool) -> bool {
    args.get(index)
        .and_then(|v| bool::try_from(v.as_ref()).ok())
        .unwrap_or(default)
}

fn arg_alpha(args: &[Rc<RObject>], index: usize) -> f32 {
    arg_f32(args, index, 1.0).clamp(0.0, 1.0)
}

fn arg_opt_i32(args: &[Rc<RObject>], index: usize) -> Option<i32> {
    args.get(index).and_then(|v| match &v.value {
        RValue::Integer(i) => Some(*i as i32),
        RValue::Float(f) => Some(*f as i32),
        _ => None,
    })
}

fn robject_to_i32(obj: &Rc<RObject>) -> Option<i32> {
    match &obj.value {
        RValue::Integer(i) => Some(*i as i32),
        RValue::Float(f) => Some(*f as i32),
        _ => i32::try_from(obj.as_ref()).ok(),
    }
}

fn arg_points(args: &[Rc<RObject>], index: usize) -> Vec<(i32, i32)> {
    let Some(obj) = args.get(index) else {
        return Vec::new();
    };
    let RValue::Array(arr) = &obj.value else {
        return Vec::new();
    };
    let elems = arr.borrow();
    if elems.is_empty() {
        return Vec::new();
    }
    if matches!(elems[0].value, RValue::Array(_)) {
        let mut pts = Vec::with_capacity(elems.len());
        for item in elems.iter() {
            if let RValue::Array(pair) = &item.value {
                let p = pair.borrow();
                if p.len() >= 2
                    && let (Some(x), Some(y)) = (robject_to_i32(&p[0]), robject_to_i32(&p[1]))
                {
                    pts.push((x, y));
                }
            }
        }
        pts
    } else {
        let mut pts = Vec::with_capacity(elems.len() / 2);
        let mut i = 0;
        while i + 1 < elems.len() {
            if let (Some(x), Some(y)) = (robject_to_i32(&elems[i]), robject_to_i32(&elems[i + 1]))
            {
                pts.push((x, y));
            }
            i += 2;
        }
        pts
    }
}

fn robject_to_u32(obj: &Rc<RObject>) -> Option<u32> {
    match &obj.value {
        RValue::Integer(i) => Some(*i as u32),
        RValue::Float(f) => Some(*f as u32),
        _ => None,
    }
}

fn robject_to_f32(obj: &Rc<RObject>) -> Option<f32> {
    match &obj.value {
        RValue::Integer(i) => Some(*i as f32),
        RValue::Float(f) => Some(*f as f32),
        _ => None,
    }
}

fn robject_to_bool(obj: &Rc<RObject>) -> Option<bool> {
    if let Ok(b) = bool::try_from(obj.as_ref()) {
        Some(b)
    } else {
        match &obj.value {
            RValue::Integer(i) => Some(*i != 0),
            _ => None,
        }
    }
}

fn parse_text_size_arg(args: &[Rc<RObject>], default_size: u32) -> u32 {
    if let Some(arg) = args.get(4) {
        if let Some(n) = robject_to_u32(arg) {
            return if n == 16 { 16 } else { 8 };
        }
        if let RValue::Hash(ref hash_cell) = arg.value {
            let hash = hash_cell.borrow();
            for (_k_obj, (k, v)) in hash.iter() {
                let key_str = match &k.value {
                    RValue::Symbol(s) => s.name.to_string(),
                    RValue::String(s, _) => String::from_utf8_lossy(&s.borrow()).to_string(),
                    _ => continue,
                };
                if key_str == "size" {
                    if let Some(n) = robject_to_u32(v) {
                        return if n == 16 { 16 } else { 8 };
                    }
                }
            }
        }
    }
    default_size
}

fn parse_measure_text_size_arg(args: &[Rc<RObject>], index: usize, default_size: u32) -> u32 {
    if let Some(arg) = args.get(index) {
        if let Some(n) = robject_to_u32(arg) {
            return if n == 16 { 16 } else { 8 };
        }
    }
    default_size
}

fn arg_text_align(args: &[Rc<RObject>], index: usize) -> TextAlign {
    let Some(arg) = args.get(index) else {
        return TextAlign::Left;
    };
    match &arg.value {
        RValue::Symbol(s) => match s.name.as_ref() {
            "center" => TextAlign::Center,
            "right" => TextAlign::Right,
            _ => TextAlign::Left,
        },
        RValue::String(s, _) => match String::from_utf8_lossy(&s.borrow()).as_ref() {
            "center" => TextAlign::Center,
            "right" => TextAlign::Right,
            _ => TextAlign::Left,
        },
        RValue::Integer(1) => TextAlign::Center,
        RValue::Integer(2) => TextAlign::Right,
        _ => TextAlign::Left,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonId {
    Left,
    Right,
    Up,
    Down,
    B1,
    B2,
    MouseLeft,
    MouseRight,
    MouseMiddle,
    Key(KeyCode),
}

impl ButtonId {
    pub fn as_name(&self) -> &'static str {
        match self {
            ButtonId::Left => "left",
            ButtonId::Right => "right",
            ButtonId::Up => "up",
            ButtonId::Down => "down",
            ButtonId::B1 => "btn_1",
            ButtonId::B2 => "btn_2",
            ButtonId::MouseLeft => "mouse_l",
            ButtonId::MouseRight => "mouse_r",
            ButtonId::MouseMiddle => "mouse_m",
            ButtonId::Key(_) => "key",
        }
    }

    pub fn is_virtual_pad(self) -> bool {
        matches!(
            self,
            ButtonId::Left
                | ButtonId::Right
                | ButtonId::Up
                | ButtonId::Down
                | ButtonId::B1
                | ButtonId::B2
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SinglePadPrimary {
    #[default]
    Unassigned,
    Keyboard1P,
    Gamepad0,
}

const VIRTUAL_PAD_BUTTONS: [ButtonId; 6] = [
    ButtonId::Left,
    ButtonId::Right,
    ButtonId::Up,
    ButtonId::Down,
    ButtonId::B1,
    ButtonId::B2,
];

#[derive(Default, Clone)]
pub struct InputState {
    pub override_enabled: bool,
    pub current_down: Vec<ButtonId>,
    pub prev_down: Vec<ButtonId>,
    pub player_down: [Vec<ButtonId>; MAX_GAMEPADS],
    pub player_prev_down: [Vec<ButtonId>; MAX_GAMEPADS],
    pub mouse_override: Option<(i32, i32)>,
    pub gamepad: Rc<RefCell<GamepadState>>,
    pub multiplayer_active: std::cell::Cell<bool>,
    pub single_pad_primary: std::cell::Cell<SinglePadPrimary>,
}

impl InputState {
    pub fn new() -> Self {
        Self::new_with_headless(true)
    }

    pub fn new_with_headless(headless: bool) -> Self {
        Self {
            override_enabled: false,
            current_down: Vec::new(),
            prev_down: Vec::new(),
            player_down: Default::default(),
            player_prev_down: Default::default(),
            mouse_override: None,
            gamepad: Rc::new(RefCell::new(GamepadState::new(headless))),
            multiplayer_active: std::cell::Cell::new(false),
            single_pad_primary: std::cell::Cell::new(SinglePadPrimary::Unassigned),
        }
    }

    pub fn mark_multiplayer_active(&self) {
        self.multiplayer_active.set(true);
    }

    pub fn set_frame_buttons(&mut self, buttons: Vec<ButtonId>) {
        self.override_enabled = true;
        self.mouse_override = None;
        self.prev_down = std::mem::replace(&mut self.current_down, buttons);
    }

    pub fn set_frame_inputs(&mut self, buttons: Vec<ButtonId>, mouse: Option<(i32, i32)>) {
        self.override_enabled = true;
        self.mouse_override = mouse;
        self.prev_down = std::mem::replace(&mut self.current_down, buttons);
    }

    pub fn set_frame_buttons_for_player(&mut self, player: usize, buttons: Vec<ButtonId>) {
        if player >= MAX_GAMEPADS {
            return;
        }
        self.override_enabled = true;
        if player == 0 {
            self.prev_down = std::mem::replace(&mut self.current_down, buttons.clone());
        }
        self.player_prev_down[player] = std::mem::replace(&mut self.player_down[player], buttons);
    }

    fn contains_button_alias(list: &[ButtonId], btn: ButtonId) -> bool {
        list.contains(&btn)
            || match btn {
                ButtonId::Left => list.contains(&ButtonId::Key(KeyCode::Left)),
                ButtonId::Right => list.contains(&ButtonId::Key(KeyCode::Right)),
                ButtonId::Up => list.contains(&ButtonId::Key(KeyCode::Up)),
                ButtonId::Down => list.contains(&ButtonId::Key(KeyCode::Down)),
                ButtonId::B1 => list.contains(&ButtonId::Key(KeyCode::Z)),
                ButtonId::B2 => list.contains(&ButtonId::Key(KeyCode::X)),
                ButtonId::Key(KeyCode::Left) => list.contains(&ButtonId::Left),
                ButtonId::Key(KeyCode::Right) => list.contains(&ButtonId::Right),
                ButtonId::Key(KeyCode::Up) => list.contains(&ButtonId::Up),
                ButtonId::Key(KeyCode::Down) => list.contains(&ButtonId::Down),
                ButtonId::Key(KeyCode::Z) => list.contains(&ButtonId::B1),
                ButtonId::Key(KeyCode::X) => list.contains(&ButtonId::B2),
                _ => false,
            }
    }

    fn contains_2p_button_alias(list: &[ButtonId], btn: ButtonId) -> bool {
        list.contains(&btn)
            || match btn {
                ButtonId::Left => list.contains(&ButtonId::Key(KeyCode::J)),
                ButtonId::Right => list.contains(&ButtonId::Key(KeyCode::L)),
                ButtonId::Up => list.contains(&ButtonId::Key(KeyCode::I)),
                ButtonId::Down => list.contains(&ButtonId::Key(KeyCode::K)),
                ButtonId::B1 => list.contains(&ButtonId::Key(KeyCode::U)),
                ButtonId::B2 => list.contains(&ButtonId::Key(KeyCode::O)),
                _ => false,
            }
    }

    fn is_1p_kb_down_in(&self, list_a: &[ButtonId], list_b: &[ButtonId], btn: ButtonId) -> bool {
        Self::contains_button_alias(list_a, btn) || Self::contains_button_alias(list_b, btn)
    }

    pub fn sync_single_pad_primary(&self) {
        let gp = self.gamepad.borrow();
        if gp.connected_count() != 1 {
            self.single_pad_primary.set(SinglePadPrimary::Unassigned);
            return;
        }
        if self.single_pad_primary.get() != SinglePadPrimary::Unassigned {
            return;
        }
        let kb_pressed = VIRTUAL_PAD_BUTTONS.iter().any(|&b| {
            if self.override_enabled {
                self.is_1p_kb_down_in(&self.current_down, &self.player_down[0], b)
            } else {
                is_button_down(b)
            }
        });
        if kb_pressed {
            self.single_pad_primary.set(SinglePadPrimary::Keyboard1P);
            return;
        }
        let pad_pressed = VIRTUAL_PAD_BUTTONS.iter().any(|&b| gp.is_down(0, b));
        if pad_pressed {
            self.single_pad_primary.set(SinglePadPrimary::Gamepad0);
        }
    }

    pub fn is_down(&self, btn: ButtonId) -> bool {
        Self::contains_button_alias(&self.current_down, btn)
    }

    pub fn is_pressed(&self, btn: ButtonId) -> bool {
        Self::contains_button_alias(&self.current_down, btn)
            && !Self::contains_button_alias(&self.prev_down, btn)
    }

    fn eval_override_frame(
        &self,
        btn: ButtonId,
        player: usize,
        gp: &GamepadState,
        use_prev: bool,
    ) -> bool {
        let (kb1_a, kb1_b, kb2, raw_p) = if use_prev {
            (
                &self.prev_down,
                &self.player_prev_down[0],
                &self.player_prev_down[1],
                &self.player_prev_down[player],
            )
        } else {
            (
                &self.current_down,
                &self.player_down[0],
                &self.player_down[1],
                &self.player_down[player],
            )
        };
        let gp_down = |slot: usize| -> bool {
            if use_prev {
                gp.is_down(slot, btn) && !gp.is_pressed(slot, btn)
            } else {
                gp.is_down(slot, btn)
            }
        };

        if btn.is_virtual_pad() && self.multiplayer_active.get() && gp.connected_count() == 1 {
            match (player, self.single_pad_primary.get()) {
                (0, SinglePadPrimary::Unassigned) => false,
                (0, SinglePadPrimary::Keyboard1P) => self.is_1p_kb_down_in(kb1_a, kb1_b, btn),
                (0, SinglePadPrimary::Gamepad0) => gp_down(0),
                (1, SinglePadPrimary::Unassigned) => Self::contains_2p_button_alias(kb2, btn),
                (1, SinglePadPrimary::Keyboard1P) => {
                    gp_down(0) || Self::contains_2p_button_alias(kb2, btn)
                }
                (1, SinglePadPrimary::Gamepad0) => {
                    self.is_1p_kb_down_in(kb1_a, kb1_b, btn)
                        || Self::contains_2p_button_alias(kb2, btn)
                }
                _ => false,
            }
        } else if player == 0 {
            self.is_1p_kb_down_in(kb1_a, kb1_b, btn) || gp_down(0)
        } else if player == 1 {
            Self::contains_2p_button_alias(kb2, btn) || gp_down(1)
        } else {
            raw_p.contains(&btn) || gp_down(player)
        }
    }

    pub fn is_down_for_player(&self, btn: ButtonId, player: usize) -> bool {
        if player >= MAX_GAMEPADS {
            return false;
        }
        if player >= 1 {
            self.mark_multiplayer_active();
        }
        self.sync_single_pad_primary();
        let gp = self.gamepad.borrow();
        self.eval_override_frame(btn, player, &gp, false)
    }

    pub fn is_pressed_for_player(&self, btn: ButtonId, player: usize) -> bool {
        if player >= MAX_GAMEPADS {
            return false;
        }
        if player >= 1 {
            self.mark_multiplayer_active();
        }
        self.sync_single_pad_primary();
        let gp = self.gamepad.borrow();
        let cur = self.eval_override_frame(btn, player, &gp, false);
        let prev = self.eval_override_frame(btn, player, &gp, true);
        cur && !prev
    }

    pub fn is_live_down_for_player(&self, btn: ButtonId, player: usize) -> bool {
        if player >= MAX_GAMEPADS {
            return false;
        }
        if player >= 1 {
            self.mark_multiplayer_active();
        }
        self.sync_single_pad_primary();
        let gp = self.gamepad.borrow();
        if btn.is_virtual_pad() && self.multiplayer_active.get() && gp.connected_count() == 1 {
            match (player, self.single_pad_primary.get()) {
                (0, SinglePadPrimary::Unassigned) => false,
                (0, SinglePadPrimary::Keyboard1P) => is_button_down(btn),
                (0, SinglePadPrimary::Gamepad0) => gp.is_down(0, btn),
                (1, SinglePadPrimary::Unassigned) => is_2p_button_down(btn),
                (1, SinglePadPrimary::Keyboard1P) => gp.is_down(0, btn) || is_2p_button_down(btn),
                (1, SinglePadPrimary::Gamepad0) => is_button_down(btn) || is_2p_button_down(btn),
                _ => false,
            }
        } else {
            is_button_down_for_player(btn, player, &gp)
        }
    }

    pub fn is_live_pressed_for_player(&self, btn: ButtonId, player: usize) -> bool {
        if player >= MAX_GAMEPADS {
            return false;
        }
        if player >= 1 {
            self.mark_multiplayer_active();
        }
        self.sync_single_pad_primary();
        let gp = self.gamepad.borrow();
        if btn.is_virtual_pad() && self.multiplayer_active.get() && gp.connected_count() == 1 {
            match (player, self.single_pad_primary.get()) {
                (0, SinglePadPrimary::Unassigned) => false,
                (0, SinglePadPrimary::Keyboard1P) => is_button_pressed(btn),
                (0, SinglePadPrimary::Gamepad0) => gp.is_pressed(0, btn),
                (1, SinglePadPrimary::Unassigned) => is_2p_button_pressed(btn),
                (1, SinglePadPrimary::Keyboard1P) => {
                    gp.is_pressed(0, btn) || is_2p_button_pressed(btn)
                }
                (1, SinglePadPrimary::Gamepad0) => {
                    is_button_pressed(btn) || is_2p_button_pressed(btn)
                }
                _ => false,
            }
        } else {
            is_button_pressed_for_player(btn, player, &gp)
        }
    }
}

#[derive(Debug, Clone)]
pub struct InputFuzzer {
    state: u64,
}

impl InputFuzzer {
    pub fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x853c49e6748fea9b
            } else {
                seed
            },
        }
    }

    fn next_u32(&mut self) -> u32 {
        self.state ^= self.state >> 12;
        self.state ^= self.state << 25;
        self.state ^= self.state >> 27;
        (self.state.wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32
    }

    /// ガチャキーモードの入力フレームを生成する。
    /// 方向キー（ニュートラル / 左右 / 上下 / 斜め）とパッドボタン（A, B）を擬似的に連打・押しっぱなしにする。
    pub fn next_frame(&mut self) -> Vec<ButtonId> {
        let mut buttons = Vec::new();

        // 1. 方向キー (ニュートラル: 35%, 左右移動: 35%, 上下: 18%, 斜め入力: 12%)
        let dir_val = self.next_u32() % 100;
        match dir_val {
            0..=34 => {} // ニュートラル
            35..=51 => buttons.push(ButtonId::Left),
            52..=69 => buttons.push(ButtonId::Right),
            70..=78 => buttons.push(ButtonId::Up),
            79..=87 => buttons.push(ButtonId::Down),
            88..=90 => {
                buttons.push(ButtonId::Up);
                buttons.push(ButtonId::Left);
            }
            91..=93 => {
                buttons.push(ButtonId::Up);
                buttons.push(ButtonId::Right);
            }
            94..=96 => {
                buttons.push(ButtonId::Down);
                buttons.push(ButtonId::Left);
            }
            _ => {
                buttons.push(ButtonId::Down);
                buttons.push(ButtonId::Right);
            }
        }

        // 2. パッドボタン B1 (ジャンプ / 決定 / 攻撃) 連打・トリガー (50%)
        if (self.next_u32() % 100) < 50 {
            buttons.push(ButtonId::B1);
        }

        // 3. パッドボタン B2 (ダッシュ / サブ攻撃 / キャンセル) 連打 (35%)
        if (self.next_u32() % 100) < 35 {
            buttons.push(ButtonId::B2);
        }

        buttons
    }
}

pub fn parse_button_name(name: &str) -> Option<ButtonId> {
    let lower = name.to_lowercase();
    match lower.as_str() {
        // --- 方向ボタン (Symbol / String 専用) ---
        "left" => Some(ButtonId::Left),
        "right" => Some(ButtonId::Right),
        "up" => Some(ButtonId::Up),
        "down" => Some(ButtonId::Down),

        // --- マウスボタン ---
        "mouse_l" | "mouse_left" | "mouse_1" | "click" | "lclick" => Some(ButtonId::MouseLeft),
        "mouse_r" | "mouse_right" | "mouse_2" | "rclick" => Some(ButtonId::MouseRight),
        "mouse_m" | "mouse_middle" | "mouse_3" | "mclick" => Some(ButtonId::MouseMiddle),

        // --- 特殊キー ---
        "space" | "key_space" => Some(ButtonId::Key(KeyCode::Space)),
        "enter" | "return" | "key_enter" => Some(ButtonId::Key(KeyCode::Enter)),
        "tab" => Some(ButtonId::Key(KeyCode::Tab)),
        "ctrl" | "lctrl" | "control" => Some(ButtonId::Key(KeyCode::LeftControl)),
        "rctrl" => Some(ButtonId::Key(KeyCode::RightControl)),
        "shift" | "lshift" => Some(ButtonId::Key(KeyCode::LeftShift)),
        "rshift" => Some(ButtonId::Key(KeyCode::RightShift)),
        "alt" | "lalt" => Some(ButtonId::Key(KeyCode::LeftAlt)),
        "ralt" => Some(ButtonId::Key(KeyCode::RightAlt)),
        "super" | "cmd" | "command" | "gui" => Some(ButtonId::Key(KeyCode::LeftSuper)),
        "escape" | "esc" => Some(ButtonId::Key(KeyCode::Escape)),
        "backspace" | "bs" => Some(ButtonId::Key(KeyCode::Backspace)),
        "delete" | "del" => Some(ButtonId::Key(KeyCode::Delete)),
        "insert" | "ins" => Some(ButtonId::Key(KeyCode::Insert)),
        "home" => Some(ButtonId::Key(KeyCode::Home)),
        "end" => Some(ButtonId::Key(KeyCode::End)),
        "pageup" | "page_up" => Some(ButtonId::Key(KeyCode::PageUp)),
        "pagedown" | "page_down" => Some(ButtonId::Key(KeyCode::PageDown)),

        // --- 数字キー (:key_0 ~ :key_9 必須) ---
        "key_0" => Some(ButtonId::Key(KeyCode::Key0)),
        "key_1" => Some(ButtonId::Key(KeyCode::Key1)),
        "key_2" => Some(ButtonId::Key(KeyCode::Key2)),
        "key_3" => Some(ButtonId::Key(KeyCode::Key3)),
        "key_4" => Some(ButtonId::Key(KeyCode::Key4)),
        "key_5" => Some(ButtonId::Key(KeyCode::Key5)),
        "key_6" => Some(ButtonId::Key(KeyCode::Key6)),
        "key_7" => Some(ButtonId::Key(KeyCode::Key7)),
        "key_8" => Some(ButtonId::Key(KeyCode::Key8)),
        "key_9" => Some(ButtonId::Key(KeyCode::Key9)),

        // --- ファンクションキー ---
        "f1" => Some(ButtonId::Key(KeyCode::F1)),
        "f2" => Some(ButtonId::Key(KeyCode::F2)),
        "f3" => Some(ButtonId::Key(KeyCode::F3)),
        "f4" => Some(ButtonId::Key(KeyCode::F4)),
        "f5" => Some(ButtonId::Key(KeyCode::F5)),
        "f6" => Some(ButtonId::Key(KeyCode::F6)),
        "f7" => Some(ButtonId::Key(KeyCode::F7)),
        "f8" => Some(ButtonId::Key(KeyCode::F8)),
        "f9" => Some(ButtonId::Key(KeyCode::F9)),
        "f10" => Some(ButtonId::Key(KeyCode::F10)),
        "f11" => Some(ButtonId::Key(KeyCode::F11)),
        "f12" => Some(ButtonId::Key(KeyCode::F12)),

        // --- アルファベット (:key_a ~ :key_z 必須) ---
        "key_a" => Some(ButtonId::Key(KeyCode::A)),
        "key_b" => Some(ButtonId::Key(KeyCode::B)),
        "key_c" => Some(ButtonId::Key(KeyCode::C)),
        "key_d" => Some(ButtonId::Key(KeyCode::D)),
        "key_e" => Some(ButtonId::Key(KeyCode::E)),
        "key_f" => Some(ButtonId::Key(KeyCode::F)),
        "key_g" => Some(ButtonId::Key(KeyCode::G)),
        "key_h" => Some(ButtonId::Key(KeyCode::H)),
        "key_i" => Some(ButtonId::Key(KeyCode::I)),
        "key_j" => Some(ButtonId::Key(KeyCode::J)),
        "key_k" => Some(ButtonId::Key(KeyCode::K)),
        "key_l" => Some(ButtonId::Key(KeyCode::L)),
        "key_m" => Some(ButtonId::Key(KeyCode::M)),
        "key_n" => Some(ButtonId::Key(KeyCode::N)),
        "key_o" => Some(ButtonId::Key(KeyCode::O)),
        "key_p" => Some(ButtonId::Key(KeyCode::P)),
        "key_q" => Some(ButtonId::Key(KeyCode::Q)),
        "key_r" => Some(ButtonId::Key(KeyCode::R)),
        "key_s" => Some(ButtonId::Key(KeyCode::S)),
        "key_t" => Some(ButtonId::Key(KeyCode::T)),
        "key_u" => Some(ButtonId::Key(KeyCode::U)),
        "key_v" => Some(ButtonId::Key(KeyCode::V)),
        "key_w" => Some(ButtonId::Key(KeyCode::W)),
        "key_x" => Some(ButtonId::Key(KeyCode::X)),
        "key_y" => Some(ButtonId::Key(KeyCode::Y)),
        "key_z" => Some(ButtonId::Key(KeyCode::Z)),

        // --- 記号キー ---
        "minus" => Some(ButtonId::Key(KeyCode::Minus)),
        "equal" => Some(ButtonId::Key(KeyCode::Equal)),
        "left_bracket" | "lbracket" | "[" => Some(ButtonId::Key(KeyCode::LeftBracket)),
        "right_bracket" | "rbracket" | "]" => Some(ButtonId::Key(KeyCode::RightBracket)),
        "semicolon" | ";" => Some(ButtonId::Key(KeyCode::Semicolon)),
        "apostrophe" | "'" => Some(ButtonId::Key(KeyCode::Apostrophe)),
        "comma" | "," => Some(ButtonId::Key(KeyCode::Comma)),
        "period" | "." => Some(ButtonId::Key(KeyCode::Period)),
        "slash" | "/" => Some(ButtonId::Key(KeyCode::Slash)),
        "backslash" | "\\" => Some(ButtonId::Key(KeyCode::Backslash)),
        "grave" | "`" => Some(ButtonId::Key(KeyCode::GraveAccent)),

        _ => None,
    }
}

pub fn parse_button_arg(args: &[Rc<RObject>], index: usize) -> Result<ButtonId, mrubyedge::Error> {
    let obj = args.get(index).ok_or_else(|| {
        mrubyedge::Error::ArgumentError(
            "btn/btnp requires a button argument (:left, :right, :up, :down, 1, 2, :mouse_l, :key_*, etc.)".to_string(),
        )
    })?;
    match &obj.value {
        RValue::Integer(i) => match *i {
            1 => Ok(ButtonId::B1),
            2 => Ok(ButtonId::B2),
            other => Err(mrubyedge::Error::ArgumentError(format!(
                "invalid button id: {} (expected 1 or 2, or symbol like :left, :right, :up, :down, :mouse_l, :key_*)",
                other
            ))),
        },
        RValue::Symbol(sym) => parse_button_name(&sym.name).ok_or_else(|| {
            mrubyedge::Error::ArgumentError(format!("unknown button symbol: :{}", sym.name))
        }),
        RValue::String(_, _) => {
            let s = String::try_from(obj.as_ref()).map_err(|_| {
                mrubyedge::Error::ArgumentError("invalid button string argument".to_string())
            })?;
            parse_button_name(&s).ok_or_else(|| {
                mrubyedge::Error::ArgumentError(format!("unknown button name: {:?}", s))
            })
        }
        _ => Err(mrubyedge::Error::ArgumentError(
            "button argument must be Integer (1, 2), Symbol, or String".to_string(),
        )),
    }
}

pub fn is_button_down(btn: ButtonId) -> bool {
    match btn {
        ButtonId::Left => is_key_down(KeyCode::Left),
        ButtonId::Right => is_key_down(KeyCode::Right),
        ButtonId::Up => is_key_down(KeyCode::Up),
        ButtonId::Down => is_key_down(KeyCode::Down),
        ButtonId::B1 => is_key_down(KeyCode::Z),
        ButtonId::B2 => is_key_down(KeyCode::X),
        ButtonId::MouseLeft => is_mouse_button_down(MouseButton::Left),
        ButtonId::MouseRight => is_mouse_button_down(MouseButton::Right),
        ButtonId::MouseMiddle => is_mouse_button_down(MouseButton::Middle),
        ButtonId::Key(k) => is_key_down(k),
    }
}

pub fn is_button_pressed(btn: ButtonId) -> bool {
    match btn {
        ButtonId::Left => is_key_pressed(KeyCode::Left),
        ButtonId::Right => is_key_pressed(KeyCode::Right),
        ButtonId::Up => is_key_pressed(KeyCode::Up),
        ButtonId::Down => is_key_pressed(KeyCode::Down),
        ButtonId::B1 => is_key_pressed(KeyCode::Z),
        ButtonId::B2 => is_key_pressed(KeyCode::X),
        ButtonId::MouseLeft => is_mouse_button_pressed(MouseButton::Left),
        ButtonId::MouseRight => is_mouse_button_pressed(MouseButton::Right),
        ButtonId::MouseMiddle => is_mouse_button_pressed(MouseButton::Middle),
        ButtonId::Key(k) => is_key_pressed(k),
    }
}

fn is_2p_button_down(btn: ButtonId) -> bool {
    match btn {
        ButtonId::Left => is_key_down(KeyCode::J),
        ButtonId::Right => is_key_down(KeyCode::L),
        ButtonId::Up => is_key_down(KeyCode::I),
        ButtonId::Down => is_key_down(KeyCode::K),
        ButtonId::B1 => is_key_down(KeyCode::U),
        ButtonId::B2 => is_key_down(KeyCode::O),
        _ => false,
    }
}

fn is_2p_button_pressed(btn: ButtonId) -> bool {
    match btn {
        ButtonId::Left => is_key_pressed(KeyCode::J),
        ButtonId::Right => is_key_pressed(KeyCode::L),
        ButtonId::Up => is_key_pressed(KeyCode::I),
        ButtonId::Down => is_key_pressed(KeyCode::K),
        ButtonId::B1 => is_key_pressed(KeyCode::U),
        ButtonId::B2 => is_key_pressed(KeyCode::O),
        _ => false,
    }
}

pub fn is_button_down_for_player(btn: ButtonId, player: usize, gamepad: &GamepadState) -> bool {
    match player {
        0 => is_button_down(btn) || gamepad.is_down(0, btn),
        1 => is_2p_button_down(btn) || gamepad.is_down(1, btn),
        2 | 3 => gamepad.is_down(player, btn),
        _ => false,
    }
}

pub fn is_button_pressed_for_player(btn: ButtonId, player: usize, gamepad: &GamepadState) -> bool {
    match player {
        0 => is_button_pressed(btn) || gamepad.is_pressed(0, btn),
        1 => is_2p_button_pressed(btn) || gamepad.is_pressed(1, btn),
        2 | 3 => gamepad.is_pressed(player, btn),
        _ => false,
    }
}

/// F5 キー、または Ctrl+R / Cmd+R (Super+R) が押されたか判定する
pub fn is_restart_key_pressed() -> bool {
    if is_key_pressed(KeyCode::F5) {
        return true;
    }
    let ctrl_or_super = is_key_down(KeyCode::LeftControl)
        || is_key_down(KeyCode::RightControl)
        || is_key_down(KeyCode::LeftSuper)
        || is_key_down(KeyCode::RightSuper);
    ctrl_or_super && is_key_pressed(KeyCode::R)
}

/// OS ウィンドウ上のスクリーン座標 (mx, my) を、
/// レターボックス比率（アスペクト比維持）に基づき 仮想画面 (virt_w x virt_h) の座標 (vx, vy) に変換する
pub fn screen_to_virtual(
    mx: f32,
    my: f32,
    win_w: f32,
    win_h: f32,
    virt_w: f32,
    virt_h: f32,
) -> (i32, i32) {
    let scale = (win_w / virt_w).min(win_h / virt_h);
    if scale <= 0.0 {
        return (0, 0);
    }
    let draw_w = virt_w * scale;
    let draw_h = virt_h * scale;
    let offset_x = ((win_w - draw_w) * 0.5).floor();
    let offset_y = ((win_h - draw_h) * 0.5).floor();

    let vx = ((mx - offset_x) / scale).floor() as i32;
    let vy = ((my - offset_y) / scale).floor() as i32;
    (vx, vy)
}

pub fn virtual_mouse_position() -> (i32, i32) {
    virtual_mouse_position_ex(SCREEN_WIDTH as f32, SCREEN_HEIGHT as f32)
}

pub fn virtual_mouse_position_ex(virt_w: f32, virt_h: f32) -> (i32, i32) {
    let (mx, my) = mouse_position();
    screen_to_virtual(
        mx,
        my,
        screen_width(),
        screen_height(),
        virt_w,
        virt_h,
    )
}

/// スプライトの元の矩形 `(x, y, w, h)` の中心を基準（ピボット）として、
/// 回転角 `rotate_deg`（度数法・時計回り）および拡大率 `scale` を適用した描画座標と `DrawTextureParams` を計算する。
pub fn compute_sprite_draw_params(
    w: f32,
    h: f32,
    x: f32,
    y: f32,
    flip_x: bool,
    flip_y: bool,
    rotate_deg: f32,
    scale: f32,
) -> Option<(f32, f32, DrawTextureParams)> {
    compute_sprite_draw_params_ext(w, h, x, y, flip_x, flip_y, rotate_deg, scale, scale)
}

/// 縦横独立スケーリング（Squash & Stretch）対応の中心ピボット計算
pub fn compute_sprite_draw_params_ext(
    w: f32,
    h: f32,
    x: f32,
    y: f32,
    flip_x: bool,
    flip_y: bool,
    rotate_deg: f32,
    scale_x: f32,
    scale_y: f32,
) -> Option<(f32, f32, DrawTextureParams)> {
    if !scale_x.is_finite()
        || !scale_y.is_finite()
        || scale_x.abs() < f32::EPSILON
        || scale_y.abs() < f32::EPSILON
    {
        return None;
    }
    let (sx, fx) = if scale_x < 0.0 {
        (-scale_x, !flip_x)
    } else {
        (scale_x, flip_x)
    };
    let (sy, fy) = if scale_y < 0.0 {
        (-scale_y, !flip_y)
    } else {
        (scale_y, flip_y)
    };

    let base_x = x.floor();
    let base_y = y.floor();
    let center_x = base_x + w * 0.5;
    let center_y = base_y + h * 0.5;
    let scaled_w = w * sx;
    let scaled_h = h * sy;
    let draw_x = center_x - scaled_w * 0.5;
    let draw_y = center_y - scaled_h * 0.5;
    let rotation = if rotate_deg.is_finite() {
        rotate_deg.to_radians()
    } else {
        0.0
    };

    Some((
        draw_x,
        draw_y,
        DrawTextureParams {
            dest_size: Some(vec2(scaled_w, scaled_h)),
            rotation,
            flip_x: fx,
            flip_y: fy,
            pivot: Some(vec2(center_x, center_y)),
            ..Default::default()
        },
    ))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawSurfaceOptions {
    pub id: i32,
    pub x: f32,
    pub y: f32,
    pub alpha: f32,
    pub blend_override: Option<BlendMode>,
    pub u_opt: Option<i32>,
    pub v_opt: Option<i32>,
    pub w_opt: Option<i32>,
    pub h_opt: Option<i32>,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rot: f32,
    pub flip_x: bool,
    pub flip_y: bool,
    pub pal_override: Option<i32>,
}

fn apply_draw_surface_kv_option(
    opts: &mut DrawSurfaceOptions,
    scale_x_opt: &mut Option<f32>,
    scale_y_opt: &mut Option<f32>,
    scale_opt: &mut Option<f32>,
    raw_key: &str,
    v: &Rc<RObject>,
) {
    match raw_key.trim_start_matches(':') {
        "x" => {
            if let Some(val) = robject_to_f32(v) {
                opts.x = val;
            }
        }
        "y" => {
            if let Some(val) = robject_to_f32(v) {
                opts.y = val;
            }
        }
        "alpha" => {
            if let Some(val) = robject_to_f32(v) {
                opts.alpha = val.clamp(0.0, 1.0);
            }
        }
        "blend" => {
            if !matches!(v.value, RValue::Nil) {
                opts.blend_override = Some(parse_blend_mode(v));
            }
        }
        "u" => opts.u_opt = robject_to_i32(v),
        "v" => opts.v_opt = robject_to_i32(v),
        "w" => opts.w_opt = robject_to_i32(v),
        "h" => opts.h_opt = robject_to_i32(v),
        "scale" => {
            if let Some(val) = robject_to_f32(v) {
                *scale_opt = Some(val);
            }
        }
        "scale_x" => {
            if let Some(val) = robject_to_f32(v) {
                *scale_x_opt = Some(val);
            }
        }
        "scale_y" => {
            if let Some(val) = robject_to_f32(v) {
                *scale_y_opt = Some(val);
            }
        }
        "rot" => {
            if let Some(val) = robject_to_f32(v) {
                opts.rot = val;
            }
        }
        "flip_x" => {
            opts.flip_x = bool::try_from(v.as_ref()).unwrap_or(false);
        }
        "flip_y" => {
            opts.flip_y = bool::try_from(v.as_ref()).unwrap_or(false);
        }
        "pal" => {
            opts.pal_override = robject_to_i32(v);
        }
        _ => {}
    }
}

pub fn parse_draw_surface_options(vm: &VM, args: &[Rc<RObject>]) -> DrawSurfaceOptions {
    let (pos, opts_hash) = if let Some(last) = args.last()
        && matches!(last.value, RValue::Hash(_))
    {
        (&args[..args.len() - 1], Some(last))
    } else {
        (args, None)
    };
    let mut opts = DrawSurfaceOptions {
        id: arg_i32(pos, 0, 0),
        x: arg_f32(pos, 1, 0.0),
        y: arg_f32(pos, 2, 0.0),
        alpha: arg_alpha(pos, 3),
        blend_override: pos
            .get(4)
            .filter(|v| !matches!(v.value, RValue::Nil))
            .map(parse_blend_mode),
        u_opt: None,
        v_opt: None,
        w_opt: None,
        h_opt: None,
        scale_x: 1.0,
        scale_y: 1.0,
        rot: 0.0,
        flip_x: false,
        flip_y: false,
        pal_override: None,
    };
    let mut scale_opt: Option<f32> = None;
    let mut scale_x_opt: Option<f32> = None;
    let mut scale_y_opt: Option<f32> = None;

    if let Some(hash_obj) = opts_hash
        && let RValue::Hash(ref hash_cell) = hash_obj.value
    {
        let hash = hash_cell.borrow();
        for (_k_obj, (k, v)) in hash.iter() {
            let key_str = match &k.value {
                RValue::Symbol(s) => s.name.to_string(),
                RValue::String(s, _) => String::from_utf8_lossy(&s.borrow()).to_string(),
                _ => continue,
            };
            apply_draw_surface_kv_option(
                &mut opts,
                &mut scale_x_opt,
                &mut scale_y_opt,
                &mut scale_opt,
                &key_str,
                v,
            );
        }
    }
    if let Some(kwargs) = vm.get_kwargs() {
        for (k, v) in kwargs.iter() {
            apply_draw_surface_kv_option(
                &mut opts,
                &mut scale_x_opt,
                &mut scale_y_opt,
                &mut scale_opt,
                k,
                v,
            );
        }
    }
    if let Some(ref kargs) = *vm.kargs.borrow() {
        for (sym, v) in kargs.iter() {
            apply_draw_surface_kv_option(
                &mut opts,
                &mut scale_x_opt,
                &mut scale_y_opt,
                &mut scale_opt,
                &sym.name,
                v,
            );
        }
    }

    opts.scale_x = scale_x_opt.or(scale_opt).unwrap_or(1.0);
    opts.scale_y = scale_y_opt.or(scale_opt).unwrap_or(1.0);
    opts
}

/// サーフェス描画パラメータ計算（左上座標 `(x, y)` 基準、回転時は描画矩形の中心ピボット）
pub fn compute_surface_draw_params(
    src_w: f32,
    src_h: f32,
    x: f32,
    y: f32,
    flip_x: bool,
    flip_y: bool,
    rotate_deg: f32,
    scale_x: f32,
    scale_y: f32,
) -> Option<(f32, f32, DrawTextureParams)> {
    if !scale_x.is_finite()
        || !scale_y.is_finite()
        || scale_x.abs() < f32::EPSILON
        || scale_y.abs() < f32::EPSILON
    {
        return None;
    }
    let (sx, fx) = if scale_x < 0.0 {
        (-scale_x, !flip_x)
    } else {
        (scale_x, flip_x)
    };
    let (sy, fy) = if scale_y < 0.0 {
        (-scale_y, !flip_y)
    } else {
        (scale_y, flip_y)
    };

    let draw_x = x.floor();
    let draw_y = y.floor();
    let scaled_w = src_w * sx;
    let scaled_h = src_h * sy;
    let center_x = draw_x + scaled_w * 0.5;
    let center_y = draw_y + scaled_h * 0.5;
    let rotation = if rotate_deg.is_finite() {
        rotate_deg.to_radians()
    } else {
        0.0
    };

    Some((
        draw_x,
        draw_y,
        DrawTextureParams {
            dest_size: Some(vec2(scaled_w, scaled_h)),
            rotation,
            flip_x: fx,
            flip_y: fy,
            pivot: Some(vec2(center_x, center_y)),
            ..Default::default()
        },
    ))
}

fn draw_sprite_transformed(
    sprite: &SpriteData,
    state: &DrawState,
    x: f32,
    y: f32,
    flip_x: bool,
    flip_y: bool,
    rotate_deg: f32,
    scale: f32,
    alpha: f32,
) {
    draw_sprite_transformed_ext(
        sprite, state, x, y, flip_x, flip_y, rotate_deg, scale, scale, alpha,
    );
}

fn draw_sprite_transformed_ext(
    sprite: &SpriteData,
    state: &DrawState,
    x: f32,
    y: f32,
    flip_x: bool,
    flip_y: bool,
    rotate_deg: f32,
    scale_x: f32,
    scale_y: f32,
    alpha: f32,
) {
    let alpha = alpha.clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return;
    }
    let Some((draw_x, draw_y, params)) = compute_sprite_draw_params_ext(
        sprite.width as f32,
        sprite.height as f32,
        x,
        y,
        flip_x,
        flip_y,
        rotate_deg,
        scale_x,
        scale_y,
    ) else {
        return;
    };
    let tint = Color::new(1.0, 1.0, 1.0, alpha);
    if state.is_default_palette() {
        if let Some(ref texture) = sprite.texture {
            draw_texture_ex(texture, draw_x, draw_y, tint, params);
        }
    } else if let Some(texture) = sprite.get_or_build_pal_texture(&state.pal_map, state.palt_mask, &state.palette_rgba) {
        draw_texture_ex(&texture, draw_x, draw_y, tint, params);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BgFitMode {
    Auto,
    None,
    Screen,
    Cover,
    Height,
    Width,
    Contain,
}

struct BgDrawOptions {
    x: f32,
    y: f32,
    scale: f32,
    scale_specified: bool,
    fit_mode: BgFitMode,
    dim: f32,
    alpha: f32,
    tint: Color,
    filter: FilterMode,
    scroll_x: f32,
    scroll_y: f32,
    loop_x: bool,
    mirror_x: bool,
    loop_y: bool,
    mirror_y: bool,
}

fn parse_robject_f32(obj: &RObject) -> Option<f32> {
    match &obj.value {
        RValue::Integer(n) => Some(*n as f32),
        RValue::Float(f) => Some(*f as f32),
        _ => None,
    }
}

fn apply_bg_kv_option(opts: &mut BgDrawOptions, key: &str, v: &RObject, palette_rgba: &PaletteRgba) {
    let key_str = key.trim_start_matches(':');
    match key_str {
        "x" => if let Some(n) = parse_robject_f32(v) { opts.x = n; },
        "y" => if let Some(n) = parse_robject_f32(v) { opts.y = n; },
        "scale" => if let Some(n) = parse_robject_f32(v) {
            opts.scale = n;
            opts.scale_specified = true;
        },
        "fit" => {
            opts.fit_mode = match &v.value {
                RValue::Bool(true) => BgFitMode::Screen,
                RValue::Bool(false) => BgFitMode::None,
                RValue::Nil => BgFitMode::Auto,
                RValue::Symbol(s) => match s.name.trim_start_matches(':') {
                    "screen" => BgFitMode::Screen,
                    "cover" => BgFitMode::Cover,
                    "height" => BgFitMode::Height,
                    "width" => BgFitMode::Width,
                    "contain" => BgFitMode::Contain,
                    "none" | "false" => BgFitMode::None,
                    "auto" => BgFitMode::Auto,
                    _ => BgFitMode::Auto,
                },
                RValue::String(s, _) => {
                    let binding = s.borrow();
                    let st = String::from_utf8_lossy(&binding);
                    match st.trim_start_matches(':') {
                        "screen" => BgFitMode::Screen,
                        "cover" => BgFitMode::Cover,
                        "height" => BgFitMode::Height,
                        "width" => BgFitMode::Width,
                        "contain" => BgFitMode::Contain,
                        "none" | "false" => BgFitMode::None,
                        "auto" => BgFitMode::Auto,
                        _ => BgFitMode::Auto,
                    }
                }
                _ => BgFitMode::Auto,
            };
        }
        "dim" => if let Some(n) = parse_robject_f32(v) { opts.dim = n.clamp(0.0, 1.0); },
        "alpha" => if let Some(n) = parse_robject_f32(v) { opts.alpha = n.clamp(0.0, 1.0); },
        "scroll_x" => if let Some(n) = parse_robject_f32(v) { opts.scroll_x = n; },
        "scroll_y" => if let Some(n) = parse_robject_f32(v) { opts.scroll_y = n; },
        "loop_x" => if let RValue::Bool(b) = v.value { opts.loop_x = b; },
        "mirror_x" => if let RValue::Bool(b) = v.value { opts.mirror_x = b; },
        "loop_y" => if let RValue::Bool(b) = v.value { opts.loop_y = b; },
        "mirror_y" => if let RValue::Bool(b) = v.value { opts.mirror_y = b; },
        "filter" => {
            let f_raw = match &v.value {
                RValue::Symbol(s) => s.name.to_string(),
                RValue::String(s, _) => String::from_utf8_lossy(&s.borrow()).to_string(),
                _ => String::new(),
            };
            let f_str = f_raw.trim_start_matches(':');
            if f_str == "nearest" {
                opts.filter = FilterMode::Nearest;
            } else if f_str == "linear" {
                opts.filter = FilterMode::Linear;
            }
        }
        "tint" => match &v.value {
            RValue::Integer(idx) => {
                let c = palette_rgba[(*idx).clamp(0, 15) as usize];
                opts.tint = Color::new(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0);
            }
            RValue::String(s, _) => {
                let st = String::from_utf8_lossy(&s.borrow()).to_string();
                if let Some(rgba) = config::parse_hex_color(&st) {
                    opts.tint = Color::new(rgba[0] as f32 / 255.0, rgba[1] as f32 / 255.0, rgba[2] as f32 / 255.0, 1.0);
                }
            }
            RValue::Array(ary) => {
                let a = ary.borrow();
                if a.len() >= 3 {
                    let r = parse_robject_f32(&a[0]).unwrap_or(255.0) / 255.0;
                    let g = parse_robject_f32(&a[1]).unwrap_or(255.0) / 255.0;
                    let b = parse_robject_f32(&a[2]).unwrap_or(255.0) / 255.0;
                    opts.tint = Color::new(r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0), 1.0);
                }
            }
            _ => {}
        },
        _ => {}
    }
}

fn parse_bg_draw_options(vm: &VM, args: &[Rc<RObject>], palette_rgba: &PaletteRgba) -> BgDrawOptions {
    let mut opts = BgDrawOptions {
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        scale_specified: false,
        fit_mode: BgFitMode::Auto,
        dim: 0.0,
        alpha: 1.0,
        tint: WHITE,
        filter: FilterMode::Linear,
        scroll_x: 0.0,
        scroll_y: 0.0,
        loop_x: false,
        mirror_x: false,
        loop_y: false,
        mirror_y: false,
    };

    if let Some(a1) = args.get(1) && !matches!(a1.value, RValue::Hash(_)) {
        opts.x = arg_f32(args, 1, 0.0);
        if let Some(a2) = args.get(2) && !matches!(a2.value, RValue::Hash(_)) {
            opts.y = arg_f32(args, 2, 0.0);
        }
    }

    if let Some(last) = args.last()
        && let RValue::Hash(ref hash_cell) = last.value
    {
        for (_k_obj, (k, v)) in hash_cell.borrow().iter() {
            let raw_key = match &k.value {
                RValue::Symbol(s) => s.name.to_string(),
                RValue::String(s, _) => String::from_utf8_lossy(&s.borrow()).to_string(),
                _ => continue,
            };
            apply_bg_kv_option(&mut opts, &raw_key, v, palette_rgba);
        }
    }

    if let Some(kwargs) = vm.get_kwargs() {
        for (k, v) in kwargs.iter() {
            apply_bg_kv_option(&mut opts, k, v, palette_rgba);
        }
    }
    if let Some(ref kargs) = *vm.kargs.borrow() {
        for (sym, v) in kargs.iter() {
            apply_bg_kv_option(&mut opts, &sym.name, v, palette_rgba);
        }
    }
    opts
}

fn resolve_bg_key(arg: &RObject) -> Option<String> {
    match &arg.value {
        RValue::Symbol(s) => Some(s.name.trim_start_matches(':').to_string()),
        RValue::String(s, _) => {
            let st = String::from_utf8_lossy(&s.borrow()).to_string();
            Some(st.trim_start_matches(':').to_string())
        }
        RValue::Integer(n) => Some(n.to_string()),
        RValue::Float(f) => Some((*f as i32).to_string()),
        _ => None,
    }
}

fn compute_bg_scale(
    tex_w: u16,
    tex_h: u16,
    screen_w: f32,
    screen_h: f32,
    opts: &BgDrawOptions,
) -> f32 {
    if tex_w == 0 || tex_h == 0 {
        return opts.scale;
    }
    let sx = screen_w / tex_w as f32;
    let sy = screen_h / tex_h as f32;
    let repeat_x = opts.loop_x || opts.mirror_x;
    let repeat_y = opts.loop_y || opts.mirror_y;

    let effective_fit = match opts.fit_mode {
        BgFitMode::Auto => {
            if opts.scale_specified {
                BgFitMode::None
            } else if (screen_w - 256.0).abs() < f32::EPSILON
                && (screen_h - 256.0).abs() < f32::EPSILON
            {
                BgFitMode::None
            } else {
                BgFitMode::Screen
            }
        }
        other => other,
    };

    match effective_fit {
        BgFitMode::Auto | BgFitMode::None => opts.scale,
        BgFitMode::Screen => {
            if repeat_x && !repeat_y {
                sy
            } else if repeat_y && !repeat_x {
                sx
            } else {
                sx.max(sy)
            }
        }
        BgFitMode::Cover => sx.max(sy),
        BgFitMode::Height => sy,
        BgFitMode::Width => sx,
        BgFitMode::Contain => sx.min(sy),
    }
}

fn draw_bg_texture(
    texture: &Texture2D,
    tex_w: u16,
    tex_h: u16,
    screen_w: f32,
    screen_h: f32,
    opts: &BgDrawOptions,
) {
    let scale = compute_bg_scale(tex_w, tex_h, screen_w, screen_h, opts);
    let draw_w = tex_w as f32 * scale;
    let draw_h = tex_h as f32 * scale;
    if draw_w <= 0.0 || draw_h <= 0.0 {
        return;
    }
    let bright = 1.0 - opts.dim;
    let color = Color::new(
        opts.tint.r * bright,
        opts.tint.g * bright,
        opts.tint.b * bright,
        opts.alpha,
    );
    texture.set_filter(opts.filter);

    let repeat_x = opts.loop_x || opts.mirror_x;
    let repeat_y = opts.loop_y || opts.mirror_y;

    let (start_x, period_x) = if repeat_x {
        let p = if opts.mirror_x { draw_w * 2.0 } else { draw_w };
        let mut off = opts.scroll_x % p;
        if off < 0.0 {
            off += p;
        }
        (opts.x - off, p)
    } else {
        (opts.x - opts.scroll_x, 0.0)
    };
    let _ = period_x;

    let (start_y, period_y) = if repeat_y {
        let p = if opts.mirror_y { draw_h * 2.0 } else { draw_h };
        let mut off = opts.scroll_y % p;
        if off < 0.0 {
            off += p;
        }
        (opts.y - off, p)
    } else {
        (opts.y - opts.scroll_y, 0.0)
    };
    let _ = period_y;

    let mut cur_y = start_y;
    let mut tile_y = 0usize;
    loop {
        if repeat_y && cur_y >= screen_h {
            break;
        }
        let y0 = if repeat_y { cur_y.floor() } else { cur_y };
        let y1 = if repeat_y { (cur_y + draw_h).floor() } else { cur_y + draw_h };
        let tile_h = if repeat_y { (y1 - y0).max(1.0) } else { draw_h };
        let flip_y = opts.mirror_y && (tile_y % 2 == 1);

        let mut cur_x = start_x;
        let mut tile_x = 0usize;
        loop {
            if repeat_x && cur_x >= screen_w {
                break;
            }
            let x0 = if repeat_x { cur_x.floor() } else { cur_x };
            let x1 = if repeat_x { (cur_x + draw_w).floor() } else { cur_x + draw_w };
            let tile_w = if repeat_x { (x1 - x0).max(1.0) } else { draw_w };
            let flip_x = opts.mirror_x && (tile_x % 2 == 1);

            draw_texture_ex(
                texture,
                x0,
                y0,
                color,
                DrawTextureParams {
                    dest_size: Some(vec2(tile_w, tile_h)),
                    flip_x,
                    flip_y,
                    ..Default::default()
                },
            );

            if !repeat_x {
                break;
            }
            cur_x += draw_w;
            tile_x += 1;
        }

        if !repeat_y {
            break;
        }
        cur_y += draw_h;
        tile_y += 1;
    }
}

fn draw_bank_rect(
    bank: &BankData,
    state: &DrawState,
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    w: f32,
    h: f32,
    flip_x: bool,
    flip_y: bool,
    rotate_deg: f32,
    scale: f32,
    alpha: f32,
) {
    draw_bank_rect_ext(
        bank, state, x, y, u, v, w, h, flip_x, flip_y, rotate_deg, scale, scale, alpha,
    );
}

fn draw_bank_rect_ext(
    bank: &BankData,
    state: &DrawState,
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    w: f32,
    h: f32,
    flip_x: bool,
    flip_y: bool,
    rotate_deg: f32,
    scale_x: f32,
    scale_y: f32,
    alpha: f32,
) {
    let alpha = alpha.clamp(0.0, 1.0);
    if alpha <= 0.0
        || !scale_x.is_finite()
        || !scale_y.is_finite()
        || scale_x.abs() < f32::EPSILON
        || scale_y.abs() < f32::EPSILON
        || w <= 0.0
        || h <= 0.0
    {
        return;
    }
    let (sx, fx) = if scale_x < 0.0 {
        (-scale_x, !flip_x)
    } else {
        (scale_x, flip_x)
    };
    let (sy, fy) = if scale_y < 0.0 {
        (-scale_y, !flip_y)
    } else {
        (scale_y, flip_y)
    };

    let (draw_x, draw_y, params) = if rotate_deg.abs() < f32::EPSILON {
        let scaled_w = w * sx;
        let scaled_h = h * sy;
        let dx = x.floor();
        let dy = y.floor();
        let p = DrawTextureParams {
            dest_size: Some(vec2(scaled_w, scaled_h)),
            source: Some(Rect { x: u, y: v, w, h }),
            rotation: 0.0,
            flip_x: fx,
            flip_y: fy,
            pivot: None,
        };
        (dx, dy, p)
    } else {
        let Some((dx, dy, mut p)) = compute_sprite_draw_params_ext(
            w,
            h,
            x,
            y,
            flip_x,
            flip_y,
            rotate_deg,
            scale_x,
            scale_y,
        ) else {
            return;
        };
        p.source = Some(Rect { x: u, y: v, w, h });
        (dx, dy, p)
    };

    bank.ensure_texture();
    let tint = Color::new(1.0, 1.0, 1.0, alpha);

    if state.is_default_palette() {
        if let Some(ref texture) = *bank.texture.borrow() {
            draw_texture_ex(texture, draw_x, draw_y, tint, params);
        }
    } else if let Some(texture) = bank.get_or_build_pal_texture(&state.pal_map, state.palt_mask, &state.palette_rgba) {
        draw_texture_ex(&texture, draw_x, draw_y, tint, params);
    }
}

/// 決定論的リプレイ用のデフォルト乱数シード（`--inputs` 指定時かつ `--seed` 未指定時に使用）
pub const DEFAULT_REPLAY_SEED: u64 = 0x5EED_CAFE_1234_5678;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputScriptEntry {
    pub start_frame: u64,
    pub end_frame: u64,
    pub buttons: Vec<ButtonId>,
    pub mouse: Option<(i32, i32)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputScript {
    pub seed: Option<u64>,
    pub entries: Vec<InputScriptEntry>,
}

fn parse_input_script_frame_range(val: &save::SaveValue) -> Result<(u64, u64), String> {
    match val {
        save::SaveValue::Int(n) if *n >= 1 => Ok((*n as u64, *n as u64)),
        save::SaveValue::String(s) => {
            if let Some((a, b)) = s.split_once("..=").or_else(|| s.split_once("..")) {
                let start = a
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| format!("Invalid start frame in input script: '{}'", s))?;
                let end = b
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| format!("Invalid end frame in input script: '{}'", s))?;
                if start == 0 || end < start {
                    return Err(format!("Invalid frame range in input script: '{}'", s));
                }
                Ok((start, end))
            } else {
                let n = s
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| format!("Invalid frame number in input script: '{}'", s))?;
                if n == 0 {
                    return Err("Frame number in input script must be >= 1".to_string());
                }
                Ok((n, n))
            }
        }
        _ => Err("Input script frame/frames must be a positive integer or 'start..end' string".to_string()),
    }
}

fn parse_input_script_button(val: &save::SaveValue) -> Result<ButtonId, String> {
    match val {
        save::SaveValue::Int(1) => Ok(ButtonId::B1),
        save::SaveValue::Int(2) => Ok(ButtonId::B2),
        save::SaveValue::String(s) => {
            let clean = s.trim().trim_start_matches(':');
            if clean == "1" {
                return Ok(ButtonId::B1);
            }
            if clean == "2" {
                return Ok(ButtonId::B2);
            }
            parse_button_name(clean)
                .ok_or_else(|| format!("Unknown button name '{}' in input script", s))
        }
        _ => Err("Input script button must be a string name or integer 1/2".to_string()),
    }
}

pub fn parse_input_script_json(json_str: &str) -> Result<InputScript, String> {
    let root = save::SaveValue::from_json_str(json_str)?;
    let (seed, items) = match root {
        save::SaveValue::Array(arr) => (None, arr),
        save::SaveValue::Object(obj) => {
            let seed = match obj.get("seed") {
                Some(save::SaveValue::Int(n)) if *n >= 0 => Some(*n as u64),
                Some(_) => return Err("'seed' in input script must be a non-negative integer".to_string()),
                None => None,
            };
            let arr = obj
                .get("inputs")
                .or_else(|| obj.get("frames"))
                .or_else(|| obj.get("events"))
                .and_then(|v| match v {
                    save::SaveValue::Array(a) => Some(a.clone()),
                    _ => None,
                })
                .ok_or_else(|| {
                    "Input script object must contain an 'inputs' (or 'frames') array".to_string()
                })?;
            (seed, arr)
        }
        _ => return Err("Input script JSON root must be an array or object".to_string()),
    };

    let mut entries = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let save::SaveValue::Object(map) = item else {
            return Err(format!("Input script entry #{} must be a JSON object", idx));
        };
        let (start_frame, end_frame) = if let Some(v) = map.get("frames").or_else(|| map.get("frame")) {
            parse_input_script_frame_range(v)?
        } else {
            return Err(format!(
                "Input script entry #{} is missing 'frame' or 'frames'",
                idx
            ));
        };

        let mut buttons = Vec::new();
        if let Some(btns_val) = map.get("btns").or_else(|| map.get("btn")) {
            match btns_val {
                save::SaveValue::Array(arr) => {
                    for b in arr {
                        let parsed = parse_input_script_button(b)?;
                        if !buttons.contains(&parsed) {
                            buttons.push(parsed);
                        }
                    }
                }
                other => {
                    let parsed = parse_input_script_button(other)?;
                    buttons.push(parsed);
                }
            }
        }

        let mouse = if let Some(m_val) = map.get("mouse") {
            match m_val {
                save::SaveValue::Array(arr) if arr.len() == 2 => {
                    let mx = match &arr[0] {
                        save::SaveValue::Int(n) => *n as i32,
                        save::SaveValue::Float(f) => *f as i32,
                        _ => return Err(format!("Entry #{}: mouse[0] must be a number", idx)),
                    };
                    let my = match &arr[1] {
                        save::SaveValue::Int(n) => *n as i32,
                        save::SaveValue::Float(f) => *f as i32,
                        _ => return Err(format!("Entry #{}: mouse[1] must be a number", idx)),
                    };
                    Some((mx, my))
                }
                _ => return Err(format!("Entry #{}: 'mouse' must be [x, y]", idx)),
            }
        } else if map.contains_key("mouse_x") || map.contains_key("mouse_y") {
            let mx = match map.get("mouse_x") {
                Some(save::SaveValue::Int(n)) => *n as i32,
                Some(save::SaveValue::Float(f)) => *f as i32,
                None => 0,
                _ => return Err(format!("Entry #{}: 'mouse_x' must be a number", idx)),
            };
            let my = match map.get("mouse_y") {
                Some(save::SaveValue::Int(n)) => *n as i32,
                Some(save::SaveValue::Float(f)) => *f as i32,
                None => 0,
                _ => return Err(format!("Entry #{}: 'mouse_y' must be a number", idx)),
            };
            Some((mx, my))
        } else {
            None
        };

        if let Some(click_val) = map.get("click") {
            let click_btn = match click_val {
                save::SaveValue::Bool(true) => Some(ButtonId::MouseLeft),
                save::SaveValue::Bool(false) => None,
                save::SaveValue::String(s) => match s.trim().trim_start_matches(':').to_lowercase().as_str() {
                    "left" | "l" | "mouse_l" | "mouse_left" => Some(ButtonId::MouseLeft),
                    "right" | "r" | "mouse_r" | "mouse_right" => Some(ButtonId::MouseRight),
                    "middle" | "m" | "mouse_m" | "mouse_middle" => Some(ButtonId::MouseMiddle),
                    _ => return Err(format!("Entry #{}: unknown click value '{}'", idx, s)),
                },
                _ => return Err(format!("Entry #{}: 'click' must be boolean or string", idx)),
            };
            if let Some(cb) = click_btn
                && !buttons.contains(&cb)
            {
                buttons.push(cb);
            }
        }

        entries.push(InputScriptEntry {
            start_frame,
            end_frame,
            buttons,
            mouse,
        });
    }

    Ok(InputScript { seed, entries })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_input_script_file(path: &std::path::Path) -> Result<InputScript, String> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read input script '{}': {}", path.display(), e))?;
    parse_input_script_json(&content)
}

impl InputScript {
    pub fn inputs_for_frame(&self, frame: u64) -> (Vec<ButtonId>, Option<(i32, i32)>) {
        let mut buttons = Vec::new();
        let mut mouse = None;
        for entry in &self.entries {
            if frame >= entry.start_frame && frame <= entry.end_frame {
                for &b in &entry.buttons {
                    if !buttons.contains(&b) {
                        buttons.push(b);
                    }
                }
                if let Some(m) = entry.mouse {
                    mouse = Some(m);
                }
            }
        }
        (buttons, mouse)
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordedInputRun {
    start_frame: u64,
    end_frame: u64,
    buttons: Vec<ButtonId>,
    mouse: Option<(i32, i32)>,
}

/// 人間プレイの入力列を RLE 圧縮し、`parse_input_script_json` 互換の JSON として保存するレコーダー。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct InputRecorder {
    pub seed: u64,
    pub output_path: std::path::PathBuf,
    pub total_frames: u64,
    runs: Vec<RecordedInputRun>,
    flushed: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl InputRecorder {
    pub fn new(seed: u64, output_path: std::path::PathBuf) -> Self {
        Self {
            seed: seed & 0x7fff_ffff_ffff_ffff,
            output_path,
            total_frames: 0,
            runs: Vec::new(),
            flushed: true,
        }
    }

    pub fn reset(&mut self, seed: u64) {
        self.seed = seed & 0x7fff_ffff_ffff_ffff;
        self.total_frames = 0;
        self.runs.clear();
        self.flushed = false;
    }

    pub fn record_frame(
        &mut self,
        frame: u64,
        buttons: Vec<ButtonId>,
        mouse: Option<(i32, i32)>,
    ) {
        self.total_frames = self.total_frames.max(frame);
        if buttons.is_empty() && mouse.is_none() {
            return;
        }
        if let Some(last) = self.runs.last_mut()
            && last.end_frame + 1 == frame
            && last.buttons == buttons
            && last.mouse == mouse
        {
            last.end_frame = frame;
        } else {
            self.runs.push(RecordedInputRun {
                start_frame: frame,
                end_frame: frame,
                buttons,
                mouse,
            });
        }
        self.flushed = false;
    }

    pub fn run_count(&self) -> usize {
        self.runs.len()
    }

    pub fn to_save_value(&self) -> save::SaveValue {
        let mut root = std::collections::BTreeMap::new();
        root.insert("seed".to_string(), save::SaveValue::Int(self.seed as i64));
        let entries: Vec<save::SaveValue> = self
            .runs
            .iter()
            .map(|run| {
                let mut obj = std::collections::BTreeMap::new();
                if run.start_frame == run.end_frame {
                    obj.insert(
                        "frame".to_string(),
                        save::SaveValue::Int(run.start_frame as i64),
                    );
                } else {
                    obj.insert(
                        "frames".to_string(),
                        save::SaveValue::String(format!("{}..{}", run.start_frame, run.end_frame)),
                    );
                }
                if !run.buttons.is_empty() {
                    let btns: Vec<save::SaveValue> = run
                        .buttons
                        .iter()
                        .filter_map(|b| match b {
                            ButtonId::Left => Some(save::SaveValue::String("left".to_string())),
                            ButtonId::Right => Some(save::SaveValue::String("right".to_string())),
                            ButtonId::Up => Some(save::SaveValue::String("up".to_string())),
                            ButtonId::Down => Some(save::SaveValue::String("down".to_string())),
                            ButtonId::B1 => Some(save::SaveValue::Int(1)),
                            ButtonId::B2 => Some(save::SaveValue::Int(2)),
                            ButtonId::MouseLeft => {
                                Some(save::SaveValue::String("mouse_l".to_string()))
                            }
                            ButtonId::MouseRight => {
                                Some(save::SaveValue::String("mouse_r".to_string()))
                            }
                            ButtonId::MouseMiddle => {
                                Some(save::SaveValue::String("mouse_m".to_string()))
                            }
                            ButtonId::Key(_) => None,
                        })
                        .collect();
                    if !btns.is_empty() {
                        obj.insert("btns".to_string(), save::SaveValue::Array(btns));
                    }
                }
                if let Some((mx, my)) = run.mouse {
                    obj.insert(
                        "mouse".to_string(),
                        save::SaveValue::Array(vec![
                            save::SaveValue::Int(mx as i64),
                            save::SaveValue::Int(my as i64),
                        ]),
                    );
                }
                save::SaveValue::Object(obj)
            })
            .collect();
        root.insert("inputs".to_string(), save::SaveValue::Array(entries));
        save::SaveValue::Object(root)
    }

    pub fn to_json_string(&self) -> String {
        self.to_save_value().to_json_string()
    }

    pub fn flush_to_file(&mut self) -> Result<std::path::PathBuf, String> {
        if let Some(parent) = self.output_path.parent()
            && !parent.as_os_str().is_empty()
            && !parent.exists()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed to create record output dir '{}': {}",
                    parent.display(),
                    e
                )
            })?;
        }
        let json = self.to_json_string();
        std::fs::write(&self.output_path, json).map_err(|e| {
            format!(
                "Failed to write input recording '{}': {}",
                self.output_path.display(),
                e
            )
        })?;
        self.flushed = true;
        Ok(self.output_path.clone())
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for InputRecorder {
    fn drop(&mut self) {
        if !self.flushed && self.total_frames > 0 {
            if let Ok(path) = self.flush_to_file() {
                println!(
                    "[record] Saved to {} ({} frames, {} entries, seed={})",
                    path.display(),
                    self.total_frames,
                    self.runs.len(),
                    self.seed
                );
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn generate_recording_seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(DEFAULT_REPLAY_SEED);
    let mixed = nanos ^ (std::process::id() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let positive = mixed & 0x7fff_ffff_ffff_ffff;
    if positive == 0 { 1 } else { positive }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn resolve_record_output_path(
    script_path: &std::path::Path,
    target: &cli::OutputTarget,
) -> std::path::PathBuf {
    let stem = script_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("game");
    let prefix = format!("{}_record", stem);
    preview::resolve_output_path(
        target.as_explicit_path(),
        std::path::Path::new("screenshots"),
        &prefix,
        "json",
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn sample_live_record_inputs(
    rt: &GameRuntime,
    cur_virt_w: u32,
    cur_virt_h: u32,
    prev_mouse: &mut Option<(i32, i32)>,
) -> (Vec<ButtonId>, Option<(i32, i32)>) {
    let mut buttons = Vec::new();
    {
        let input_st = rt.input_state.borrow();
        let gp = input_st.gamepad.borrow();
        for b in VIRTUAL_PAD_BUTTONS {
            if is_button_down_for_player(b, 0, &gp) {
                buttons.push(b);
            }
        }
    }
    let mut any_mouse_btn = false;
    for mb in [ButtonId::MouseLeft, ButtonId::MouseRight, ButtonId::MouseMiddle] {
        if is_button_down(mb) {
            buttons.push(mb);
            any_mouse_btn = true;
        }
    }
    let cur_mouse = virtual_mouse_position_ex(cur_virt_w as f32, cur_virt_h as f32);
    let in_bounds = cur_mouse.0 >= 0
        && cur_mouse.0 < cur_virt_w as i32
        && cur_mouse.1 >= 0
        && cur_mouse.1 < cur_virt_h as i32;
    let moved = match *prev_mouse {
        Some(prev) => prev != cur_mouse,
        None => false,
    };
    *prev_mouse = Some(cur_mouse);
    let recorded_mouse = if any_mouse_btn || (moved && in_bounds) {
        Some(cur_mouse)
    } else {
        None
    };
    (buttons, recorded_mouse)
}

#[derive(Debug, Clone, PartialEq)]
pub struct TraceEventEntry {
    pub name: String,
    pub data: Option<save::SaveValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TraceFrameRecord {
    pub frame: u64,
    pub inputs: Vec<String>,
    pub mouse: Option<(i32, i32)>,
    pub state: Option<std::collections::BTreeMap<String, save::SaveValue>>,
    pub vars: Option<std::collections::BTreeMap<String, save::SaveValue>>,
    pub events: Vec<TraceEventEntry>,
}

#[derive(Debug, Default, Clone)]
pub struct TraceState {
    pub enabled: bool,
    pub current_frame: u64,
    pub current_state: Option<std::collections::BTreeMap<String, save::SaveValue>>,
    pub current_events: Vec<TraceEventEntry>,
    pub frames: Vec<TraceFrameRecord>,
}

impl TraceState {
    pub fn begin_frame(&mut self, frame: u64) {
        self.current_frame = frame;
        self.current_state = None;
        self.current_events.clear();
    }

    pub fn merge_state(&mut self, map: std::collections::BTreeMap<String, save::SaveValue>) {
        if !self.enabled {
            return;
        }
        let target = self.current_state.get_or_insert_with(std::collections::BTreeMap::new);
        for (k, v) in map {
            target.insert(k, v);
        }
    }

    pub fn push_event(&mut self, name: String, data: Option<save::SaveValue>) {
        if !self.enabled {
            return;
        }
        self.current_events.push(TraceEventEntry { name, data });
    }

    pub fn end_frame(
        &mut self,
        buttons: &[ButtonId],
        mouse: Option<(i32, i32)>,
        vars: Option<std::collections::BTreeMap<String, save::SaveValue>>,
    ) {
        if !self.enabled {
            return;
        }
        let inputs = buttons.iter().map(|b| b.as_name().to_string()).collect();
        self.frames.push(TraceFrameRecord {
            frame: self.current_frame,
            inputs,
            mouse,
            state: self.current_state.take(),
            vars,
            events: std::mem::take(&mut self.current_events),
        });
    }

    pub fn to_save_value(&self, seed: Option<u64>) -> save::SaveValue {
        let mut root = std::collections::BTreeMap::new();
        if let Some(s) = seed {
            root.insert("seed".to_string(), save::SaveValue::Int(s as i64));
        }
        let frame_vals: Vec<save::SaveValue> = self
            .frames
            .iter()
            .map(|rec| {
                let mut fobj = std::collections::BTreeMap::new();
                fobj.insert("frame".to_string(), save::SaveValue::Int(rec.frame as i64));
                fobj.insert(
                    "inputs".to_string(),
                    save::SaveValue::Array(
                        rec.inputs
                            .iter()
                            .map(|s| save::SaveValue::String(s.clone()))
                            .collect(),
                    ),
                );
                if let Some((mx, my)) = rec.mouse {
                    fobj.insert(
                        "mouse".to_string(),
                        save::SaveValue::Array(vec![
                            save::SaveValue::Int(mx as i64),
                            save::SaveValue::Int(my as i64),
                        ]),
                    );
                }
                if let Some(ref st) = rec.state {
                    fobj.insert("state".to_string(), save::SaveValue::Object(st.clone()));
                }
                if let Some(ref vs) = rec.vars
                    && !vs.is_empty()
                {
                    fobj.insert("vars".to_string(), save::SaveValue::Object(vs.clone()));
                }
                if !rec.events.is_empty() {
                    let ev_arr = rec
                        .events
                        .iter()
                        .map(|ev| {
                            let mut eobj = std::collections::BTreeMap::new();
                            eobj.insert("name".to_string(), save::SaveValue::String(ev.name.clone()));
                            if let Some(ref d) = ev.data {
                                eobj.insert("data".to_string(), d.clone());
                            }
                            save::SaveValue::Object(eobj)
                        })
                        .collect();
                    fobj.insert("events".to_string(), save::SaveValue::Array(ev_arr));
                }
                save::SaveValue::Object(fobj)
            })
            .collect();
        root.insert("frames".to_string(), save::SaveValue::Array(frame_vals));
        save::SaveValue::Object(root)
    }
}

fn collect_trace_vars_from_vm(
    vm: &VM,
    current_scene: Option<&Rc<RObject>>,
    trace_vars: &[String],
) -> Option<std::collections::BTreeMap<String, save::SaveValue>> {
    if trace_vars.is_empty() {
        return None;
    }
    let mut map = std::collections::BTreeMap::new();
    for var_name in trace_vars {
        if var_name.starts_with('@') {
            let val = current_scene
                .and_then(|scene| {
                    scene
                        .ivar
                        .borrow()
                        .get(var_name)
                        .and_then(|obj| robject_to_save_value(obj.as_ref(), 0).ok())
                })
                .unwrap_or(save::SaveValue::Null);
            map.insert(var_name.clone(), val);
        } else {
            let key = var_name.trim_start_matches('$').to_string();
            let val = vm
                .globals
                .get(var_name)
                .and_then(|obj| robject_to_save_value(obj.as_ref(), 0).ok())
                .unwrap_or(save::SaveValue::Null);
            map.insert(key, val);
        }
    }
    Some(map)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_trace_json_file(
    path: &std::path::Path,
    trace: &TraceState,
    seed: Option<u64>,
) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create trace dir: {}", e))?;
    }
    let json = trace.to_save_value(seed).to_json_string();
    std::fs::write(path, json)
        .map_err(|e| format!("Failed to write trace file '{}': {}", path.display(), e))
}

#[derive(Debug, Default, Clone)]
pub struct StatsCollector {
    pub enabled: bool,
    pub no_draw: bool,
    pub total_frames: u64,
    pub frame_spr_count: u64,
    pub frame_draw_ops: u64,
    pub spr_draws_total: u64,
    pub sfx_triggers_total: u64,
    pub idle_frames: u64,
    pub first_death_frame: Option<u64>,
    pub scene_frames: std::collections::BTreeMap<String, u64>,
    pub event_counts: std::collections::BTreeMap<String, u64>,
    pub verify_hook_results: Vec<(String, Option<save::SaveValue>)>,
}

impl StatsCollector {
    pub fn begin_frame(&mut self) {
        self.frame_spr_count = 0;
        self.frame_draw_ops = 0;
    }

    pub fn record_spr(&mut self) {
        if self.enabled {
            self.frame_spr_count += 1;
        }
    }

    pub fn record_draw_op(&mut self) {
        if self.enabled {
            self.frame_draw_ops += 1;
        }
    }

    pub fn end_frame(
        &mut self,
        scene_name: &str,
        frame_sfx: u64,
        events: &[TraceEventEntry],
    ) {
        if !self.enabled {
            return;
        }
        self.total_frames += 1;
        self.spr_draws_total += self.frame_spr_count;
        self.sfx_triggers_total += frame_sfx;
        if !self.no_draw && self.frame_spr_count == 0 && self.frame_draw_ops == 0 && frame_sfx == 0
        {
            self.idle_frames += 1;
        }
        *self
            .scene_frames
            .entry(scene_name.to_string())
            .or_insert(0) += 1;
        for ev in events {
            *self.event_counts.entry(ev.name.clone()).or_insert(0) += 1;
            if ev.name == "dead" && self.first_death_frame.is_none() {
                self.first_death_frame = Some(self.total_frames);
            }
        }
    }

    pub fn idle_rate_percent(&self) -> f64 {
        if self.total_frames == 0 {
            0.0
        } else {
            (self.idle_frames as f64) * 100.0 / (self.total_frames as f64)
        }
    }

    pub fn format_summary(&self, script_label: &str) -> String {
        let frames_f = self.total_frames.max(1) as f64;
        let avg_spr = (self.spr_draws_total as f64) / frames_f;
        let avg_sfx = (self.sfx_triggers_total as f64) / frames_f;

        let scenes_json = save::SaveValue::Object(
            self.scene_frames
                .iter()
                .map(|(k, &v)| (k.clone(), save::SaveValue::Int(v as i64)))
                .collect(),
        )
        .to_json_string();
        let events_json = save::SaveValue::Object(
            self.event_counts
                .iter()
                .map(|(k, &v)| (k.clone(), save::SaveValue::Int(v as i64)))
                .collect(),
        )
        .to_json_string();

        let spr_line = if self.no_draw {
            "  spr_draws: N/A (no-draw)".to_string()
        } else {
            format!(
                "  spr_draws: total={}, avg_per_frame={:.2}",
                self.spr_draws_total, avg_spr
            )
        };
        let idle_line = if self.no_draw {
            "  idle_frames: N/A (no-draw)".to_string()
        } else {
            format!(
                "  idle_frames: {} / {} ({:.1}%)",
                self.idle_frames,
                self.total_frames,
                self.idle_rate_percent()
            )
        };

        let mut lines = vec![
            format!(
                "[uk check --stats] Summary for '{}' ({} frames{}):",
                script_label,
                self.total_frames,
                if self.no_draw { ", no-draw" } else { "" }
            ),
            format!("  scenes_frames: {}", scenes_json),
            format!("  events: {}", events_json),
        ];
        if let Some(f) = self.first_death_frame {
            lines.push(format!("  time_to_first_death: {}f", f));
        }
        lines.push(spr_line);
        lines.push(format!(
            "  sfx_triggers: total={}, avg_per_frame={:.2}",
            self.sfx_triggers_total, avg_sfx
        ));
        lines.push(idle_line);

        if !self.verify_hook_results.is_empty() {
            let hooks_desc: Vec<String> = self
                .verify_hook_results
                .iter()
                .map(|(name, val_opt)| match val_opt {
                    Some(v) => format!("{}={}", name, v.to_json_string()),
                    None => format!("{}=ok", name),
                })
                .collect();
            lines.push(format!("  verify_hooks: [{}]", hooks_desc.join(", ")));
        }

        lines.join("\n")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetricStats {
    pub count: usize,
    pub mean: f64,
    pub min: f64,
    pub max: f64,
    pub median: f64,
}

impl MetricStats {
    pub fn from_values(values: &[f64]) -> Option<Self> {
        if values.is_empty() {
            return None;
        }
        let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
        if sorted.is_empty() {
            return None;
        }
        sorted.sort_by(|a, b| a.total_cmp(b));
        let count = sorted.len();
        let sum: f64 = sorted.iter().sum();
        let mean = sum / (count as f64);
        let min = sorted[0];
        let max = sorted[count - 1];
        let median = if count % 2 == 1 {
            sorted[count / 2]
        } else {
            (sorted[count / 2 - 1] + sorted[count / 2]) * 0.5
        };
        Some(Self {
            count,
            mean,
            min,
            max,
            median,
        })
    }

    pub fn format_inline(&self) -> String {
        format!(
            "mean={:.2}, min={:.2}, max={:.2}, median={:.2}",
            self.mean, self.min, self.max, self.median
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MultiSeedStatsSummary {
    pub seed_count: usize,
    pub frames_per_seed: u32,
    pub no_draw: bool,
    pub total_frames: MetricStats,
    pub idle_rate_pct: Option<MetricStats>,
    pub spr_draws_per_frame: Option<MetricStats>,
    pub sfx_triggers_per_frame: MetricStats,
    pub time_to_first_death: Option<MetricStats>,
    pub death_seed_count: usize,
    pub scene_frames: std::collections::BTreeMap<String, MetricStats>,
    pub event_counts: std::collections::BTreeMap<String, MetricStats>,
    pub hook_numeric_metrics: std::collections::BTreeMap<String, MetricStats>,
}

impl MultiSeedStatsSummary {
    pub fn aggregate(
        per_seed_stats: &[StatsCollector],
        frames_per_seed: u32,
        no_draw: bool,
    ) -> Self {
        let seed_count = per_seed_stats.len();
        let frame_vals: Vec<f64> = per_seed_stats.iter().map(|s| s.total_frames as f64).collect();
        let total_frames = MetricStats::from_values(&frame_vals).unwrap_or(MetricStats {
            count: 0,
            mean: 0.0,
            min: 0.0,
            max: 0.0,
            median: 0.0,
        });

        let idle_rate_pct = if no_draw {
            None
        } else {
            let vals: Vec<f64> = per_seed_stats
                .iter()
                .map(|s| s.idle_rate_percent())
                .collect();
            MetricStats::from_values(&vals)
        };

        let spr_draws_per_frame = if no_draw {
            None
        } else {
            let vals: Vec<f64> = per_seed_stats
                .iter()
                .map(|s| (s.spr_draws_total as f64) / (s.total_frames.max(1) as f64))
                .collect();
            MetricStats::from_values(&vals)
        };

        let sfx_vals: Vec<f64> = per_seed_stats
            .iter()
            .map(|s| (s.sfx_triggers_total as f64) / (s.total_frames.max(1) as f64))
            .collect();
        let sfx_triggers_per_frame = MetricStats::from_values(&sfx_vals).unwrap_or(MetricStats {
            count: 0,
            mean: 0.0,
            min: 0.0,
            max: 0.0,
            median: 0.0,
        });

        let mut all_scenes = std::collections::BTreeSet::new();
        let mut all_events = std::collections::BTreeSet::new();
        for st in per_seed_stats {
            for k in st.scene_frames.keys() {
                all_scenes.insert(k.clone());
            }
            for k in st.event_counts.keys() {
                all_events.insert(k.clone());
            }
        }

        let mut scene_frames = std::collections::BTreeMap::new();
        for scene in all_scenes {
            let vals: Vec<f64> = per_seed_stats
                .iter()
                .map(|s| *s.scene_frames.get(&scene).unwrap_or(&0) as f64)
                .collect();
            if let Some(m) = MetricStats::from_values(&vals) {
                scene_frames.insert(scene, m);
            }
        }

        let mut event_counts = std::collections::BTreeMap::new();
        for ev in all_events {
            let vals: Vec<f64> = per_seed_stats
                .iter()
                .map(|s| *s.event_counts.get(&ev).unwrap_or(&0) as f64)
                .collect();
            if let Some(m) = MetricStats::from_values(&vals) {
                event_counts.insert(ev, m);
            }
        }

        let mut hook_samples: std::collections::BTreeMap<String, Vec<f64>> =
            std::collections::BTreeMap::new();
        for st in per_seed_stats {
            for (hook_name, val_opt) in &st.verify_hook_results {
                if let Some(save::SaveValue::Object(map)) = val_opt {
                    for (k, v) in map {
                        let num = match v {
                            save::SaveValue::Int(n) => Some(*n as f64),
                            save::SaveValue::Float(f) => Some(*f),
                            _ => None,
                        };
                        if let Some(n) = num {
                            let metric_key = format!("{}.{}", hook_name, k);
                            hook_samples.entry(metric_key).or_default().push(n);
                        }
                    }
                }
            }
        }
        let mut hook_numeric_metrics = std::collections::BTreeMap::new();
        for (k, vals) in hook_samples {
            if let Some(m) = MetricStats::from_values(&vals) {
                hook_numeric_metrics.insert(k, m);
            }
        }

        let first_death_vals: Vec<f64> = per_seed_stats
            .iter()
            .filter_map(|s| s.first_death_frame.map(|f| f as f64))
            .collect();
        let death_seed_count = first_death_vals.len();
        let time_to_first_death = MetricStats::from_values(&first_death_vals);

        Self {
            seed_count,
            frames_per_seed,
            no_draw,
            total_frames,
            idle_rate_pct,
            spr_draws_per_frame,
            sfx_triggers_per_frame,
            time_to_first_death,
            death_seed_count,
            scene_frames,
            event_counts,
            hook_numeric_metrics,
        }
    }

    pub fn format_summary(&self, script_label: &str) -> String {
        let mut lines = vec![
            format!(
                "[uk check --seeds] Multi-seed summary for '{}' ({} seeds, {} frames/seed{}):",
                script_label,
                self.seed_count,
                self.frames_per_seed,
                if self.no_draw { ", no-draw" } else { "" }
            ),
            format!("  frames: {}", self.total_frames.format_inline()),
        ];

        match &self.idle_rate_pct {
            Some(m) => lines.push(format!("  idle_rate(%): {}", m.format_inline())),
            None => lines.push("  idle_rate(%): N/A (no-draw)".to_string()),
        }
        match &self.spr_draws_per_frame {
            Some(m) => lines.push(format!("  spr_draws/frame: {}", m.format_inline())),
            None => lines.push("  spr_draws/frame: N/A (no-draw)".to_string()),
        }
        lines.push(format!(
            "  sfx_triggers/frame: {}",
            self.sfx_triggers_per_frame.format_inline()
        ));
        if let Some(ref m) = self.time_to_first_death {
            lines.push(format!(
                "  time_to_first_death(f): {} (dead_seeds={}/{})",
                m.format_inline(),
                self.death_seed_count,
                self.seed_count
            ));
        }

        if !self.scene_frames.is_empty() {
            lines.push("  scenes_frames:".to_string());
            for (scene, m) in &self.scene_frames {
                lines.push(format!("    {}: {}", scene, m.format_inline()));
            }
        }
        if !self.event_counts.is_empty() {
            lines.push("  events:".to_string());
            for (ev, m) in &self.event_counts {
                lines.push(format!("    {}: {}", ev, m.format_inline()));
            }
        }
        if !self.hook_numeric_metrics.is_empty() {
            lines.push("  hook_metrics:".to_string());
            for (k, m) in &self.hook_numeric_metrics {
                lines.push(format!("    {}: {}", k, m.format_inline()));
            }
        }
        lines.join("\n")
    }
}

/// `uk check` 時の静的・実行時診断（レイアウトはみ出し、未使用リソース警告）を保持する
#[derive(Debug, Default)]
pub struct CheckDiagnostics {
    pub enabled: bool,
    pub warnings: Vec<String>,
    pub seen_overflow_keys: std::collections::HashSet<String>,
    pub used_sprite_names: std::collections::HashSet<String>,
    pub used_object_types: std::collections::HashSet<String>,
}

impl CheckDiagnostics {
    pub fn record_sprite_use(&mut self, name: &str) {
        if self.enabled {
            let clean = name.trim_start_matches(':');
            if !clean.is_empty() {
                self.used_sprite_names.insert(clean.to_string());
            }
        }
    }

    pub fn record_object_use(&mut self, obj_type: &str) {
        if self.enabled {
            let clean = obj_type.trim_start_matches(':');
            if !clean.is_empty() {
                self.used_object_types.insert(clean.to_string());
            }
        }
    }

    pub fn check_print_text_overflow(
        &mut self,
        font: &BitmapFont,
        text: &str,
        x: f32,
        y: f32,
        size: u32,
        align: TextAlign,
        state: &DrawState,
    ) {
        if !self.enabled || text.is_empty() {
            return;
        }
        let is_hud = state.cam_x.abs() < f32::EPSILON && state.cam_y.abs() < f32::EPSILON;
        if !is_hud && state.clip.is_none() {
            return;
        }

        let line_h = if size == 16 { 16 } else { 8 };
        let base_y = y.floor() as i32;
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        let mut has_rect = false;

        for (idx, line) in text.split('\n').enumerate() {
            let line_w = font.measure_line_width(line, size);
            if line_w <= 0 {
                continue;
            }
            let lx = if align == TextAlign::Left {
                x.floor() as i32
            } else {
                BitmapFont::aligned_line_x(x, line_w, align) as i32
            };
            let ly = base_y + (idx as i32) * line_h;
            min_x = min_x.min(lx);
            min_y = min_y.min(ly);
            max_x = max_x.max(lx + line_w);
            max_y = max_y.max(ly + line_h);
            has_rect = true;
        }

        if !has_rect {
            return;
        }

        let (bx0, by0, bx1, by1, bound_label) = if let Some(c) = state.clip {
            (
                c.x,
                c.y,
                c.x + c.w,
                c.y + c.h,
                format!("clip ({}, {}, {}x{})", c.x, c.y, c.w, c.h),
            )
        } else {
            (
                0,
                0,
                state.screen_w,
                state.screen_h,
                format!("screen ({}x{})", state.screen_w, state.screen_h),
            )
        };

        let over_l = (bx0 - min_x).max(0);
        let over_t = (by0 - min_y).max(0);
        let over_r = (max_x - bx1).max(0);
        let over_b = (max_y - by1).max(0);

        if over_l == 0 && over_t == 0 && over_r == 0 && over_b == 0 {
            return;
        }

        let mut parts = Vec::new();
        if over_l > 0 {
            parts.push(format!("left +{}px", over_l));
        }
        if over_t > 0 {
            parts.push(format!("top +{}px", over_t));
        }
        if over_r > 0 {
            parts.push(format!("right +{}px", over_r));
        }
        if over_b > 0 {
            parts.push(format!("bottom +{}px", over_b));
        }

        let dedup_key = format!("{}@{}x{}@{}", text, min_x, min_y, bound_label);
        if self.seen_overflow_keys.insert(dedup_key) {
            self.warnings.push(format!(
                "[WARNING] print_text overflow: {:?} at ({}, {}) exceeds {} [{}]",
                text,
                min_x,
                min_y,
                bound_label,
                parts.join(", ")
            ));
        }
    }
}

/// Ruby コード本文からシンボルリテラル（`:name`）の識別子集合を抽出する（コメント・文字列リテラル内を除外）
fn collect_ruby_symbol_literals(ruby_code: &str) -> std::collections::HashSet<String> {
    let mut syms = std::collections::HashSet::new();
    let bytes = ruby_code.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    while i < len {
        let b = bytes[i];
        // 行コメントをスキップ
        if b == b'#' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // シングルクォート / ダブルクォート文字列をスキップ
        if b == b'\'' || b == b'"' {
            let quote = b;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        // `:ident` を検出（`::ident` や `foo:bar` は除外）
        if b == b':' {
            let prev_ok = if i == 0 {
                true
            } else {
                let p = bytes[i - 1];
                p != b':' && !p.is_ascii_alphanumeric() && p != b'_'
            };
            if prev_ok && i + 1 < len {
                let first = bytes[i + 1];
                if first.is_ascii_alphabetic() || first == b'_' {
                    let start = i + 1;
                    let mut end = start + 1;
                    while end < len && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                        end += 1;
                    }
                    if end < len && (bytes[end] == b'!' || bytes[end] == b'?') {
                        end += 1;
                    }
                    if let Ok(name) = std::str::from_utf8(&bytes[start..end]) {
                        syms.insert(name.to_string());
                    }
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }

    syms
}

/// Ruby コード本文から `btn(...)` / `btnp(...)` に渡された未定義ボタンシンボルを静的検出する
fn collect_invalid_button_symbol_warnings(ruby_code: &str) -> Vec<String> {
    let mut warnings = Vec::new();
    let bytes = ruby_code.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut line_num = 1usize;
    let mut prev_was_def = false;

    while i < len {
        let b = bytes[i];
        if b == b'\n' {
            line_num += 1;
            prev_was_def = false;
            i += 1;
            continue;
        }
        if b == b' ' || b == b'\t' || b == b'\r' {
            i += 1;
            continue;
        }
        // 行コメントをスキップ
        if b == b'#' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            prev_was_def = false;
            continue;
        }
        // シングルクォート / ダブルクォート文字列をスキップ
        if b == b'\'' || b == b'"' {
            let quote = b;
            i += 1;
            while i < len {
                if bytes[i] == b'\n' {
                    line_num += 1;
                }
                if bytes[i] == b'\\' {
                    if i + 1 < len && bytes[i + 1] == b'\n' {
                        line_num += 1;
                    }
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            prev_was_def = false;
            continue;
        }
        // 識別子をスキャン
        if b.is_ascii_alphabetic() || b == b'_' {
            let prev_ok = i == 0 || {
                let p = bytes[i - 1];
                !p.is_ascii_alphanumeric() && p != b'_' && p != b':' && p != b'.'
            };
            let start = i;
            let mut end = start + 1;
            while end < len && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                end += 1;
            }
            let ident = std::str::from_utf8(&bytes[start..end]).unwrap_or("");
            let has_suffix = end < len && matches!(bytes[end], b'?' | b'!' | b'=');

            if ident == "def" && prev_ok && !has_suffix {
                prev_was_def = true;
                i = end;
                continue;
            }

            if prev_ok && !prev_was_def && !has_suffix && (ident == "btn" || ident == "btnp") {
                let mut p = end;
                while p < len && (bytes[p] == b' ' || bytes[p] == b'\t') {
                    p += 1;
                }
                let sym_pos = if p < len && bytes[p] == b'(' {
                    let mut q = p + 1;
                    while q < len && matches!(bytes[q], b' ' | b'\t' | b'\r' | b'\n') {
                        q += 1;
                    }
                    Some(q)
                } else if p > end && p < len && bytes[p] == b':' {
                    Some(p)
                } else {
                    None
                };

                if let Some(sp) = sym_pos
                    && sp + 1 < len
                    && bytes[sp] == b':'
                    && (bytes[sp + 1].is_ascii_alphabetic() || bytes[sp + 1] == b'_')
                {
                    let s_start = sp + 1;
                    let mut s_end = s_start + 1;
                    while s_end < len
                        && (bytes[s_end].is_ascii_alphanumeric() || bytes[s_end] == b'_')
                    {
                        s_end += 1;
                    }
                    if let Ok(sym_name) = std::str::from_utf8(&bytes[s_start..s_end])
                        && parse_button_name(sym_name).is_none()
                    {
                        warnings.push(format!(
                            "[WARNING] Undefined button symbol :{} in {}() at line {} (will raise ArgumentError at runtime)",
                            sym_name, ident, line_num
                        ));
                    }
                }
            }

            prev_was_def = false;
            i = end;
            continue;
        }

        prev_was_def = false;
        i += 1;
    }

    warnings
}

/// `@SPRITE :name` および `@OBJECTS` の未使用リソースを検知して `[WARNING]` を生成する
#[cfg(not(target_arch = "wasm32"))]
fn collect_unused_resource_warnings(
    full_source: &str,
    runtime: &GameRuntime,
    no_draw: bool,
) -> Vec<String> {
    let (ruby_code, _) = bundle::split_ruby_source_and_tail(full_source);
    let code_symbols = collect_ruby_symbol_literals(ruby_code);
    let diag = runtime.check_diagnostics.borrow();
    let alias_ids: std::collections::HashSet<i32> =
        runtime.map_aliases.borrow().values().copied().collect();

    let mut warnings = Vec::new();

    // 1. 未使用の名前付きスプライト (@SPRITE :name)
    let mut named_sprites: std::collections::BTreeMap<String, Vec<i32>> =
        std::collections::BTreeMap::new();
    for (k, ids) in runtime.sprite_names.borrow().iter() {
        if !k.starts_with(':') {
            named_sprites.insert(k.clone(), ids.clone());
        }
    }
    for (name, ids) in named_sprites {
        let used_in_alias = ids.iter().any(|id| alias_ids.contains(id));
        let used_in_code = code_symbols.contains(&name);
        let used_in_string_no_draw = no_draw
            && (ruby_code.contains(&format!("\"{}\"", name))
                || ruby_code.contains(&format!("'{}'", name)));
        let used_at_runtime = diag.used_sprite_names.contains(&name);
        if !used_in_alias && !used_in_code && !used_in_string_no_draw && !used_at_runtime {
            warnings.push(format!(
                "[WARNING] Unused @SPRITE :{} (defined but never referenced in @MAP aliases, script symbols, or runtime draw/tile calls)",
                name
            ));
        }
    }

    // 2. 未使用のオブジェクト種別 (@OBJECTS)
    let mut obj_types: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for list in runtime.tilemap_store.borrow().objects_by_map.values() {
        for obj in list {
            if !obj.obj_type.is_empty() {
                obj_types.insert(obj.obj_type.clone());
            }
        }
    }
    for obj_type in obj_types {
        let used_in_code = code_symbols.contains(&obj_type);
        let used_at_runtime = diag.used_object_types.contains(&obj_type);
        if !used_in_code && !used_at_runtime {
            warnings.push(format!(
                "[WARNING] Unused @OBJECTS type :{} (defined in @OBJECTS but never referenced in script symbols or map_objects/objects calls)",
                obj_type
            ));
        }
    }

    warnings
}

#[cfg(not(target_arch = "wasm32"))]
fn collect_oversized_bg_warnings(runtime: &GameRuntime) -> Vec<String> {
    const MAX_BG_ENCODED_BYTES: usize = 256 * 1024;
    let cfg = runtime.config.borrow();
    let vw = cfg.screen_width.max(1);
    let vh = cfg.screen_height.max(1);
    let virtual_area = (vw as u64) * (vh as u64);

    let bgs = runtime.bgs.borrow();
    let mut entries: Vec<(&String, &bg::BgImage)> = bgs.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));

    let mut warnings = Vec::new();
    for (name, img) in entries {
        if img.is_preset {
            continue;
        }
        let w = img.width as u32;
        let h = img.height as u32;
        let area = (w as u64) * (h as u64);
        let over_dims = w > vw.saturating_mul(2) || h > vh.saturating_mul(2);
        let over_area = area > virtual_area.saturating_mul(4);
        let over_bytes = img.encoded_bytes > MAX_BG_ENCODED_BYTES;

        if over_dims || over_area || over_bytes {
            let mut reasons = Vec::new();
            if over_dims {
                reasons.push(format!("dimensions {}x{} exceed 2x virtual {}x{}", w, h, vw, vh));
            } else if over_area {
                reasons.push(format!("pixel area {}x{} exceeds 4x virtual {}x{}", w, h, vw, vh));
            }
            if over_bytes {
                reasons.push(format!(
                    "encoded size {:.1} KB exceeds 256 KB",
                    img.encoded_bytes as f64 / 1024.0
                ));
            }
            let dim_label = if w > 0 && h > 0 {
                format!("{}x{}", w, h)
            } else {
                "unknown dimensions".to_string()
            };
            let size_label = if img.encoded_bytes > 0 {
                format!(", {:.1} KB", img.encoded_bytes as f64 / 1024.0)
            } else {
                String::new()
            };
            warnings.push(format!(
                "[WARNING] Oversized @BG :{} ({}{}) for virtual screen {}x{}: {} — consider resizing to fit {}x{} (or run `uk pack --resize-bg`)",
                name,
                dim_label,
                size_label,
                vw,
                vh,
                reasons.join("; "),
                vw,
                vh
            ));
        }
    }
    warnings
}

/// 引数（Integer, Float, Symbol, String）から対応するスロットID（0フレーム目）を取得する
fn resolve_sprite_arg(
    arg: &RObject,
    names: &HashMap<String, Vec<i32>>,
) -> Option<i32> {
    match &arg.value {
        RValue::Integer(n) => Some(*n as i32),
        RValue::Float(f) => Some(*f as i32),
        RValue::Symbol(sym) => {
            let s = &sym.name;
            let clean = s.trim_start_matches(':');
            names.get(clean).or_else(|| names.get(&format!(":{}", clean))).and_then(|v| v.first().copied())
        }
        RValue::String(_, _) => {
            if let Ok(s) = String::try_from(arg) {
                let clean = s.trim_start_matches(':');
                names.get(clean).or_else(|| names.get(&format!(":{}", clean))).and_then(|v| v.first().copied())
            } else {
                None
            }
        }
        _ => None,
    }
}

/// メモリ上のピクセル配列（0..15 の整数または nil、16x16 スプライト）をダイレクト描画
fn draw_pixel_data_direct(
    data: &[Rc<RObject>],
    state: &DrawState,
    x: f32,
    y: f32,
    flip_x: bool,
    flip_y: bool,
    scale: f32,
    alpha: f32,
) {
    let alpha = alpha.clamp(0.0, 1.0);
    if data.is_empty() || scale <= 0.0 || alpha <= 0.0 {
        return;
    }
    let size = 16;
    for py in 0..size {
        let src_y = if flip_y { size - 1 - py } else { py };
        let mut px = 0;
        while px < size {
            let src_x = if flip_x { size - 1 - px } else { px };
            let idx = src_y * size + src_x;
            if idx >= data.len() {
                px += 1;
                continue;
            }
            let col_val = match &data[idx].value {
                RValue::Integer(c) if (0..=15).contains(c) => Some(*c as i32),
                _ => None,
            };

            let Some(col) = col_val else {
                px += 1;
                continue;
            };

            // 透過色判定 (palt)
            if (state.palt_mask & (1 << col)) != 0 {
                px += 1;
                continue;
            }

            // 水平方向に同じ色が連続しているかスキャン（スパン結合）
            let start_px = px;
            px += 1;
            while px < size {
                let next_src_x = if flip_x { size - 1 - px } else { px };
                let next_idx = src_y * size + next_src_x;
                if next_idx >= data.len() {
                    break;
                }
                let next_col = match &data[next_idx].value {
                    RValue::Integer(c) if (0..=15).contains(c) => Some(*c as i32),
                    _ => None,
                };
                if next_col != Some(col) {
                    break;
                }
                px += 1;
            }
            let span_len = (px - start_px) as f32;
            let draw_x = x + start_px as f32 * scale;
            let draw_y = y + py as f32 * scale;
            let draw_w = span_len * scale;
            let draw_h = scale;

            let final_color = state.map_color_with_alpha(col, alpha);
            draw_rectangle(draw_x, draw_y, draw_w, draw_h, final_color);
        }
    }
}

/// 整数ピクセル座標系での矩形スパン (`w >= 1, h >= 1`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelSpan {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl PixelSpan {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn pixel_count(&self) -> usize {
        if self.w > 0 && self.h > 0 {
            (self.w as usize) * (self.h as usize)
        } else {
            0
        }
    }
}

/// 画面座標系のクリッピング矩形 `(x, y, w, h)` を仮想画面 `(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT)` と交差させる
pub fn intersect_screen_clip(x: i32, y: i32, w: i32, h: i32) -> PixelSpan {
    intersect_screen_clip_ex(x, y, w, h, SCREEN_WIDTH as i32, SCREEN_HEIGHT as i32)
}

pub fn intersect_screen_clip_ex(x: i32, y: i32, w: i32, h: i32, sw: i32, sh: i32) -> PixelSpan {
    if w <= 0 || h <= 0 {
        return PixelSpan::new(0, 0, 0, 0);
    }
    let x0 = x.clamp(0, sw);
    let y0 = y.clamp(0, sh);
    let x1 = x.saturating_add(w).clamp(0, sw);
    let y1 = y.saturating_add(h).clamp(0, sh);
    PixelSpan::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
}

/// ブレンドモード
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlendMode {
    #[default]
    Normal,
    Add,
    Mul,
    Erase,
}

/// 描画ステート（カメラオフセット、画面クリッピング領域、カラーパレット置換・透過設定、ブレンドモード）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawState {
    pub cam_x: f32,
    pub cam_y: f32,
    pub clip: Option<PixelSpan>,
    pub pal_map: [u8; 16],
    pub palt_mask: u16,
    pub screen_w: i32,
    pub screen_h: i32,
    pub active_pal_bank: i32,
    pub palette_rgba: PaletteRgba,
    pub blend: BlendMode,
}

impl Default for DrawState {
    fn default() -> Self {
        Self {
            cam_x: 0.0,
            cam_y: 0.0,
            clip: None,
            pal_map: DEFAULT_PAL_MAP,
            palt_mask: 0,
            screen_w: SCREEN_WIDTH as i32,
            screen_h: SCREEN_HEIGHT as i32,
            active_pal_bank: 0,
            palette_rgba: PALETTE_RGBA,
            blend: BlendMode::Normal,
        }
    }
}

impl DrawState {
    pub fn set_camera(&mut self, x: f32, y: f32) {
        self.cam_x = x;
        self.cam_y = y;
    }

    pub fn reset_camera(&mut self) {
        self.cam_x = 0.0;
        self.cam_y = 0.0;
    }

    pub fn set_clip(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.clip = Some(intersect_screen_clip_ex(x, y, w, h, self.screen_w, self.screen_h));
    }

    pub fn reset_clip(&mut self) {
        self.clip = None;
    }

    pub fn is_clip_empty(&self) -> bool {
        matches!(self.clip, Some(c) if c.w <= 0 || c.h <= 0)
    }

    pub fn set_pal(&mut self, c0: i32, c1: i32) {
        let src = (c0.rem_euclid(16)) as usize;
        let dst = (c1.rem_euclid(16)) as u8;
        self.pal_map[src] = dst;
    }

    pub fn reset_pal(&mut self) {
        self.pal_map = DEFAULT_PAL_MAP;
    }

    pub fn set_palt(&mut self, col: i32, transparent: bool) {
        let idx = (col.rem_euclid(16)) as u16;
        if transparent {
            self.palt_mask |= 1 << idx;
        } else {
            self.palt_mask &= !(1 << idx);
        }
    }

    pub fn reset_palt(&mut self) {
        self.palt_mask = 0;
    }

    pub fn set_blend(&mut self, mode: BlendMode) {
        self.blend = mode;
    }

    pub fn reset_blend(&mut self) {
        self.blend = BlendMode::Normal;
    }

    pub fn is_default_palette(&self) -> bool {
        self.pal_map == DEFAULT_PAL_MAP && self.palt_mask == 0 && self.palette_rgba == PALETTE_RGBA
    }

    pub fn map_color_index(&self, col: i32) -> usize {
        let src = (col.rem_euclid(16)) as usize;
        (self.pal_map[src] & 0x0F) as usize
    }

    pub fn map_color(&self, col: i32) -> Color {
        let rgba = self.palette_rgba[self.map_color_index(col)];
        Color::from_rgba(rgba[0], rgba[1], rgba[2], rgba[3])
    }

    pub fn map_color_with_alpha(&self, col: i32, alpha: f32) -> Color {
        let mut c = self.map_color(col);
        c.a *= alpha.clamp(0.0, 1.0);
        c
    }

    /// ワールド座標系のスパン群にカメラオフセット `(-cam_x, -cam_y)` とクリッピング矩形 `clip` を適用する
    pub fn transform_and_clip_spans(&self, spans: &[PixelSpan]) -> Vec<PixelSpan> {
        if self.is_clip_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(spans.len());
        for s in spans {
            if s.w <= 0 || s.h <= 0 {
                continue;
            }
            let sx = s.x.saturating_sub(self.cam_x.round() as i32);
            let sy = s.y.saturating_sub(self.cam_y.round() as i32);
            if let Some(clip) = self.clip {
                let x0 = sx.max(clip.x);
                let y0 = sy.max(clip.y);
                let x1 = sx.saturating_add(s.w).min(clip.x + clip.w);
                let y1 = sy.saturating_add(s.h).min(clip.y + clip.h);
                if x1 > x0 && y1 > y0 {
                    out.push(PixelSpan::new(x0, y0, x1 - x0, y1 - y0));
                }
            } else {
                out.push(PixelSpan::new(sx, sy, s.w, s.h));
            }
        }
        out
    }
}

pub(crate) fn apply_gl_scissor(clip: Option<PixelSpan>) {
    let gl_clip = clip.map(|c| (c.x, c.y, c.w.max(0), c.h.max(0)));
    unsafe {
        get_internal_gl().quad_gl.scissor(gl_clip);
    }
}

struct BlendMaterials {
    normal: Material,
    add: Material,
    mul: Material,
    erase: Material,
}

const BLEND_VERTEX_SHADER: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
varying lowp vec2 uv;
varying lowp vec4 color;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    color = color0 / 255.0;
    uv = texcoord;
}
"#;

const BLEND_ADD_FRAGMENT_SHADER: &str = r#"#version 100
varying lowp vec2 uv;
varying lowp vec4 color;
uniform sampler2D Texture;
void main() {
    gl_FragColor = color * texture2D(Texture, uv);
}
"#;

const BLEND_MUL_FRAGMENT_SHADER: &str = r#"#version 100
varying lowp vec2 uv;
varying lowp vec4 color;
uniform sampler2D Texture;
void main() {
    lowp vec4 texel = color * texture2D(Texture, uv);
    gl_FragColor = vec4(mix(vec3(1.0), texel.rgb, texel.a), texel.a);
}
"#;

thread_local! {
    static BLEND_MATERIALS: RefCell<Option<BlendMaterials>> = const { RefCell::new(None) };
}

fn ensure_blend_materials() {
    BLEND_MATERIALS.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_some() {
            return;
        }
        let alpha_keep = Some(BlendState::new(
            Equation::Add,
            BlendFactor::Zero,
            BlendFactor::One,
        ));
        let normal = load_material(
            ShaderSource::Glsl {
                vertex: BLEND_VERTEX_SHADER,
                fragment: BLEND_ADD_FRAGMENT_SHADER,
            },
            MaterialParams {
                pipeline_params: PipelineParams {
                    color_blend: Some(BlendState::new(
                        Equation::Add,
                        BlendFactor::Value(BlendValue::SourceAlpha),
                        BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                    )),
                    // Porter-Duff source-over: out_A = src_A + dst_A * (1 - src_A)
                    // 不透明画面(dst_A=1)でのアルファ低下や、透明サーフェス(dst_A=0)での src_A^2 減衰を防ぐ
                    alpha_blend: Some(BlendState::new(
                        Equation::Add,
                        BlendFactor::One,
                        BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                    )),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .expect("failed to load normal blend material");

        let add = load_material(
            ShaderSource::Glsl {
                vertex: BLEND_VERTEX_SHADER,
                fragment: BLEND_ADD_FRAGMENT_SHADER,
            },
            MaterialParams {
                pipeline_params: PipelineParams {
                    color_blend: Some(BlendState::new(
                        Equation::Add,
                        BlendFactor::Value(BlendValue::SourceAlpha),
                        BlendFactor::One,
                    )),
                    alpha_blend: alpha_keep,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .expect("failed to load add blend material");

        let mul = load_material(
            ShaderSource::Glsl {
                vertex: BLEND_VERTEX_SHADER,
                fragment: BLEND_MUL_FRAGMENT_SHADER,
            },
            MaterialParams {
                pipeline_params: PipelineParams {
                    color_blend: Some(BlendState::new(
                        Equation::Add,
                        BlendFactor::Value(BlendValue::DestinationColor),
                        BlendFactor::Zero,
                    )),
                    alpha_blend: alpha_keep,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .expect("failed to load mul blend material");

        let erase = load_material(
            ShaderSource::Glsl {
                vertex: BLEND_VERTEX_SHADER,
                fragment: BLEND_ADD_FRAGMENT_SHADER,
            },
            MaterialParams {
                pipeline_params: PipelineParams {
                    // RGB はそのまま保持し、アルファのみ (1 - src_A) で削る（straight alpha 合成時の二重暗化・色ズレ防止）
                    color_blend: Some(BlendState::new(
                        Equation::Add,
                        BlendFactor::Zero,
                        BlendFactor::One,
                    )),
                    alpha_blend: Some(BlendState::new(
                        Equation::Add,
                        BlendFactor::Zero,
                        BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                    )),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .expect("failed to load erase blend material");

        *slot = Some(BlendMaterials {
            normal,
            add,
            mul,
            erase,
        });
    });
}

pub(crate) fn apply_gl_blend(mode: BlendMode) {
    ensure_blend_materials();
    BLEND_MATERIALS.with(|cell| {
        if let Some(ref mats) = *cell.borrow() {
            match mode {
                BlendMode::Normal => gl_use_material(&mats.normal),
                BlendMode::Add => gl_use_material(&mats.add),
                BlendMode::Mul => gl_use_material(&mats.mul),
                BlendMode::Erase => gl_use_material(&mats.erase),
            }
        }
    });
}

fn parse_blend_mode(obj: &Rc<RObject>) -> BlendMode {
    match &obj.value {
        RValue::Symbol(sym) => match sym.name.trim_start_matches(':') {
            "add" => BlendMode::Add,
            "mul" | "multiply" => BlendMode::Mul,
            "erase" => BlendMode::Erase,
            _ => BlendMode::Normal,
        },
        RValue::String(_, _) => match String::try_from(obj.as_ref())
            .unwrap_or_default()
            .trim_start_matches(':')
        {
            "add" => BlendMode::Add,
            "mul" | "multiply" => BlendMode::Mul,
            "erase" => BlendMode::Erase,
            _ => BlendMode::Normal,
        },
        RValue::Integer(n) => match *n {
            1 => BlendMode::Add,
            2 => BlendMode::Mul,
            3 => BlendMode::Erase,
            _ => BlendMode::Normal,
        },
        _ => BlendMode::Normal,
    }
}

fn draw_spans(spans: &[PixelSpan], color: Color) {
    for span in spans {
        draw_rectangle(
            span.x as f32,
            span.y as f32,
            span.w as f32,
            span.h as f32,
            color,
        );
    }
}

fn trace_line_points(x0: i32, y0: i32, x1: i32, y1: i32, mut f: impl FnMut(i32, i32)) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut x = x0;
    let mut y = y0;

    loop {
        f(x, y);
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

fn points_to_horizontal_spans(mut points: Vec<(i32, i32)>) -> Vec<PixelSpan> {
    if points.is_empty() {
        return Vec::new();
    }
    points.sort_unstable_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    points.dedup();

    let mut spans: Vec<PixelSpan> = Vec::new();
    for (px, py) in points {
        if let Some(last) = spans.last_mut()
            && last.y == py
            && px == last.x + last.w
        {
            last.w += 1;
        } else {
            spans.push(PixelSpan::new(px, py, 1, 1));
        }
    }
    spans
}

/// ブレゼンハムのアルゴリズムによる 1px 直線ラスタライズ `(x0, y0)` ..= `(x1, y1)`
pub fn rasterize_line(x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<PixelSpan> {
    if y0 == y1 {
        let min_x = x0.min(x1);
        let w = (x0 - x1).abs() + 1;
        return vec![PixelSpan::new(min_x, y0, w, 1)];
    }
    if x0 == x1 {
        let min_y = y0.min(y1);
        let h = (y0 - y1).abs() + 1;
        return vec![PixelSpan::new(x0, min_y, 1, h)];
    }

    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let prefer_horizontal = dx >= -dy;
    let mut spans: Vec<PixelSpan> = Vec::new();

    trace_line_points(x0, y0, x1, y1, |x, y| {
        if let Some(last) = spans.last_mut() {
            if prefer_horizontal && last.h == 1 && last.y == y {
                if x == last.x + last.w {
                    last.w += 1;
                } else if x + 1 == last.x {
                    last.x = x;
                    last.w += 1;
                } else {
                    spans.push(PixelSpan::new(x, y, 1, 1));
                }
            } else if !prefer_horizontal && last.w == 1 && last.x == x {
                if y == last.y + last.h {
                    last.h += 1;
                } else if y + 1 == last.y {
                    last.y = y;
                    last.h += 1;
                } else {
                    spans.push(PixelSpan::new(x, y, 1, 1));
                }
            } else {
                spans.push(PixelSpan::new(x, y, 1, 1));
            }
        } else {
            spans.push(PixelSpan::new(x, y, 1, 1));
        }
    });

    spans
}

/// 枠線のみの矩形 `(x, y, w, h)` を重複のない最大4本の 1px スパンにラスタライズする
pub fn rasterize_rect(x: i32, y: i32, w: i32, h: i32) -> Vec<PixelSpan> {
    if w <= 0 || h <= 0 {
        return Vec::new();
    }
    if h == 1 {
        return vec![PixelSpan::new(x, y, w, 1)];
    }
    if w == 1 {
        return vec![PixelSpan::new(x, y, 1, h)];
    }
    if h == 2 {
        return vec![PixelSpan::new(x, y, w, 1), PixelSpan::new(x, y + 1, w, 1)];
    }
    vec![
        PixelSpan::new(x, y, w, 1),
        PixelSpan::new(x, y + h - 1, w, 1),
        PixelSpan::new(x, y + 1, 1, h - 2),
        PixelSpan::new(x + w - 1, y + 1, 1, h - 2),
    ]
}

/// 枠線のみの矩形 `(x, y, w, h)` を太さ `width`（内側基準・直角・重複なし）でラスタライズする
pub fn rasterize_rect_with_width(x: i32, y: i32, w: i32, h: i32, width: i32) -> Vec<PixelSpan> {
    if width <= 1 {
        return rasterize_rect(x, y, w, h);
    }
    if w <= 0 || h <= 0 {
        return Vec::new();
    }
    if width.saturating_mul(2) >= w || width.saturating_mul(2) >= h {
        return rasterize_rectfill(x, y, w, h);
    }
    vec![
        PixelSpan::new(x, y, w, width),
        PixelSpan::new(x, y + h - width, w, width),
        PixelSpan::new(x, y + width, width, h - 2 * width),
        PixelSpan::new(x + w - width, y + width, width, h - 2 * width),
    ]
}

/// 塗りつぶし矩形 `(x, y, w, h)` をラスタライズする
pub fn rasterize_rectfill(x: i32, y: i32, w: i32, h: i32) -> Vec<PixelSpan> {
    if w <= 0 || h <= 0 {
        return Vec::new();
    }
    vec![PixelSpan::new(x, y, w, h)]
}

/// ミッドポイント円アルゴリズムによる 1px 円枠 `(cx, cy, r)` のラスタライズ
pub fn rasterize_circ(cx: i32, cy: i32, r: i32) -> Vec<PixelSpan> {
    if r < 0 {
        return Vec::new();
    }
    if r == 0 {
        return vec![PixelSpan::new(cx, cy, 1, 1)];
    }
    let r = r.min(4096);
    let mut x = r;
    let mut y = 0;
    let mut d = 1 - r;
    let mut points = Vec::with_capacity((r as usize) * 8);

    while x >= y {
        points.extend_from_slice(&[
            (cx + x, cy + y),
            (cx - x, cy + y),
            (cx + x, cy - y),
            (cx - x, cy - y),
            (cx + y, cy + x),
            (cx - y, cy + x),
            (cx + y, cy - x),
            (cx - y, cy - x),
        ]);
        y += 1;
        if d < 0 {
            d += 2 * y + 1;
        } else {
            x -= 1;
            d += 2 * (y - x) + 1;
        }
    }

    points_to_horizontal_spans(points)
}

/// ミッドポイント円アルゴリズムによる塗りつぶし円 `(cx, cy, r)` の水平スパンラスタライズ（重複なし）
pub fn rasterize_circfill(cx: i32, cy: i32, r: i32) -> Vec<PixelSpan> {
    if r < 0 {
        return Vec::new();
    }
    if r == 0 {
        return vec![PixelSpan::new(cx, cy, 1, 1)];
    }
    let r = r.min(4096);
    let mut max_dx = vec![0i32; (r as usize) + 1];
    let mut x = r;
    let mut y = 0;
    let mut d = 1 - r;

    while x >= y {
        let yu = y as usize;
        let xu = x as usize;
        if x > max_dx[yu] {
            max_dx[yu] = x;
        }
        if y > max_dx[xu] {
            max_dx[xu] = y;
        }
        y += 1;
        if d < 0 {
            d += 2 * y + 1;
        } else {
            x -= 1;
            d += 2 * (y - x) + 1;
        }
    }

    let mut spans = Vec::with_capacity((2 * r + 1) as usize);
    for dy in -r..=r {
        let half = max_dx[dy.unsigned_abs() as usize];
        spans.push(PixelSpan::new(cx - half, cy + dy, 2 * half + 1, 1));
    }
    spans
}

fn trace_midpoint_ellipse(rx: i32, ry: i32, mut f: impl FnMut(i32, i32)) {
    let rx64 = rx.min(4096) as i64;
    let ry64 = ry.min(4096) as i64;
    let rx2 = rx64 * rx64;
    let ry2 = ry64 * ry64;

    let mut x = 0i64;
    let mut y = ry64;

    // Region 1: 接線の傾きの絶対値 < 1 (ry^2 * x < rx^2 * y)
    let mut d1 = 4 * ry2 + rx2 * (1 - 4 * ry64);
    while ry2 * x < rx2 * y {
        f(x as i32, y as i32);
        x += 1;
        if d1 < 0 {
            d1 += 4 * ry2 * (2 * x + 1);
        } else {
            y -= 1;
            d1 += 4 * ry2 * (2 * x + 1) - 8 * rx2 * y;
        }
    }

    // Region 2: 接線の傾きの絶対値 >= 1 (y >= 0 まで降下)
    let mut d2 = ry2 * (2 * x + 1) * (2 * x + 1) + 4 * rx2 * (y - 1) * (y - 1) - 4 * rx2 * ry2;
    while y >= 0 {
        f(x as i32, y as i32);
        y -= 1;
        if d2 > 0 {
            d2 += 4 * rx2 * (1 - 2 * y);
        } else {
            x += 1;
            d2 += 8 * ry2 * x + 4 * rx2 * (1 - 2 * y);
        }
    }
}

/// ミッドポイント楕円アルゴリズムによる 1px 楕円枠 `(cx, cy, rx, ry)` のラスタライズ
pub fn rasterize_oval(cx: i32, cy: i32, rx: i32, ry: i32) -> Vec<PixelSpan> {
    if rx < 0 || ry < 0 {
        return Vec::new();
    }
    if rx == ry {
        return rasterize_circ(cx, cy, rx);
    }
    let rx = rx.min(4096);
    let ry = ry.min(4096);
    if ry == 0 {
        return vec![PixelSpan::new(cx - rx, cy, 2 * rx + 1, 1)];
    }
    if rx == 0 {
        return vec![PixelSpan::new(cx, cy - ry, 1, 2 * ry + 1)];
    }

    let mut points = Vec::with_capacity(((rx + ry) as usize) * 4);
    trace_midpoint_ellipse(rx, ry, |dx, dy| {
        points.extend_from_slice(&[
            (cx + dx, cy + dy),
            (cx - dx, cy + dy),
            (cx + dx, cy - dy),
            (cx - dx, cy - dy),
        ]);
    });

    points_to_horizontal_spans(points)
}

/// ミッドポイント楕円アルゴリズムによる塗りつぶし楕円 `(cx, cy, rx, ry)` の水平スパンラスタライズ（重複なし）
pub fn rasterize_ovalfill(cx: i32, cy: i32, rx: i32, ry: i32) -> Vec<PixelSpan> {
    if rx < 0 || ry < 0 {
        return Vec::new();
    }
    if rx == ry {
        return rasterize_circfill(cx, cy, rx);
    }
    let rx = rx.min(4096);
    let ry = ry.min(4096);
    if ry == 0 {
        return vec![PixelSpan::new(cx - rx, cy, 2 * rx + 1, 1)];
    }
    if rx == 0 {
        return (cy - ry..=cy + ry)
            .map(|y| PixelSpan::new(cx, y, 1, 1))
            .collect();
    }

    let mut max_dx = vec![0i32; (ry as usize) + 1];
    trace_midpoint_ellipse(rx, ry, |dx, dy| {
        let yu = dy as usize;
        if dx > max_dx[yu] {
            max_dx[yu] = dx;
        }
    });

    let mut spans = Vec::with_capacity((2 * ry + 1) as usize);
    for dy in -ry..=ry {
        let half = max_dx[dy.unsigned_abs() as usize];
        spans.push(PixelSpan::new(cx - half, cy + dy, 2 * half + 1, 1));
    }
    spans
}

/// 三角形枠線 `(x0, y0) - (x1, y1) - (x2, y2)` のラスタライズ
pub fn rasterize_tri(x0: i32, y0: i32, x1: i32, y1: i32, x2: i32, y2: i32) -> Vec<PixelSpan> {
    let mut points = Vec::new();
    trace_line_points(x0, y0, x1, y1, |x, y| points.push((x, y)));
    trace_line_points(x1, y1, x2, y2, |x, y| points.push((x, y)));
    trace_line_points(x2, y2, x0, y0, |x, y| points.push((x, y)));
    points_to_horizontal_spans(points)
}

/// 塗りつぶし三角形 `(x0, y0) - (x1, y1) - (x2, y2)` の水平スパンラスタライズ
pub fn rasterize_trifill(x0: i32, y0: i32, x1: i32, y1: i32, x2: i32, y2: i32) -> Vec<PixelSpan> {
    let min_y = y0.min(y1).min(y2);
    let max_y = y0.max(y1).max(y2);
    let height = (max_y - min_y + 1) as usize;
    let mut row_bounds = vec![(i32::MAX, i32::MIN); height];

    let mut record = |x: i32, y: i32| {
        let idx = (y - min_y) as usize;
        let b = &mut row_bounds[idx];
        if x < b.0 {
            b.0 = x;
        }
        if x > b.1 {
            b.1 = x;
        }
    };

    trace_line_points(x0, y0, x1, y1, &mut record);
    trace_line_points(x1, y1, x2, y2, &mut record);
    trace_line_points(x2, y2, x0, y0, &mut record);

    let mut spans = Vec::with_capacity(height);
    for (i, &(min_x, max_x)) in row_bounds.iter().enumerate() {
        if min_x <= max_x {
            spans.push(PixelSpan::new(min_x, min_y + i as i32, max_x - min_x + 1, 1));
        }
    }
    spans
}

/// `h == 1` の水平スパン群をソート・結合し、重複ピクセルなしの最小スパン列にまとめる
fn merge_horizontal_spans(mut spans: Vec<PixelSpan>) -> Vec<PixelSpan> {
    if spans.is_empty() {
        return spans;
    }
    spans.sort_unstable_by(|a, b| a.y.cmp(&b.y).then_with(|| a.x.cmp(&b.x)));
    let mut merged: Vec<PixelSpan> = Vec::with_capacity(spans.len());
    for s in spans {
        if s.w <= 0 || s.h <= 0 {
            continue;
        }
        if let Some(last) = merged.last_mut()
            && last.y == s.y
            && last.h == s.h
            && s.x <= last.x.saturating_add(last.w)
        {
            let end = last.x.saturating_add(last.w).max(s.x.saturating_add(s.w));
            last.w = end - last.x;
        } else {
            merged.push(s);
        }
    }
    merged
}

/// 太さ `width` の丸端点直線（カプセル形状）を重複なし水平スパンにラスタライズする
pub fn rasterize_thick_line(x0: i32, y0: i32, x1: i32, y1: i32, width: i32) -> Vec<PixelSpan> {
    if width <= 1 {
        return rasterize_line(x0, y0, x1, y1);
    }

    let offset = if width % 2 == 0 { 0.5_f64 } else { 0.0_f64 };
    let r = if width % 2 == 0 {
        (width as f64) * 0.5
    } else {
        (width as f64) * 0.5 - 0.25
    };
    let r2 = r * r;

    let sx0 = x0 as f64 + offset;
    let sy0 = y0 as f64 + offset;
    let sx1 = x1 as f64 + offset;
    let sy1 = y1 as f64 + offset;

    let min_y = (sy0.min(sy1) - r).ceil() as i32;
    let max_y = (sy0.max(sy1) + r).floor() as i32;
    if min_y > max_y {
        return Vec::new();
    }

    let vx = sx1 - sx0;
    let vy = sy1 - sy0;
    let len_sq = vx * vx + vy * vy;
    let band_quad = if len_sq > 0.0 {
        let inv_len = 1.0 / len_sq.sqrt();
        let nx = -vy * inv_len * r;
        let ny = vx * inv_len * r;
        Some([
            (sx0 + nx, sy0 + ny),
            (sx1 + nx, sy1 + ny),
            (sx1 - nx, sy1 - ny),
            (sx0 - nx, sy0 - ny),
        ])
    } else {
        None
    };

    let mut spans = Vec::with_capacity((max_y - min_y + 1) as usize);
    for y in min_y..=max_y {
        let yf = y as f64;
        let mut row_min = i32::MAX;
        let mut row_max = i32::MIN;

        let dy0 = yf - sy0;
        let dy0_2 = dy0 * dy0;
        if dy0_2 <= r2 {
            let dx = (r2 - dy0_2).sqrt();
            let lx = (sx0 - dx).ceil() as i32;
            let rx = (sx0 + dx).floor() as i32;
            if lx <= rx {
                row_min = row_min.min(lx);
                row_max = row_max.max(rx);
            }
        }

        let dy1 = yf - sy1;
        let dy1_2 = dy1 * dy1;
        if dy1_2 <= r2 {
            let dx = (r2 - dy1_2).sqrt();
            let lx = (sx1 - dx).ceil() as i32;
            let rx = (sx1 + dx).floor() as i32;
            if lx <= rx {
                row_min = row_min.min(lx);
                row_max = row_max.max(rx);
            }
        }

        if let Some(q) = &band_quad {
            let mut bx_min = f64::INFINITY;
            let mut bx_max = f64::NEG_INFINITY;
            for i in 0..4 {
                let (ax, ay) = q[i];
                let (bx, by) = q[(i + 1) % 4];
                if ay != by && ((ay <= yf && yf <= by) || (by <= yf && yf <= ay)) {
                    let x = ax + (yf - ay) * (bx - ax) / (by - ay);
                    bx_min = bx_min.min(x);
                    bx_max = bx_max.max(x);
                }
            }
            if bx_min <= bx_max {
                let lx = bx_min.ceil() as i32;
                let rx = bx_max.floor() as i32;
                if lx <= rx {
                    row_min = row_min.min(lx);
                    row_max = row_max.max(rx);
                }
            }
        }

        if row_min <= row_max {
            spans.push(PixelSpan::new(row_min, y, row_max - row_min + 1, 1));
        }
    }
    spans
}

/// 連続線分（`closed = false`: ポリライン、`closed = true`: 多角形枠線）を重複なしでラスタライズする
pub fn rasterize_polyline(points: &[(i32, i32)], width: i32, closed: bool) -> Vec<PixelSpan> {
    if points.is_empty() {
        return Vec::new();
    }
    if points.len() == 1 {
        return if width <= 1 {
            vec![PixelSpan::new(points[0].0, points[0].1, 1, 1)]
        } else {
            rasterize_thick_line(points[0].0, points[0].1, points[0].0, points[0].1, width)
        };
    }

    let edge_count = if closed {
        points.len()
    } else {
        points.len() - 1
    };

    if width <= 1 {
        let mut pts = Vec::new();
        for i in 0..edge_count {
            let (x0, y0) = points[i];
            let (x1, y1) = points[(i + 1) % points.len()];
            trace_line_points(x0, y0, x1, y1, |x, y| pts.push((x, y)));
        }
        return points_to_horizontal_spans(pts);
    }

    let mut all_spans = Vec::new();
    for i in 0..edge_count {
        let (x0, y0) = points[i];
        let (x1, y1) = points[(i + 1) % points.len()];
        all_spans.extend(rasterize_thick_line(x0, y0, x1, y1, width));
    }
    merge_horizontal_spans(all_spans)
}

/// 任意頂点数の塗りつぶし多角形（Even-Odd 規則＋輪郭包含）を重複なし水平スパンにラスタライズする
pub fn rasterize_polyfill(points: &[(i32, i32)]) -> Vec<PixelSpan> {
    if points.len() < 3 {
        return Vec::new();
    }
    let min_y = points.iter().map(|p| p.1).min().unwrap_or(0);
    let max_y = points.iter().map(|p| p.1).max().unwrap_or(-1);
    if min_y > max_y {
        return Vec::new();
    }

    let n = points.len();
    let mut spans = Vec::with_capacity((max_y - min_y + 1) as usize * 2);
    let mut xs: Vec<i32> = Vec::with_capacity(n);

    for y in min_y..=max_y {
        xs.clear();
        for i in 0..n {
            let (x0, y0) = points[i];
            let (x1, y1) = points[(i + 1) % n];
            if (y0 <= y && y < y1) || (y1 <= y && y < y0) {
                let x = x0 as f64 + ((y - y0) as f64) * ((x1 - x0) as f64) / ((y1 - y0) as f64);
                xs.push(x.round() as i32);
            }
        }
        xs.sort_unstable();
        let mut j = 0;
        while j + 1 < xs.len() {
            let lx = xs[j];
            let rx = xs[j + 1];
            if lx <= rx {
                spans.push(PixelSpan::new(lx, y, rx - lx + 1, 1));
            }
            j += 2;
        }
    }

    // 輪郭線を含めることで最下端・水平辺の1px欠けを防止する
    let mut edge_pts = Vec::new();
    for i in 0..n {
        let (x0, y0) = points[i];
        let (x1, y1) = points[(i + 1) % n];
        trace_line_points(x0, y0, x1, y1, |x, y| edge_pts.push((x, y)));
    }
    spans.extend(points_to_horizontal_spans(edge_pts));

    merge_horizontal_spans(spans)
}

/// Ruby 引数から SFX 指定（整数ID / シンボル / インラインスペック文字列）を取り出す
enum SfxArg {
    Id(i32),
    Symbol(String),
    Spec(String),
}

fn arg_sfx(args: &[Rc<RObject>], index: usize) -> Option<SfxArg> {
    let obj = args.get(index)?;
    match &obj.value {
        RValue::Integer(v) => Some(SfxArg::Id(*v as i32)),
        RValue::Float(v) => Some(SfxArg::Id(*v as i32)),
        RValue::Symbol(sym) => Some(SfxArg::Symbol(sym.name.to_string())),
        RValue::String(_, _) => String::try_from(obj.as_ref()).ok().map(SfxArg::Spec),
        _ => None,
    }
}

fn robject_to_key_string(obj: &RObject) -> Result<String, mrubyedge::Error> {
    match &obj.value {
        RValue::String(s, _) => Ok(String::from_utf8_lossy(&s.borrow()).to_string()),
        RValue::Symbol(sym) => Ok(sym.name.to_string()),
        RValue::Integer(n) => Ok(n.to_string()),
        _ => Err(mrubyedge::Error::ArgumentError(
            "save key must be a String or Symbol".to_string(),
        )),
    }
}

fn robject_to_save_value(obj: &RObject, depth: usize) -> Result<save::SaveValue, mrubyedge::Error> {
    if depth > 64 {
        return Err(mrubyedge::Error::ArgumentError(
            "save data nesting too deep (max 64)".to_string(),
        ));
    }
    match &obj.value {
        RValue::Nil => Ok(save::SaveValue::Null),
        RValue::Bool(b) => Ok(save::SaveValue::Bool(*b)),
        RValue::Integer(n) => Ok(save::SaveValue::Int(*n)),
        RValue::Float(f) => {
            if f.is_finite() {
                Ok(save::SaveValue::Float(*f))
            } else {
                Err(mrubyedge::Error::ArgumentError(
                    "cannot save NaN or Infinity float".to_string(),
                ))
            }
        }
        RValue::String(s, _) => Ok(save::SaveValue::String(
            String::from_utf8_lossy(&s.borrow()).to_string(),
        )),
        RValue::Symbol(sym) => Ok(save::SaveValue::String(sym.name.to_string())),
        RValue::Array(arr_cell) => {
            let arr = arr_cell.borrow();
            let mut out = Vec::with_capacity(arr.len());
            for item in arr.iter() {
                out.push(robject_to_save_value(item.as_ref(), depth + 1)?);
            }
            Ok(save::SaveValue::Array(out))
        }
        RValue::Hash(hash_cell) => {
            let hash = hash_cell.borrow();
            let mut map = std::collections::BTreeMap::new();
            for (_hkey, (k, v)) in hash.iter() {
                let key_str = match &k.value {
                    RValue::String(s, _) => String::from_utf8_lossy(&s.borrow()).to_string(),
                    RValue::Symbol(sym) => sym.name.to_string(),
                    RValue::Integer(n) => n.to_string(),
                    RValue::Float(f) => f.to_string(),
                    RValue::Bool(b) => b.to_string(),
                    _ => {
                        return Err(mrubyedge::Error::ArgumentError(
                            "hash key in save data must be String, Symbol, or primitive".to_string(),
                        ))
                    }
                };
                map.insert(key_str, robject_to_save_value(v.as_ref(), depth + 1)?);
            }
            Ok(save::SaveValue::Object(map))
        }
        _ => Err(mrubyedge::Error::ArgumentError(
            "unsupported type for save_set (supported: nil, Bool, Integer, Float, String, Symbol, Array, Hash)"
                .to_string(),
        )),
    }
}

fn save_value_to_robject(val: &save::SaveValue) -> Rc<RObject> {
    match val {
        save::SaveValue::Null => Rc::new(RObject::nil()),
        save::SaveValue::Bool(b) => Rc::new(RObject::boolean(*b)),
        save::SaveValue::Int(n) => Rc::new(RObject::integer(*n)),
        save::SaveValue::Float(f) => Rc::new(RObject::float(*f)),
        save::SaveValue::String(s) => Rc::new(RObject::string(s.clone())),
        save::SaveValue::Array(arr) => {
            let items = arr.iter().map(save_value_to_robject).collect();
            Rc::new(RObject::array(items))
        }
        save::SaveValue::Object(map) => {
            let mut hash = mrubyedge::yamrb::value::RHash::default();
            for (k, v) in map {
                let key_obj = Rc::new(RObject::string(k.clone()));
                let val_obj = save_value_to_robject(v);
                if let Ok(hkey) = key_obj.as_hash_key() {
                    hash.insert(hkey, (key_obj, val_obj));
                }
            }
            Rc::new(RObject::hash(hash))
        }
    }
}

/// `-a key=val` / `--arg key=val`（`=val` 省略の `--arg god` は `"1"` 扱い）をパースする。
pub fn parse_cli_kv_flag(spec: &str) -> Result<(String, String), String> {
    let (raw_key, val) = match spec.split_once('=') {
        Some((k, v)) => (k, v.to_string()),
        None => (spec, "1".to_string()),
    };
    let key = raw_key.trim().trim_start_matches(':');
    if key.is_empty()
        || key.starts_with('-')
        || key
            .chars()
            .any(|c| c.is_whitespace() || c == '/' || c == '\\')
    {
        return Err(format!(
            "Invalid argument `{}` for -a / --arg (expected `key=val` or `key`)",
            spec
        ));
    }
    Ok((key.to_string(), val))
}

/// `<script.rb>` より後ろの位置引数（例: `stage=4`, `god=1`）が `key=val` 形式なら `(key, val)` を返す。
pub fn try_parse_positional_kv(tok: &str) -> Option<(String, String)> {
    let (raw_key, raw_val) = tok.split_once('=')?;
    let key = raw_key.trim_start_matches(':');
    if key.is_empty()
        || key.starts_with('-')
        || key
            .chars()
            .any(|c| c.is_whitespace() || c == '/' || c == '\\')
    {
        return None;
    }
    Some((key.to_string(), raw_val.to_string()))
}

pub fn extract_named_args_from_positional(
    script_args: &[String],
) -> std::collections::BTreeMap<String, String> {
    let mut map = std::collections::BTreeMap::new();
    for arg in script_args {
        if let Some((k, v)) = try_parse_positional_kv(arg) {
            map.insert(k, v);
        }
    }
    map
}

fn parse_strict_ruby_int(s: &str) -> Option<i64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(v) = trimmed.parse::<i64>() {
        return Some(v);
    }
    let bytes = trimmed.as_bytes();
    let start = if bytes[0] == b'+' || bytes[0] == b'-' {
        1
    } else {
        0
    };
    let digits_part = &trimmed[start..];
    if !digits_part.is_empty()
        && !digits_part.starts_with('_')
        && !digits_part.ends_with('_')
        && !digits_part.contains("__")
        && digits_part
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'_')
    {
        let cleaned: String = trimmed.chars().filter(|&c| c != '_').collect();
        return cleaned.parse::<i64>().ok();
    }
    None
}

fn parse_strict_ruby_float(s: &str) -> Option<f64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(v) = trimmed.parse::<f64>()
        && v.is_finite()
    {
        return Some(v);
    }
    if trimmed.contains('_') && !trimmed.starts_with('_') && !trimmed.ends_with('_') {
        let cleaned: String = trimmed.chars().filter(|&c| c != '_').collect();
        if let Ok(v) = cleaned.parse::<f64>()
            && v.is_finite()
        {
            return Some(v);
        }
    }
    None
}

fn convert_arg_value_for_default(raw_val: &str, default_obj: &Rc<RObject>) -> Rc<RObject> {
    match &default_obj.value {
        RValue::Integer(_) => match parse_strict_ruby_int(raw_val) {
            Some(n) => Rc::new(RObject::integer(n)),
            None => default_obj.clone(),
        },
        RValue::Float(_) => match parse_strict_ruby_float(raw_val) {
            Some(f) => Rc::new(RObject::float(f)),
            None => default_obj.clone(),
        },
        RValue::Symbol(_) => {
            let sym_str = raw_val.trim().trim_start_matches(':');
            if sym_str.is_empty() {
                default_obj.clone()
            } else {
                Rc::new(RObject::symbol(mrubyedge::yamrb::value::RSym::new(
                    sym_str.to_string(),
                )))
            }
        }
        RValue::Bool(_) => match raw_val.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Rc::new(RObject::boolean(true)),
            "0" | "false" | "no" | "off" | "" => Rc::new(RObject::boolean(false)),
            _ => default_obj.clone(),
        },
        RValue::String(_, _) | RValue::Nil | _ => Rc::new(RObject::string(raw_val.to_string())),
    }
}

fn register_args_and_env_api(
    vm: &mut VM,
    script_args: &[String],
    named_args: &std::collections::BTreeMap<String, String>,
) {
    // ARGV および $ARGV の登録（後方互換維持）
    let argv_elements: Vec<Rc<RObject>> = script_args
        .iter()
        .map(|s| Rc::new(RObject::string(s.clone())))
        .collect();
    let argv_obj = Rc::new(RObject::array(argv_elements));
    vm.consts.insert("ARGV".to_string(), argv_obj.clone());
    vm.globals.insert("$ARGV".to_string(), argv_obj);

    // ARGS 定数の登録（キーは Symbol、値は String）
    let mut args_hash = mrubyedge::yamrb::value::RHash::default();
    for (k, v) in named_args {
        let sym_obj = Rc::new(RObject::symbol(mrubyedge::yamrb::value::RSym::new(
            k.clone(),
        )));
        let val_obj = Rc::new(RObject::string(v.clone()));
        if let Ok(hkey) = sym_obj.as_hash_key() {
            args_hash.insert(hkey, (sym_obj, val_obj));
        }
    }
    vm.consts
        .insert("ARGS".to_string(), Rc::new(RObject::hash(args_hash)));

    // ENV 定数の登録（キー・値ともに String。wasm32 では空 Hash {}）
    let mut env_hash = mrubyedge::yamrb::value::RHash::default();
    #[cfg(not(target_arch = "wasm32"))]
    {
        for (k_os, v_os) in std::env::vars_os() {
            let k = k_os.to_string_lossy().into_owned();
            let v = v_os.to_string_lossy().into_owned();
            let key_obj = Rc::new(RObject::string(k));
            let val_obj = Rc::new(RObject::string(v));
            if let Ok(hkey) = key_obj.as_hash_key() {
                env_hash.insert(hkey, (key_obj, val_obj));
            }
        }
    }
    vm.consts
        .insert("ENV".to_string(), Rc::new(RObject::hash(env_hash)));

    // arg(key, default = nil) の登録
    let named_rc = Rc::new(named_args.clone());
    let obj_class = vm.object_class.clone();
    mrb_define_cmethod(
        vm,
        obj_class,
        "arg",
        Box::new(move |_vm, args| {
            if args.is_empty() || args.len() > 2 {
                return Err(mrubyedge::Error::ArgumentError(
                    "arg expects 1 or 2 arguments: arg(key, default = nil)".to_string(),
                ));
            }
            let raw_key = match &args[0].value {
                RValue::Symbol(sym) => sym.name.to_string(),
                RValue::String(s, _) => String::from_utf8_lossy(&s.borrow()).to_string(),
                _ => {
                    return Err(mrubyedge::Error::ArgumentError(
                        "arg key must be a Symbol or String".to_string(),
                    ));
                }
            };
            let default_obj = args
                .get(1)
                .cloned()
                .unwrap_or_else(|| Rc::new(RObject::nil()));

            let found = named_rc
                .get(&raw_key)
                .or_else(|| named_rc.get(raw_key.trim_start_matches(':')));

            match found {
                Some(raw_val) => Ok(convert_arg_value_for_default(raw_val, &default_obj)),
                None => Ok(default_obj),
            }
        }),
    );
}

/// 永続セーブデータ API (`save_set`, `save_get`, `save_del`, `save_has?`, `save_keys`, `save_clear`) を登録する
fn register_save_api(vm: &mut VM, save_store: Rc<RefCell<save::SaveStore>>) {
    let obj_class = vm.object_class.clone();

    let store_set = save_store.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "save_set",
        Box::new(move |_vm, args| {
            let key_obj = args.first().ok_or_else(|| {
                mrubyedge::Error::ArgumentError("save_set requires (key, val)".to_string())
            })?;
            let val_obj = args.get(1).ok_or_else(|| {
                mrubyedge::Error::ArgumentError("save_set requires (key, val)".to_string())
            })?;
            let key = robject_to_key_string(key_obj.as_ref())?;
            let val = robject_to_save_value(val_obj.as_ref(), 0)?;
            store_set
                .borrow_mut()
                .set(&key, val)
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(val_obj.clone())
        }),
    );

    let store_get = save_store.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "save_get",
        Box::new(move |_vm, args| {
            let key_obj = args.first().ok_or_else(|| {
                mrubyedge::Error::ArgumentError("save_get requires (key, default = nil)".to_string())
            })?;
            let key = robject_to_key_string(key_obj.as_ref())?;
            let default_obj = args.get(1).cloned().unwrap_or_else(|| Rc::new(RObject::nil()));
            match store_get
                .borrow_mut()
                .get(&key)
                .map_err(mrubyedge::Error::RuntimeError)?
            {
                Some(v) => Ok(save_value_to_robject(&v)),
                None => Ok(default_obj),
            }
        }),
    );

    let store_del = save_store.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "save_del",
        Box::new(move |_vm, args| {
            let key_obj = args.first().ok_or_else(|| {
                mrubyedge::Error::ArgumentError("save_del requires (key)".to_string())
            })?;
            let key = robject_to_key_string(key_obj.as_ref())?;
            let removed = store_del
                .borrow_mut()
                .delete(&key)
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(Rc::new(RObject::boolean(removed)))
        }),
    );

    let store_has = save_store.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "save_has?",
        Box::new(move |_vm, args| {
            let key_obj = args.first().ok_or_else(|| {
                mrubyedge::Error::ArgumentError("save_has? requires (key)".to_string())
            })?;
            let key = robject_to_key_string(key_obj.as_ref())?;
            let exists = store_has
                .borrow_mut()
                .has_key(&key)
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(Rc::new(RObject::boolean(exists)))
        }),
    );

    let store_keys = save_store.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "save_keys",
        Box::new(move |_vm, _args| {
            let keys = store_keys
                .borrow_mut()
                .keys()
                .map_err(mrubyedge::Error::RuntimeError)?;
            let arr = keys.into_iter().map(|k| Rc::new(RObject::string(k))).collect();
            Ok(Rc::new(RObject::array(arr)))
        }),
    );

    let store_clear = save_store;
    mrb_define_cmethod(
        vm,
        obj_class,
        "save_clear",
        Box::new(move |_vm, _args| {
            store_clear
                .borrow_mut()
                .clear()
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(Rc::new(RObject::nil()))
        }),
    );
}

fn arg_waveform(args: &[Rc<RObject>], index: usize) -> sound::Waveform {
    let Some(obj) = args.get(index) else {
        return sound::Waveform::Square;
    };
    match &obj.value {
        RValue::Symbol(sym) => sound::Waveform::from_name(&sym.name).unwrap_or_default(),
        RValue::String(_, _) => String::try_from(obj.as_ref())
            .ok()
            .and_then(|s| sound::Waveform::from_name(&s))
            .unwrap_or_default(),
        RValue::Integer(v) => sound::Waveform::from_name(&v.to_string()).unwrap_or_default(),
        RValue::Float(v) => sound::Waveform::from_name(&(*v as i32).to_string()).unwrap_or_default(),
        _ => sound::Waveform::Square,
    }
}

/// サウンド API (`sfx`, `tone`, `stop_sfx`, `music`, `stop_music`, `master_vol`, `sfx_vol`, `music_vol`) を登録する
fn register_sound_api(vm: &mut VM, sound_bank: Rc<RefCell<sound::SoundBank>>) {
    let obj_class = vm.object_class.clone();

    // sfx(id_or_spec, channel = -1, volume = 1.0, pitch = 1.0):
    //   整数: `@SFX` 定義番号 / シンボル: プリセット (`:jump` 等) / 文字列: インラインMML (`"square c3 e3 g3"`)
    //   id が -1 の場合は該当チャンネル（-1なら全チャンネル）を停止
    let bank_for_sfx = sound_bank.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "sfx",
        Box::new(move |_vm, args| {
            let channel = arg_i32(args, 1, -1);
            let volume = arg_f32(args, 2, 1.0);
            let pitch = arg_f32(args, 3, 1.0);
            let mut bank = bank_for_sfx.borrow_mut();
            match arg_sfx(args, 0) {
                Some(SfxArg::Id(id)) => bank.queue_play_sfx_id(id, channel, volume, pitch),
                Some(SfxArg::Symbol(sym)) => {
                    bank.queue_play_sfx_symbol(&sym, channel, volume, pitch);
                }
                Some(SfxArg::Spec(spec)) => {
                    let trimmed = spec.trim();
                    // `":name"` のように単一の `:name` 文字列が渡された場合もユーザー定義優先で解決
                    if let Some(rest) = trimmed.strip_prefix(':')
                        && !rest.is_empty()
                        && !rest.chars().any(char::is_whitespace)
                    {
                        bank.queue_play_sfx_symbol(rest, channel, volume, pitch);
                    } else {
                        bank.queue_play_sfx_inline(&spec, channel, volume, pitch);
                    }
                }
                None => {}
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // tone(freq, dur = 0.1, wave = :square, vol = 0.5, slide = 0.0):
    //   周波数と長さを直接指定して単音を鳴らす
    let bank_for_tone = sound_bank.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "tone",
        Box::new(move |_vm, args| {
            let freq = arg_f32(args, 0, 440.0);
            let dur = arg_f32(args, 1, 0.1);
            let wave = arg_waveform(args, 2);
            let vol = arg_f32(args, 3, 0.5);
            let slide = arg_f32(args, 4, 0.0);
            bank_for_tone
                .borrow_mut()
                .queue_play_tone(freq, dur, wave, vol, slide);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // stop_sfx(channel = -1): 指定チャンネル（省略時は全チャンネル）の効果音を停止
    let bank_for_stop_sfx = sound_bank.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "stop_sfx",
        Box::new(move |_vm, args| {
            let channel = arg_i32(args, 0, -1);
            bank_for_stop_sfx.borrow_mut().queue_stop_sfx(channel);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // music(id_or_name, loop = true, volume = 1.0): `@MUSIC` 定義の BGM を再生（nil または -1 で停止）
    let bank_for_music = sound_bank.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "music",
        Box::new(move |_vm, args| {
            let key_opt: Option<sound::SoundKey> = match args.first().map(|v| &v.value) {
                None | Some(RValue::Nil) => None,
                Some(RValue::Integer(i)) => {
                    let id = *i as i32;
                    if id < 0 { None } else { Some(sound::SoundKey::Id(id)) }
                }
                Some(RValue::Float(f)) => {
                    let id = *f as i32;
                    if id < 0 { None } else { Some(sound::SoundKey::Id(id)) }
                }
                Some(RValue::Symbol(sym)) => {
                    let norm = sound::SoundKey::normalize_name(&sym.name);
                    if norm.is_empty() { None } else { Some(sound::SoundKey::Name(norm)) }
                }
                Some(RValue::String(_, _)) => {
                    if let Some(obj) = args.first()
                        && let Ok(s) = String::try_from(obj.as_ref())
                    {
                        let norm = sound::SoundKey::normalize_name(&s);
                        if norm.is_empty() { None } else { Some(sound::SoundKey::Name(norm)) }
                    } else {
                        None
                    }
                }
                _ => None,
            };
            match key_opt {
                None => bank_for_music.borrow_mut().queue_stop_music(),
                Some(key) => {
                    let looped = arg_bool(args, 1, true);
                    let volume = arg_f32(args, 2, 1.0);
                    bank_for_music
                        .borrow_mut()
                        .queue_play_music_key(key, looped, volume);
                }
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // stop_music(): BGM を停止
    let bank_for_stop_music = sound_bank.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "stop_music",
        Box::new(move |_vm, _args| {
            bank_for_stop_music.borrow_mut().queue_stop_music();
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // master_vol(v = nil): 全体音量の取得・設定 (0.0..=1.0)
    let bank_for_master_vol = sound_bank.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "master_vol",
        Box::new(move |_vm, args| {
            let mut bank = bank_for_master_vol.borrow_mut();
            let val = match args.first().map(|v| &v.value) {
                None | Some(RValue::Nil) => bank.master_volume,
                _ => {
                    let v = arg_f32(args, 0, bank.master_volume);
                    bank.set_master_volume(v)
                }
            };
            Ok(Rc::new(RObject::float(val as f64)))
        }),
    );

    // sfx_vol(v = nil): SFX カテゴリの音量取得・設定 (0.0..=1.0)
    let bank_for_sfx_vol = sound_bank.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "sfx_vol",
        Box::new(move |_vm, args| {
            let mut bank = bank_for_sfx_vol.borrow_mut();
            let val = match args.first().map(|v| &v.value) {
                None | Some(RValue::Nil) => bank.sfx_volume,
                _ => {
                    let v = arg_f32(args, 0, bank.sfx_volume);
                    bank.set_sfx_volume(v)
                }
            };
            Ok(Rc::new(RObject::float(val as f64)))
        }),
    );

    // music_vol(v = nil): BGM カテゴリの音量取得・設定 (0.0..=1.0)
    let bank_for_music_vol = sound_bank;
    mrb_define_cmethod(
        vm,
        obj_class,
        "music_vol",
        Box::new(move |_vm, args| {
            let mut bank = bank_for_music_vol.borrow_mut();
            let val = match args.first().map(|v| &v.value) {
                None | Some(RValue::Nil) => bank.music_volume,
                _ => {
                    let v = arg_f32(args, 0, bank.music_volume);
                    bank.set_music_volume(v)
                }
            };
            Ok(Rc::new(RObject::float(val as f64)))
        }),
    );
}

/// 指定したリソースパス（または関連ファイル）が外部 PNG を直接参照しているタイプかどうか判定する。
/// 外部 PNG 直接参照タイプのリソースは、スプライトエディタ等で上書き保存できない読み込み専用として扱う。
pub fn check_resource_read_only(path_str: &str) -> bool {
    if path_str.is_empty() {
        return false;
    }
    let p = Path::new(path_str);
    if p.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("png")) == Some(true) {
        return true;
    }

    let check_content = |content: &str| -> bool {
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('#') {
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("@BANK") {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if parts.len() >= 2 && parts[1].to_ascii_lowercase().ends_with(".png") {
                    return true;
                }
            } else if let Some(rest) = trimmed.strip_prefix("@SHEET") {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                for part in parts.iter().skip(1) {
                    if part.to_ascii_lowercase().ends_with(".png") {
                        return true;
                    }
                }
            }
        }
        false
    };

    if let Ok(content) = std::fs::read_to_string(p) {
        if check_content(&content) {
            return true;
        }
    }

    if matches!(p.extension().and_then(|s| s.to_str()), Some("rb" | "map")) {
        let spr_path = p.with_extension("spr");
        if let Ok(content) = std::fs::read_to_string(&spr_path) {
            if check_content(&content) {
                return true;
            }
        }
    }

    false
}

/// mrubyedge 公式の ruby-compat を VM ごとに 1 回だけ登録し、
/// v2.2.0 の Comparable#== が異種型比較（例: 1 <=> nil）で ArgumentError を投げる挙動を補正する。
fn register_mrubyedge_compat(vm: &mut VM) -> Result<(), String> {
    mrubyedge::compat::register(vm)
        .map_err(|e| format!("Failed to register mrubyedge ruby-compat: {:?}", e))?;
    // mrubyedge v2.2.0 の Comparable#== は `<=>` を呼ぶが、core の Object#<=> は
    // 異種型比較（1 <=> nil 等）で ArgumentError を返すため [1, nil].index(nil) 等が失敗する。
    // 異種型で ArgumentError になった場合は false を返すよう補正する。
    let comparable_mod = vm.define_module("Comparable", None);
    mrb_define_module_cmethod(
        vm,
        comparable_mod,
        "==",
        Box::new(|vm, args| {
            let Some(other) = args.first() else {
                return Err(mrubyedge::Error::ArgumentError(
                    "expected an argument".to_string(),
                ));
            };
            let this = vm.getself()?;
            match mrb_funcall(vm, Some(this), "<=>", std::slice::from_ref(other)) {
                Ok(r) => {
                    if r.is_nil() {
                        Ok(Rc::new(RObject::boolean(false)))
                    } else {
                        let ord = i64::try_from(r.as_ref()).unwrap_or(1);
                        Ok(Rc::new(RObject::boolean(ord == 0)))
                    }
                }
                Err(mrubyedge::Error::ArgumentError(_)) => {
                    vm.exception.take();
                    Ok(Rc::new(RObject::boolean(false)))
                }
                Err(e) => Err(e),
            }
        }),
    );
    Ok(())
}

/// Integer の数値組み込みクラス拡張（mrubyedge ruby-compat に未収録の補完のみ）
/// Float#%, Float#modulo, Float#floor/ceil/round, Integer#modulo/round は ruby-compat を使用。
fn register_numeric_extensions(vm: &mut VM) {
    if let Some(int_class) = vm.builtin_class_table.get("Integer").cloned() {
        // Integer#% (Float 右辺および Ruby 互換の floor 剰余に対応)
        mrb_define_cmethod(
            vm,
            int_class.clone(),
            "%",
            Box::new(|vm, args| {
                if args.is_empty() {
                    return Err(mrubyedge::Error::ArgumentError(
                        "wrong number of arguments (given 0, expected 1)".to_string(),
                    ));
                }
                let lhs: i64 = vm.getself()?.as_ref().try_into()?;
                match &args[0].value {
                    RValue::Integer(rhs) => {
                        if *rhs == 0 {
                            return Err(mrubyedge::Error::ZeroDivisionError);
                        }
                        let rem = lhs % *rhs;
                        let res = if (rem > 0 && *rhs < 0) || (rem < 0 && *rhs > 0) {
                            rem + *rhs
                        } else {
                            rem
                        };
                        Ok(Rc::new(RObject::integer(res)))
                    }
                    RValue::Float(rhs) => {
                        if *rhs == 0.0 {
                            return Err(mrubyedge::Error::ZeroDivisionError);
                        }
                        let lhs_f = lhs as f64;
                        let res = lhs_f - *rhs * (lhs_f / *rhs).floor();
                        Ok(Rc::new(RObject::float(res)))
                    }
                    _ => Err(mrubyedge::Error::TypeMismatch),
                }
            }),
        );

        // Integer#floor / ceil（ruby-compat は Integer#round のみ提供）
        mrb_define_cmethod(
            vm,
            int_class.clone(),
            "floor",
            Box::new(|vm, _args| vm.getself()),
        );
        mrb_define_cmethod(
            vm,
            int_class,
            "ceil",
            Box::new(|vm, _args| vm.getself()),
        );
    }
}

/// Array#[] / Array#slice の CRuby 互換拡張（2引数 `arr[start, len]` と Range スライス `arr[a..b]` に対応）
fn mrb_array_aref(vm: &mut VM, args: &[Rc<RObject>]) -> Result<Rc<RObject>, mrubyedge::Error> {
    let self_obj = vm.getself()?;
    let RValue::Array(ref arr_cell) = self_obj.value else {
        return Err(mrubyedge::Error::TypeMismatch);
    };
    let elems = arr_cell.borrow();
    let len = elems.len() as i64;

    match args.len() {
        1 => match &args[0].value {
            RValue::Integer(idx) => {
                let i = if *idx < 0 { len + *idx } else { *idx };
                if i < 0 || i >= len {
                    Ok(Rc::new(RObject::nil()))
                } else {
                    Ok(elems[i as usize].clone())
                }
            }
            RValue::Float(f) => {
                let idx = *f as i64;
                let i = if idx < 0 { len + idx } else { idx };
                if i < 0 || i >= len {
                    Ok(Rc::new(RObject::nil()))
                } else {
                    Ok(elems[i as usize].clone())
                }
            }
            RValue::Range(start, end, exclusive) => {
                let mut s = match &start.value {
                    RValue::Integer(n) => *n,
                    RValue::Float(f) => *f as i64,
                    RValue::Nil => 0,
                    _ => return Err(mrubyedge::Error::TypeMismatch),
                };
                if s < 0 {
                    s += len;
                }
                if s < 0 || s > len {
                    return Ok(Rc::new(RObject::nil()));
                }
                let e_exclusive = match &end.value {
                    RValue::Integer(n) => {
                        let mut e = *n;
                        if e < 0 {
                            e += len;
                        }
                        if *exclusive { e } else { e + 1 }
                    }
                    RValue::Float(f) => {
                        let mut e = *f as i64;
                        if e < 0 {
                            e += len;
                        }
                        if *exclusive { e } else { e + 1 }
                    }
                    RValue::Nil => len,
                    _ => return Err(mrubyedge::Error::TypeMismatch),
                };
                if e_exclusive <= s {
                    return Ok(Rc::new(RObject::array(Vec::new())));
                }
                let s_u = s as usize;
                let e_u = e_exclusive.min(len) as usize;
                Ok(Rc::new(RObject::array(elems[s_u..e_u].to_vec())))
            }
            _ => Err(mrubyedge::Error::TypeMismatch),
        },
        2 => {
            let start = match &args[0].value {
                RValue::Integer(n) => *n,
                RValue::Float(f) => *f as i64,
                _ => return Err(mrubyedge::Error::TypeMismatch),
            };
            let count = match &args[1].value {
                RValue::Integer(n) => *n,
                RValue::Float(f) => *f as i64,
                _ => return Err(mrubyedge::Error::TypeMismatch),
            };
            let mut s = start;
            if s < 0 {
                s += len;
            }
            if s < 0 || s > len || count < 0 {
                return Ok(Rc::new(RObject::nil()));
            }
            let s_u = s as usize;
            let e_u = s_u.saturating_add(count as usize).min(elems.len());
            Ok(Rc::new(RObject::array(elems[s_u..e_u].to_vec())))
        }
        n => Err(mrubyedge::Error::ArgumentError(format!(
            "wrong number of arguments (given {}, expected 1..2)",
            n
        ))),
    }
}

fn register_array_extensions(vm: &mut VM) {
    if let Some(arr_class) = vm.builtin_class_table.get("Array").cloned() {
        mrb_define_cmethod(vm, arr_class.clone(), "[]", Box::new(mrb_array_aref));
        mrb_define_cmethod(vm, arr_class, "slice", Box::new(mrb_array_aref));
    }
}

/// ruby-compat が提供する Math モジュール関数をトップレベル（Object）および include Math でも呼べるよう委譲登録する
fn register_math_toplevel_aliases(vm: &mut VM) {
    let Some(math_obj) = vm.consts.get("Math").cloned() else {
        return;
    };
    let math_mod = vm.define_module("Math", None);
    let obj_class = vm.object_class.clone();

    for &name in &[
        "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "sqrt", "cbrt", "exp", "log",
        "log2", "log10", "hypot",
    ] {
        let math_for_mod = math_obj.clone();
        mrb_define_module_cmethod(
            vm,
            math_mod.clone(),
            name,
            Box::new(move |vm, args| mrb_funcall(vm, Some(math_for_mod.clone()), name, args)),
        );
        let math_for_obj = math_obj.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            name,
            Box::new(move |vm, args| mrb_funcall(vm, Some(math_for_obj.clone()), name, args)),
        );
    }
}

#[derive(Debug, Clone)]
struct EngineRng {
    state: u64,
}

impl EngineRng {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        // SplitMix64: fast, deterministic, thread-local PRNG
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        (bits as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    fn gen_range_i64(&mut self, low: i64, high: i64) -> i64 {
        debug_assert!(low < high);
        let span = (high as i128 - low as i128) as u64;
        let zone = u64::MAX - (u64::MAX % span);
        loop {
            let r = self.next_u64();
            if r < zone {
                return (low as i128 + (r % span) as i128) as i64;
            }
        }
    }

    fn gen_range_f64(&mut self, low: f64, high: f64) -> f64 {
        low + self.next_f64() * (high - low)
    }
}

fn default_engine_rng_seed() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x1234_5678_9abc_def0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        (macroquad::miniquad::date::now() * 1000.0) as u64
    }
}

thread_local! {
    static ENGINE_RNG: RefCell<EngineRng> = RefCell::new(EngineRng::new(default_engine_rng_seed()));
}

fn engine_srand(seed: u64) {
    ENGINE_RNG.with(|rng| {
        *rng.borrow_mut() = EngineRng::new(seed);
    });
}

fn engine_rand_f64() -> f64 {
    ENGINE_RNG.with(|rng| rng.borrow_mut().next_f64())
}

fn engine_rand_range_i64(low: i64, high: i64) -> i64 {
    ENGINE_RNG.with(|rng| rng.borrow_mut().gen_range_i64(low, high))
}

fn engine_rand_range_f64(low: f64, high: f64) -> f64 {
    ENGINE_RNG.with(|rng| rng.borrow_mut().gen_range_f64(low, high))
}

/// rand(max), rand(Range), rand() の拡張（Range対応・スレッドローカル決定論PRNG）
fn mrb_engine_rand(_vm: &mut VM, args: &[Rc<RObject>]) -> Result<Rc<RObject>, mrubyedge::Error> {
    if args.is_empty() {
        let val = engine_rand_f64();
        return Ok(Rc::new(RObject::float(val)));
    }
    match &args[0].value {
        RValue::Integer(max) => {
            if *max <= 0 {
                return Err(mrubyedge::Error::ArgumentError("max must be positive".to_string()));
            }
            let val = engine_rand_range_i64(0, *max);
            Ok(Rc::new(RObject::integer(val)))
        }
        RValue::Float(max) => {
            if *max <= 0.0 {
                return Err(mrubyedge::Error::ArgumentError("max must be positive".to_string()));
            }
            let val = engine_rand_range_f64(0.0, *max);
            Ok(Rc::new(RObject::float(val)))
        }
        RValue::Range(start, end, exclusive) => {
            match (&start.value, &end.value) {
                (RValue::Integer(beg), RValue::Integer(last)) => {
                    let end_exclusive = if *exclusive { *last } else { *last + 1 };
                    if end_exclusive <= *beg {
                        return Err(mrubyedge::Error::ArgumentError("invalid range".to_string()));
                    }
                    let val = engine_rand_range_i64(*beg, end_exclusive);
                    Ok(Rc::new(RObject::integer(val)))
                }
                _ => {
                    let beg_f = match &start.value {
                        RValue::Float(f) => *f,
                        RValue::Integer(i) => *i as f64,
                        _ => return Err(mrubyedge::Error::ArgumentError("invalid range".to_string())),
                    };
                    let last_f = match &end.value {
                        RValue::Float(f) => *f,
                        RValue::Integer(i) => *i as f64,
                        _ => return Err(mrubyedge::Error::ArgumentError("invalid range".to_string())),
                    };
                    if last_f <= beg_f {
                        return Err(mrubyedge::Error::ArgumentError("invalid range".to_string()));
                    }
                    let val = engine_rand_range_f64(beg_f, last_f);
                    Ok(Rc::new(RObject::float(val)))
                }
            }
        }
        _ => Err(mrubyedge::Error::ArgumentError("argument must be a number or range".to_string())),
    }
}

fn mrb_engine_srand(_vm: &mut VM, args: &[Rc<RObject>]) -> Result<Rc<RObject>, mrubyedge::Error> {
    let seed: u64 = match args.first() {
        None => default_engine_rng_seed(),
        Some(v) => match &v.value {
            RValue::Nil => default_engine_rng_seed(),
            RValue::Integer(n) => *n as u64,
            RValue::Float(f) => *f as u64,
            _ => {
                return Err(mrubyedge::Error::ArgumentError(
                    "srand seed must be an Integer or nil".to_string(),
                ));
            }
        },
    };
    engine_srand(seed);
    Ok(Rc::new(RObject::nil()))
}

fn register_rand_extension(vm: &mut VM) {
    let obj_class = vm.object_class.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "rand",
        Box::new(mrb_engine_rand),
    );
    mrb_define_cmethod(
        vm,
        obj_class,
        "srand",
        Box::new(mrb_engine_srand),
    );

    if let Some(random_obj) = vm.consts.get("Random").cloned() {
        mrb_define_singleton_cmethod(
            vm,
            random_obj.clone(),
            "rand",
            Box::new(mrb_engine_rand),
        );
        mrb_define_singleton_cmethod(
            vm,
            random_obj,
            "srand",
            Box::new(mrb_engine_srand),
        );
    }
}

fn extract_var_name_arg(args: &[Rc<RObject>]) -> Result<String, mrubyedge::Error> {
    let arg = args.first().ok_or_else(|| {
        mrubyedge::Error::ArgumentError("variable name required".to_string())
    })?;
    match &arg.value {
        RValue::Symbol(s) => Ok(s.name.to_string()),
        RValue::String(s, _) => Ok(String::from_utf8_lossy(&s.borrow()).to_string()),
        _ => Err(mrubyedge::Error::ArgumentError(
            "variable name must be a Symbol or String".to_string(),
        )),
    }
}

fn mrb_kernel_global_variables(
    vm: &mut VM,
    _args: &[Rc<RObject>],
) -> Result<Rc<RObject>, mrubyedge::Error> {
    let mut names: Vec<String> = vm
        .globals
        .keys()
        .map(|k| {
            if k.starts_with('$') {
                k.clone()
            } else {
                format!("${}", k)
            }
        })
        .collect();
    names.sort();
    names.dedup();
    let arr: Vec<Rc<RObject>> = names
        .into_iter()
        .map(|n| Rc::new(RObject::symbol(mrubyedge::yamrb::value::RSym::new(n))))
        .collect();
    Ok(Rc::new(RObject::array(arr)))
}

fn mrb_kernel_global_variable_get(
    vm: &mut VM,
    args: &[Rc<RObject>],
) -> Result<Rc<RObject>, mrubyedge::Error> {
    let raw = extract_var_name_arg(args)?;
    let with_dollar = if raw.starts_with('$') {
        raw.clone()
    } else {
        format!("${}", raw)
    };
    let without_dollar = raw.trim_start_matches('$');
    if let Some(val) = vm
        .globals
        .get(&with_dollar)
        .or_else(|| vm.globals.get(without_dollar))
    {
        Ok(val.clone())
    } else {
        Ok(Rc::new(RObject::nil()))
    }
}

/// リフレクション拡張（instance_variables / instance_variable_get は ruby-compat を使用）
fn register_reflection_extensions(vm: &mut VM) {
    let obj_class = vm.object_class.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "global_variables",
        Box::new(mrb_kernel_global_variables),
    );
    mrb_define_cmethod(
        vm,
        obj_class,
        "global_variable_get",
        Box::new(mrb_kernel_global_variable_get),
    );
}

#[derive(Clone)]
pub struct NextSceneRequest {
    pub scene: Rc<RObject>,
    pub reset_state: bool,
}

fn parse_reset_state_arg(vm: &VM, args: &[Rc<RObject>], index: usize) -> bool {
    // 1. vm.get_kwargs() / vm.kargs (キーワード引数: reset_state: true / false) をチェック
    if let Some(kwargs) = vm.get_kwargs() {
        if let Some(val) = kwargs.get("reset_state") {
            return match &val.value {
                RValue::Bool(b) => *b,
                RValue::Nil => false,
                _ => true,
            };
        }
    }
    if let Some(ref kargs) = *vm.kargs.borrow() {
        for (sym, val) in kargs.iter() {
            if sym.name.as_ref() == "reset_state" {
                return match &val.value {
                    RValue::Bool(b) => *b,
                    RValue::Nil => false,
                    _ => true,
                };
            }
        }
    }

    // 2. 位置引数 (args[index]) をチェック
    let arg = match args.get(index) {
        Some(a) => a,
        None => return true,
    };
    match &arg.value {
        RValue::Bool(b) => *b,
        RValue::Nil => false,
        RValue::Hash(hash_cell) => {
            let hash = hash_cell.borrow();
            for (_k_obj, (k, v)) in hash.iter() {
                let key_str = match &k.value {
                    RValue::Symbol(s) => s.name.to_string(),
                    RValue::String(s, _) => String::from_utf8_lossy(&s.borrow()).to_string(),
                    _ => continue,
                };
                if key_str == "reset_state" {
                    return match &v.value {
                        RValue::Bool(b) => *b,
                        RValue::Nil => false,
                        _ => true,
                    };
                }
            }
            true
        }
        _ => true,
    }
}

fn class_find_method(
    class: &Rc<mrubyedge::yamrb::value::RClass>,
    name: &str,
) -> Option<mrubyedge::yamrb::value::RProc> {
    let mut cur = Some(class.clone());
    while let Some(c) = cur {
        if let Some(proc_rc) = c.module.procs.borrow().get(name) {
            return Some(proc_rc.clone());
        }
        for mixed in c.module.mixed_in_modules.borrow().iter() {
            if let Some(proc_rc) = mixed.procs.borrow().get(name) {
                return Some(proc_rc.clone());
            }
        }
        cur = c.super_class.clone();
    }
    None
}

fn class_has_method(class: &Rc<mrubyedge::yamrb::value::RClass>, name: &str) -> bool {
    class_find_method(class, name).is_some()
}

fn proc_accepts_one_arg(proc_obj: &mrubyedge::yamrb::value::RProc) -> bool {
    let Some(ref irep) = proc_obj.irep else {
        return false;
    };
    for op in &irep.code {
        if matches!(op.code, mrubyedge::rite::insn::OpCode::ENTER)
            && let Ok(a) = op.operand.as_w()
        {
            let required = ((a >> 18) & 0x1f) as usize;
            let optional = ((a >> 13) & 0x1f) as usize;
            let rest = ((a >> 12) & 0x1) as usize;
            let post = ((a >> 7) & 0x1f) as usize;
            return required + post <= 1 && (rest > 0 || required + optional + post >= 1);
        }
    }
    false
}

fn object_has_method(obj: &Rc<RObject>, name: &str) -> bool {
    if let Some(ref sc) = *obj.singleton_class.borrow() {
        if class_has_method(sc, name) {
            return true;
        }
    }
    match &obj.value {
        RValue::Instance(inst) => class_has_method(&inst.class, name),
        _ => false,
    }
}

fn rebind_object_to_vm(obj: &Rc<RObject>, vm: &VM) -> Rc<RObject> {
    match &obj.value {
        RValue::Instance(inst) => {
            let class_name = &inst.class.module.sym_id.name;
            let target_class = if let Some(c_obj) = vm.consts.get(class_name.as_ref()) {
                if let RValue::Class(ref c) = c_obj.value {
                    Some(c.clone())
                } else {
                    None
                }
            } else {
                None
            };

            let mut new_obj = (**obj).clone();
            if let Some(new_class) = target_class {
                new_obj.value = RValue::Instance(mrubyedge::yamrb::value::RInstance {
                    class: new_class,
                    ref_count: inst.ref_count,
                });
            }

            let mut new_ivars = mrubyedge::yamrb::value::IvarMap::new();
            let ivars = obj.ivar.borrow();
            for k in ivars.keys() {
                if let Some(v) = ivars.get(k) {
                    new_ivars.insert(k.clone(), rebind_object_to_vm(v, vm));
                }
            }
            *new_obj.ivar.borrow_mut() = new_ivars;

            Rc::new(new_obj)
        }
        RValue::Array(arr) => {
            let new_items = arr
                .borrow()
                .iter()
                .map(|item| rebind_object_to_vm(item, vm))
                .collect();
            let mut new_obj = (**obj).clone();
            new_obj.value = RValue::Array(RefCell::new(new_items));
            Rc::new(new_obj)
        }
        RValue::Hash(hash_map) => {
            let mut new_map = mrubyedge::yamrb::value::RHashMap::default();
            for (k, (rk, rv)) in hash_map.borrow().iter() {
                new_map.insert(
                    k.clone(),
                    (rebind_object_to_vm(rk, vm), rebind_object_to_vm(rv, vm)),
                );
            }
            let mut new_obj = (**obj).clone();
            new_obj.value = RValue::Hash(RefCell::new(new_map));
            Rc::new(new_obj)
        }
        _ => obj.clone(),
    }
}

fn compile_tail_from_rb_file(p: &Path) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        cli::compile_ruby_script_file(p)
            .map(|(_, t, _)| t)
            .unwrap_or_default()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = p;
        String::new()
    }
}

fn emit_spans(
    surfaces: &Rc<RefCell<surface::SurfaceStore>>,
    spans: &[PixelSpan],
    state: &DrawState,
    col: i32,
    alpha: f32,
    headless: bool,
) {
    if alpha <= 0.0 || spans.is_empty() {
        return;
    }
    let mut store = surfaces.borrow_mut();
    if let Some(pid) = store.active_pixel_surface_id() {
        if state.blend == BlendMode::Erase {
            if alpha >= 0.5 {
                store.blit_spans_to_pixel(pid, spans, None);
            }
        } else {
            let col_idx = state.map_color_index(col) as u8;
            store.blit_spans_to_pixel(pid, spans, Some(col_idx));
        }
        return;
    }
    drop(store);
    if !headless {
        draw_spans(spans, state.map_color_with_alpha(col, alpha));
    }
}

fn emit_cls(
    surfaces: &Rc<RefCell<surface::SurfaceStore>>,
    state: &DrawState,
    col_opt: Option<i32>,
    alpha: f32,
    headless: bool,
) {
    let mut store = surfaces.borrow_mut();
    if let Some(pid) = store.active_pixel_surface_id() {
        if let Some(clip_rect) = state.clip {
            let col_idx = match col_opt {
                Some(c) if alpha > 0.0 => Some(state.map_color_index(c) as u8),
                _ => None,
            };
            store.blit_spans_to_pixel(pid, &[clip_rect], col_idx);
        } else {
            let _ = store.clear_surface(pid, col_opt, alpha, state);
        }
        return;
    }
    drop(store);
    if headless {
        if let Some(c) = col_opt {
            let _ = state.map_color_with_alpha(c, alpha);
        }
        return;
    }
    let color = match col_opt {
        Some(c) if alpha > 0.0 => state.map_color_with_alpha(c, alpha),
        _ => Color::from_rgba(0, 0, 0, 0),
    };
    if let Some(clip_rect) = state.clip {
        if clip_rect.w > 0 && clip_rect.h > 0 {
            if color.a == 0.0 {
                apply_gl_blend(BlendMode::Erase);
                draw_rectangle(
                    clip_rect.x as f32,
                    clip_rect.y as f32,
                    clip_rect.w as f32,
                    clip_rect.h as f32,
                    Color::new(0.0, 0.0, 0.0, 1.0),
                );
                apply_gl_blend(state.blend);
            } else {
                draw_rectangle(
                    clip_rect.x as f32,
                    clip_rect.y as f32,
                    clip_rect.w as f32,
                    clip_rect.h as f32,
                    color,
                );
            }
        }
    } else {
        clear_background(color);
    }
}

fn register_shape_api(
    vm: &mut VM,
    draw_state: Rc<RefCell<DrawState>>,
    surfaces: Rc<RefCell<surface::SurfaceStore>>,
    headless: bool,
) {
    let obj_class = vm.object_class.clone();

    // cls(col = 0, alpha = 1.0): 画面（または現在のクリッピング領域・サーフェス）を指定色でクリア（col = nil で完全透明）
    let state_for_cls = draw_state.clone();
    let surfs_for_cls = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "cls",
        Box::new(move |_vm, args| {
            let col_opt = if args.is_empty() {
                Some(0)
            } else if matches!(args[0].value, RValue::Nil) {
                None
            } else {
                Some(arg_i32(args, 0, 0))
            };
            let alpha = if col_opt.is_some() { arg_alpha(args, 1) } else { 0.0 };
            let state = *state_for_cls.borrow();
            emit_cls(&surfs_for_cls, &state, col_opt, alpha, headless);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // pset(x = 0, y = 0, col = 7, alpha = 1.0): 1ドット描画
    let state_for_pset = draw_state.clone();
    let surfs_for_pset = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "pset",
        Box::new(move |_vm, args| {
            let x = arg_i32(args, 0, 0);
            let y = arg_i32(args, 1, 0);
            let col = arg_i32(args, 2, 7);
            let alpha = arg_alpha(args, 3);
            if alpha <= 0.0 {
                return Ok(Rc::new(RObject::nil()));
            }
            let state = *state_for_pset.borrow();
            let spans = state.transform_and_clip_spans(&[PixelSpan::new(x, y, 1, 1)]);
            emit_spans(&surfs_for_pset, &spans, &state, col, alpha, headless);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // line(x0 = 0, y0 = 0, x1 = 0, y1 = 0, col = 7, width = 1, alpha = 1.0): 直線描画
    let state_for_line = draw_state.clone();
    let surfs_for_line = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "line",
        Box::new(move |_vm, args| {
            let x0 = arg_i32(args, 0, 0);
            let y0 = arg_i32(args, 1, 0);
            let x1 = arg_i32(args, 2, 0);
            let y1 = arg_i32(args, 3, 0);
            let col = arg_i32(args, 4, 7);
            let width = arg_i32(args, 5, 1);
            let alpha = arg_alpha(args, 6);
            if alpha <= 0.0 {
                return Ok(Rc::new(RObject::nil()));
            }
            let raw = rasterize_thick_line(x0, y0, x1, y1, width);
            let state = *state_for_line.borrow();
            let spans = state.transform_and_clip_spans(&raw);
            emit_spans(&surfs_for_line, &spans, &state, col, alpha, headless);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // rect(x = 0, y = 0, w = 16, h = 16, col = 7, width = 1, alpha = 1.0): 枠線のみの矩形
    let state_for_rect = draw_state.clone();
    let surfs_for_rect = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "rect",
        Box::new(move |_vm, args| {
            let x = arg_i32(args, 0, 0);
            let y = arg_i32(args, 1, 0);
            let w = arg_i32(args, 2, 16);
            let h = arg_i32(args, 3, 16);
            let col = arg_i32(args, 4, 7);
            let width = arg_i32(args, 5, 1);
            let alpha = arg_alpha(args, 6);
            if alpha <= 0.0 {
                return Ok(Rc::new(RObject::nil()));
            }
            let raw = rasterize_rect_with_width(x, y, w, h, width);
            let state = *state_for_rect.borrow();
            let spans = state.transform_and_clip_spans(&raw);
            emit_spans(&surfs_for_rect, &spans, &state, col, alpha, headless);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // rectfill(x = 0, y = 0, w = 16, h = 16, col = 7, alpha = 1.0): 塗りつぶし矩形
    let state_for_rectfill = draw_state.clone();
    let surfs_for_rectfill = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "rectfill",
        Box::new(move |_vm, args| {
            let x = arg_i32(args, 0, 0);
            let y = arg_i32(args, 1, 0);
            let w = arg_i32(args, 2, 16);
            let h = arg_i32(args, 3, 16);
            let col = arg_i32(args, 4, 7);
            let alpha = arg_alpha(args, 5);
            if alpha <= 0.0 {
                return Ok(Rc::new(RObject::nil()));
            }
            let raw = rasterize_rectfill(x, y, w, h);
            let state = *state_for_rectfill.borrow();
            let spans = state.transform_and_clip_spans(&raw);
            emit_spans(&surfs_for_rectfill, &spans, &state, col, alpha, headless);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // circ / circle
    for name in ["circ", "circle"] {
        let state_for_circ = draw_state.clone();
        let surfs_for_circ = surfaces.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            name,
            Box::new(move |_vm, args| {
                let x = arg_i32(args, 0, 0);
                let y = arg_i32(args, 1, 0);
                let r = arg_i32(args, 2, 4);
                let col = arg_i32(args, 3, 7);
                let alpha = arg_alpha(args, 4);
                if alpha <= 0.0 {
                    return Ok(Rc::new(RObject::nil()));
                }
                let raw = rasterize_circ(x, y, r);
                let state = *state_for_circ.borrow();
                let spans = state.transform_and_clip_spans(&raw);
                emit_spans(&surfs_for_circ, &spans, &state, col, alpha, headless);
                Ok(Rc::new(RObject::nil()))
            }),
        );
    }

    // circfill / circlefill
    for name in ["circfill", "circlefill"] {
        let state_for_circfill = draw_state.clone();
        let surfs_for_circfill = surfaces.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            name,
            Box::new(move |_vm, args| {
                let x = arg_i32(args, 0, 0);
                let y = arg_i32(args, 1, 0);
                let r = arg_i32(args, 2, 4);
                let col = arg_i32(args, 3, 7);
                let alpha = arg_alpha(args, 4);
                if alpha <= 0.0 {
                    return Ok(Rc::new(RObject::nil()));
                }
                let raw = rasterize_circfill(x, y, r);
                let state = *state_for_circfill.borrow();
                let spans = state.transform_and_clip_spans(&raw);
                emit_spans(&surfs_for_circfill, &spans, &state, col, alpha, headless);
                Ok(Rc::new(RObject::nil()))
            }),
        );
    }

    // oval / ellipse
    for name in ["oval", "ellipse"] {
        let state_for_oval = draw_state.clone();
        let surfs_for_oval = surfaces.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            name,
            Box::new(move |_vm, args| {
                let x = arg_i32(args, 0, 0);
                let y = arg_i32(args, 1, 0);
                let rx = arg_i32(args, 2, 6);
                let ry = arg_i32(args, 3, 4);
                let col = arg_i32(args, 4, 7);
                let alpha = arg_alpha(args, 5);
                if alpha <= 0.0 {
                    return Ok(Rc::new(RObject::nil()));
                }
                let raw = rasterize_oval(x, y, rx, ry);
                let state = *state_for_oval.borrow();
                let spans = state.transform_and_clip_spans(&raw);
                emit_spans(&surfs_for_oval, &spans, &state, col, alpha, headless);
                Ok(Rc::new(RObject::nil()))
            }),
        );
    }

    // ovalfill / ellipsefill
    for name in ["ovalfill", "ellipsefill"] {
        let state_for_ovalfill = draw_state.clone();
        let surfs_for_ovalfill = surfaces.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            name,
            Box::new(move |_vm, args| {
                let x = arg_i32(args, 0, 0);
                let y = arg_i32(args, 1, 0);
                let rx = arg_i32(args, 2, 6);
                let ry = arg_i32(args, 3, 4);
                let col = arg_i32(args, 4, 7);
                let alpha = arg_alpha(args, 5);
                if alpha <= 0.0 {
                    return Ok(Rc::new(RObject::nil()));
                }
                let raw = rasterize_ovalfill(x, y, rx, ry);
                let state = *state_for_ovalfill.borrow();
                let spans = state.transform_and_clip_spans(&raw);
                emit_spans(&surfs_for_ovalfill, &spans, &state, col, alpha, headless);
                Ok(Rc::new(RObject::nil()))
            }),
        );
    }

    // tri
    let state_for_tri = draw_state.clone();
    let surfs_for_tri = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "tri",
        Box::new(move |_vm, args| {
            let x0 = arg_i32(args, 0, 0);
            let y0 = arg_i32(args, 1, 0);
            let x1 = arg_i32(args, 2, 8);
            let y1 = arg_i32(args, 3, 0);
            let x2 = arg_i32(args, 4, 4);
            let y2 = arg_i32(args, 5, 8);
            let col = arg_i32(args, 6, 7);
            let width = arg_i32(args, 7, 1);
            let alpha = arg_alpha(args, 8);
            if alpha <= 0.0 {
                return Ok(Rc::new(RObject::nil()));
            }
            let raw = if width <= 1 {
                rasterize_tri(x0, y0, x1, y1, x2, y2)
            } else {
                rasterize_polyline(&[(x0, y0), (x1, y1), (x2, y2)], width, true)
            };
            let state = *state_for_tri.borrow();
            let spans = state.transform_and_clip_spans(&raw);
            emit_spans(&surfs_for_tri, &spans, &state, col, alpha, headless);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // trifill
    let state_for_trifill = draw_state.clone();
    let surfs_for_trifill = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "trifill",
        Box::new(move |_vm, args| {
            let x0 = arg_i32(args, 0, 0);
            let y0 = arg_i32(args, 1, 0);
            let x1 = arg_i32(args, 2, 8);
            let y1 = arg_i32(args, 3, 0);
            let x2 = arg_i32(args, 4, 4);
            let y2 = arg_i32(args, 5, 8);
            let col = arg_i32(args, 6, 7);
            let alpha = arg_alpha(args, 7);
            if alpha <= 0.0 {
                return Ok(Rc::new(RObject::nil()));
            }
            let raw = rasterize_trifill(x0, y0, x1, y1, x2, y2);
            let state = *state_for_trifill.borrow();
            let spans = state.transform_and_clip_spans(&raw);
            emit_spans(&surfs_for_trifill, &spans, &state, col, alpha, headless);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // polyline
    let state_for_polyline = draw_state.clone();
    let surfs_for_polyline = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "polyline",
        Box::new(move |_vm, args| {
            let pts = arg_points(args, 0);
            let col = arg_i32(args, 1, 7);
            let width = arg_i32(args, 2, 1);
            let alpha = arg_alpha(args, 3);
            if alpha <= 0.0 || pts.is_empty() {
                return Ok(Rc::new(RObject::nil()));
            }
            let raw = rasterize_polyline(&pts, width, false);
            let state = *state_for_polyline.borrow();
            let spans = state.transform_and_clip_spans(&raw);
            emit_spans(&surfs_for_polyline, &spans, &state, col, alpha, headless);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // quad
    let state_for_quad = draw_state.clone();
    let surfs_for_quad = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "quad",
        Box::new(move |_vm, args| {
            let x0 = arg_i32(args, 0, 0);
            let y0 = arg_i32(args, 1, 0);
            let x1 = arg_i32(args, 2, 8);
            let y1 = arg_i32(args, 3, 0);
            let x2 = arg_i32(args, 4, 8);
            let y2 = arg_i32(args, 5, 8);
            let x3 = arg_i32(args, 6, 0);
            let y3 = arg_i32(args, 7, 8);
            let col = arg_i32(args, 8, 7);
            let width = arg_i32(args, 9, 1);
            let alpha = arg_alpha(args, 10);
            if alpha <= 0.0 {
                return Ok(Rc::new(RObject::nil()));
            }
            let raw = rasterize_polyline(&[(x0, y0), (x1, y1), (x2, y2), (x3, y3)], width, true);
            let state = *state_for_quad.borrow();
            let spans = state.transform_and_clip_spans(&raw);
            emit_spans(&surfs_for_quad, &spans, &state, col, alpha, headless);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // quadfill
    let state_for_quadfill = draw_state.clone();
    let surfs_for_quadfill = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "quadfill",
        Box::new(move |_vm, args| {
            let x0 = arg_i32(args, 0, 0);
            let y0 = arg_i32(args, 1, 0);
            let x1 = arg_i32(args, 2, 8);
            let y1 = arg_i32(args, 3, 0);
            let x2 = arg_i32(args, 4, 8);
            let y2 = arg_i32(args, 5, 8);
            let x3 = arg_i32(args, 6, 0);
            let y3 = arg_i32(args, 7, 8);
            let col = arg_i32(args, 8, 7);
            let alpha = arg_alpha(args, 9);
            if alpha <= 0.0 {
                return Ok(Rc::new(RObject::nil()));
            }
            let raw = rasterize_polyfill(&[(x0, y0), (x1, y1), (x2, y2), (x3, y3)]);
            let state = *state_for_quadfill.borrow();
            let spans = state.transform_and_clip_spans(&raw);
            emit_spans(&surfs_for_quadfill, &spans, &state, col, alpha, headless);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // poly / polygon
    for name in ["poly", "polygon"] {
        let state_for_poly = draw_state.clone();
        let surfs_for_poly = surfaces.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            name,
            Box::new(move |_vm, args| {
                let pts = arg_points(args, 0);
                let col = arg_i32(args, 1, 7);
                let width = arg_i32(args, 2, 1);
                let alpha = arg_alpha(args, 3);
                if alpha <= 0.0 || pts.is_empty() {
                    return Ok(Rc::new(RObject::nil()));
                }
                let raw = rasterize_polyline(&pts, width, true);
                let state = *state_for_poly.borrow();
                let spans = state.transform_and_clip_spans(&raw);
                emit_spans(&surfs_for_poly, &spans, &state, col, alpha, headless);
                Ok(Rc::new(RObject::nil()))
            }),
        );
    }

    // polyfill / polygonfill
    for name in ["polyfill", "polygonfill"] {
        let state_for_polyfill = draw_state.clone();
        let surfs_for_polyfill = surfaces.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            name,
            Box::new(move |_vm, args| {
                let pts = arg_points(args, 0);
                let col = arg_i32(args, 1, 7);
                let alpha = arg_alpha(args, 2);
                if alpha <= 0.0 || pts.len() < 3 {
                    return Ok(Rc::new(RObject::nil()));
                }
                let raw = rasterize_polyfill(&pts);
                let state = *state_for_polyfill.borrow();
                let spans = state.transform_and_clip_spans(&raw);
                emit_spans(&surfs_for_polyfill, &spans, &state, col, alpha, headless);
                Ok(Rc::new(RObject::nil()))
            }),
        );
    }
}

fn emit_sprite_to_pixel_if_active(
    surfaces: &Rc<RefCell<surface::SurfaceStore>>,
    sprite: &SpriteData,
    state: &DrawState,
    x: f32,
    y: f32,
    flip_x: bool,
    flip_y: bool,
    rotate: f32,
    scale: f32,
    alpha: f32,
) -> bool {
    let mut store = surfaces.borrow_mut();
    let Some(pid) = store.active_pixel_surface_id() else {
        return false;
    };
    if let Some(surface::SurfaceEntry::Pixel(pix)) = store.entries.get_mut(&pid) {
        pix.blit_indexed_rect(
            &sprite.indexed,
            sprite.width as usize,
            0,
            0,
            sprite.width as i32,
            sprite.height as i32,
            x,
            y,
            flip_x,
            flip_y,
            rotate,
            scale,
            scale,
            state,
            alpha,
        );
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn emit_bank_rect_to_pixel_if_active(
    surfaces: &Rc<RefCell<surface::SurfaceStore>>,
    bank: &BankData,
    state: &DrawState,
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    w: f32,
    h: f32,
    flip_x: bool,
    flip_y: bool,
    rotate: f32,
    scale: f32,
    alpha: f32,
) -> bool {
    let mut store = surfaces.borrow_mut();
    let Some(pid) = store.active_pixel_surface_id() else {
        return false;
    };
    if let Some(surface::SurfaceEntry::Pixel(pix)) = store.entries.get_mut(&pid) {
        pix.blit_indexed_rect(
            &bank.indexed,
            bank.width as usize,
            u.floor() as i32,
            v.floor() as i32,
            w.round() as i32,
            h.round() as i32,
            x,
            y,
            flip_x,
            flip_y,
            rotate,
            scale,
            scale,
            state,
            alpha,
        );
    }
    true
}

fn blit_shifted_clipped_spans(
    pix: &mut surface::PixelSurface,
    raw_spans: &[PixelSpan],
    dx: i32,
    dy: i32,
    state: &DrawState,
    col: i32,
    alpha: f32,
) {
    let clipped: Vec<PixelSpan> = raw_spans
        .iter()
        .filter_map(|s| {
            let sx = s.x + dx;
            let sy = s.y + dy;
            if let Some(c) = state.clip {
                if sx >= c.x && sx < c.x + c.w && sy >= c.y && sy < c.y + c.h {
                    Some(PixelSpan::new(sx, sy, s.w, s.h))
                } else {
                    None
                }
            } else {
                Some(PixelSpan::new(sx, sy, s.w, s.h))
            }
        })
        .collect();
    if state.blend == BlendMode::Erase {
        if alpha >= 0.5 {
            pix.blit_spans(&clipped, None);
        }
    } else {
        let col_idx = state.map_color_index(col) as u8;
        pix.blit_spans(&clipped, Some(col_idx));
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_text_to_pixel_if_active(
    surfaces: &Rc<RefCell<surface::SurfaceStore>>,
    font: &BitmapFont,
    text: &str,
    x: f32,
    y: f32,
    state: &DrawState,
    col: i32,
    size: u32,
    alpha: f32,
    align: TextAlign,
    outline: Option<i32>,
    shadow: Option<i32>,
) -> bool {
    let mut store = surfaces.borrow_mut();
    let Some(pid) = store.active_pixel_surface_id() else {
        return false;
    };
    if alpha <= 0.0 {
        return true;
    }
    let raw_spans = font.rasterize_text_spans_aligned(text, x, y, size, align);
    if let Some(surface::SurfaceEntry::Pixel(pix)) = store.entries.get_mut(&pid) {
        if let Some(sc) = shadow {
            blit_shifted_clipped_spans(pix, &raw_spans, 1, 1, state, sc, alpha);
        }
        if let Some(oc) = outline {
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                blit_shifted_clipped_spans(pix, &raw_spans, dx, dy, state, oc, alpha);
            }
        }
        blit_shifted_clipped_spans(pix, &raw_spans, 0, 0, state, col, alpha);
    }
    true
}

fn register_surface_api(
    vm: &mut VM,
    surfaces: Rc<RefCell<surface::SurfaceStore>>,
    draw_state: Rc<RefCell<DrawState>>,
    palettes: Rc<RefCell<HashMap<i32, PaletteRgba>>>,
    config: Rc<RefCell<AppConfig>>,
    headless: bool,
) {
    let obj_class = vm.object_class.clone();

    // create_surface(w = nil, h = nil, mode = :gpu) -> Integer
    let surfs_create = surfaces.clone();
    let cfg_create = config.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "create_surface",
        Box::new(move |_vm, args| {
            let cfg = cfg_create.borrow();
            let w_i32 = if args.is_empty() || matches!(args[0].value, RValue::Nil) {
                cfg.screen_width as i32
            } else {
                arg_i32(args, 0, cfg.screen_width as i32)
            };
            let h_i32 = if args.len() < 2 || matches!(args[1].value, RValue::Nil) {
                cfg.screen_height as i32
            } else {
                arg_i32(args, 1, cfg.screen_height as i32)
            };
            drop(cfg);
            if w_i32 <= 0 || h_i32 <= 0 {
                return Err(mrubyedge::Error::ArgumentError(format!(
                    "create_surface: width and height must be positive (got {}x{})",
                    w_i32, h_i32
                )));
            }
            let mode = match args.get(2).map(|v| &v.value) {
                Some(RValue::Symbol(s)) if s.name.trim_start_matches(':') == "pixel" => {
                    surface::SurfaceMode::Pixel
                }
                Some(RValue::String(_, _)) => {
                    let s = String::try_from(args[2].as_ref()).unwrap_or_default();
                    if s.trim_start_matches(':') == "pixel" {
                        surface::SurfaceMode::Pixel
                    } else {
                        surface::SurfaceMode::Gpu
                    }
                }
                _ => surface::SurfaceMode::Gpu,
            };
            let id = surfs_create
                .borrow_mut()
                .create_surface(w_i32 as u32, h_i32 as u32, mode)
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(RObject::integer_rc(id as i64))
        }),
    );

    // free_surface(surf) -> Boolean
    let surfs_free = surfaces.clone();
    let state_free = draw_state.clone();
    let cfg_free = config.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "free_surface",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            let (sw, sh) = {
                let cfg = cfg_free.borrow();
                (cfg.screen_width as i32, cfg.screen_height as i32)
            };
            let removed = surfs_free
                .borrow_mut()
                .free_surface(id, &mut state_free.borrow_mut(), sw, sh);
            Ok(RObject::boolean_rc(removed))
        }),
    );

    // clear_surface(surf, col = nil, alpha = 1.0) -> nil
    let surfs_clear = surfaces.clone();
    let state_clear = draw_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "clear_surface",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            let col = if args.len() < 2 || matches!(args[1].value, RValue::Nil) {
                None
            } else {
                Some(arg_i32(args, 1, 0))
            };
            let alpha = arg_alpha(args, 2);
            let state = *state_clear.borrow();
            surfs_clear
                .borrow_mut()
                .clear_surface(id, col, alpha, &state)
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(RObject::nil_rc())
        }),
    );

    // surface_size(surf) -> [w, h] / nil
    let surfs_size = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "surface_size",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            match surfs_size.borrow().surface_size(id) {
                Some((w, h)) => Ok(Rc::new(RObject::array(vec![
                    RObject::integer_rc(w as i64),
                    RObject::integer_rc(h as i64),
                ]))),
                None => Ok(RObject::nil_rc()),
            }
        }),
    );

    // render_to(surf) { ... } -> nil
    let surfs_render = surfaces.clone();
    let state_render = draw_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "render_to",
        Box::new(move |vm, args| {
            let block = args
                .last()
                .filter(|a| matches!(a.value, RValue::Proc(_)))
                .cloned()
                .ok_or_else(|| {
                    mrubyedge::Error::ArgumentError("render_to requires a block".to_string())
                })?;
            let positional = &args[..args.len() - 1];
            let id = arg_i32(positional, 0, 0);
            surfs_render
                .borrow_mut()
                .push_target(id, &mut state_render.borrow_mut())
                .map_err(mrubyedge::Error::RuntimeError)?;
            let res = mrb_call_block_breakable(vm, block, None, &[]);
            surfs_render
                .borrow_mut()
                .pop_target(&mut state_render.borrow_mut());
            res?;
            Ok(RObject::nil_rc())
        }),
    );

    // set_target(surf = nil) -> nil
    let surfs_target = surfaces.clone();
    let state_target = draw_state.clone();
    let cfg_target = config.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "set_target",
        Box::new(move |_vm, args| {
            let id = if args.is_empty() || matches!(args[0].value, RValue::Nil) {
                None
            } else {
                Some(arg_i32(args, 0, 0))
            };
            let (sw, sh) = {
                let cfg = cfg_target.borrow();
                (cfg.screen_width as i32, cfg.screen_height as i32)
            };
            surfs_target
                .borrow_mut()
                .set_target(id, &mut state_target.borrow_mut(), sw, sh)
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(RObject::nil_rc())
        }),
    );

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawSurfaceOptions {
    pub id: i32,
    pub x: f32,
    pub y: f32,
    pub alpha: f32,
    pub blend_override: Option<BlendMode>,
    pub u_opt: Option<i32>,
    pub v_opt: Option<i32>,
    pub w_opt: Option<i32>,
    pub h_opt: Option<i32>,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rot: f32,
    pub flip_x: bool,
    pub flip_y: bool,
    pub pal_override: Option<i32>,
}

fn apply_draw_surface_kv_option(
    opts: &mut DrawSurfaceOptions,
    scale_x_opt: &mut Option<f32>,
    scale_y_opt: &mut Option<f32>,
    scale_opt: &mut Option<f32>,
    raw_key: &str,
    v: &Rc<RObject>,
) {
    match raw_key.trim_start_matches(':') {
        "x" => {
            if let Some(val) = robject_to_f32(v) {
                opts.x = val;
            }
        }
        "y" => {
            if let Some(val) = robject_to_f32(v) {
                opts.y = val;
            }
        }
        "alpha" => {
            if let Some(val) = robject_to_f32(v) {
                opts.alpha = val.clamp(0.0, 1.0);
            }
        }
        "blend" => {
            if !matches!(v.value, RValue::Nil) {
                opts.blend_override = Some(parse_blend_mode(v));
            }
        }
        "u" => opts.u_opt = robject_to_i32(v),
        "v" => opts.v_opt = robject_to_i32(v),
        "w" => opts.w_opt = robject_to_i32(v),
        "h" => opts.h_opt = robject_to_i32(v),
        "scale" => {
            if let Some(val) = robject_to_f32(v) {
                *scale_opt = Some(val);
            }
        }
        "scale_x" => {
            if let Some(val) = robject_to_f32(v) {
                *scale_x_opt = Some(val);
            }
        }
        "scale_y" => {
            if let Some(val) = robject_to_f32(v) {
                *scale_y_opt = Some(val);
            }
        }
        "rot" => {
            if let Some(val) = robject_to_f32(v) {
                opts.rot = val;
            }
        }
        "flip_x" => {
            opts.flip_x = bool::try_from(v.as_ref()).unwrap_or(false);
        }
        "flip_y" => {
            opts.flip_y = bool::try_from(v.as_ref()).unwrap_or(false);
        }
        "pal" => {
            opts.pal_override = robject_to_i32(v);
        }
        _ => {}
    }
}

pub fn parse_draw_surface_options(vm: &VM, args: &[Rc<RObject>]) -> DrawSurfaceOptions {
    let (pos, opts_hash) = if let Some(last) = args.last()
        && matches!(last.value, RValue::Hash(_))
    {
        (&args[..args.len() - 1], Some(last))
    } else {
        (args, None)
    };
    let mut opts = DrawSurfaceOptions {
        id: arg_i32(pos, 0, 0),
        x: arg_f32(pos, 1, 0.0),
        y: arg_f32(pos, 2, 0.0),
        alpha: arg_alpha(pos, 3),
        blend_override: pos
            .get(4)
            .filter(|v| !matches!(v.value, RValue::Nil))
            .map(parse_blend_mode),
        u_opt: None,
        v_opt: None,
        w_opt: None,
        h_opt: None,
        scale_x: 1.0,
        scale_y: 1.0,
        rot: 0.0,
        flip_x: false,
        flip_y: false,
        pal_override: None,
    };
    let mut scale_opt: Option<f32> = None;
    let mut scale_x_opt: Option<f32> = None;
    let mut scale_y_opt: Option<f32> = None;

    if let Some(hash_obj) = opts_hash
        && let RValue::Hash(ref hash_cell) = hash_obj.value
    {
        let hash = hash_cell.borrow();
        for (_k_obj, (k, v)) in hash.iter() {
            let key_str = match &k.value {
                RValue::Symbol(s) => s.name.to_string(),
                RValue::String(s, _) => String::from_utf8_lossy(&s.borrow()).to_string(),
                _ => continue,
            };
            apply_draw_surface_kv_option(
                &mut opts,
                &mut scale_x_opt,
                &mut scale_y_opt,
                &mut scale_opt,
                &key_str,
                v,
            );
        }
    }
    if let Some(kwargs) = vm.get_kwargs() {
        for (k, v) in kwargs.iter() {
            apply_draw_surface_kv_option(
                &mut opts,
                &mut scale_x_opt,
                &mut scale_y_opt,
                &mut scale_opt,
                k,
                v,
            );
        }
    }
    if let Some(ref kargs) = *vm.kargs.borrow() {
        for (sym, v) in kargs.iter() {
            apply_draw_surface_kv_option(
                &mut opts,
                &mut scale_x_opt,
                &mut scale_y_opt,
                &mut scale_opt,
                &sym.name,
                v,
            );
        }
    }

    opts.scale_x = scale_x_opt.or(scale_opt).unwrap_or(1.0);
    opts.scale_y = scale_y_opt.or(scale_opt).unwrap_or(1.0);
    opts
}

/// サーフェス描画パラメータ計算（左上座標 `(x, y)` 基準、回転時は描画矩形の中心ピボット）
pub fn compute_surface_draw_params(
    src_w: f32,
    src_h: f32,
    x: f32,
    y: f32,
    flip_x: bool,
    flip_y: bool,
    rotate_deg: f32,
    scale_x: f32,
    scale_y: f32,
) -> Option<(f32, f32, DrawTextureParams)> {
    if !scale_x.is_finite()
        || !scale_y.is_finite()
        || scale_x.abs() < f32::EPSILON
        || scale_y.abs() < f32::EPSILON
    {
        return None;
    }
    let (sx, fx) = if scale_x < 0.0 {
        (-scale_x, !flip_x)
    } else {
        (scale_x, flip_x)
    };
    let (sy, fy) = if scale_y < 0.0 {
        (-scale_y, !flip_y)
    } else {
        (scale_y, flip_y)
    };

    let draw_x = x.floor();
    let draw_y = y.floor();
    let scaled_w = src_w * sx;
    let scaled_h = src_h * sy;
    let center_x = draw_x + scaled_w * 0.5;
    let center_y = draw_y + scaled_h * 0.5;
    let rotation = if rotate_deg.is_finite() {
        rotate_deg.to_radians()
    } else {
        0.0
    };

    Some((
        draw_x,
        draw_y,
        DrawTextureParams {
            dest_size: Some(vec2(scaled_w, scaled_h)),
            rotation,
            flip_x: fx,
            flip_y: fy,
            pivot: Some(vec2(center_x, center_y)),
            ..Default::default()
        },
    ))
}

    // draw_surface(surf, x = 0, y = 0, alpha = 1.0, blend_mode = nil, **opts) -> nil
    let surfs_draw = surfaces.clone();
    let state_draw = draw_state.clone();
    let pals_draw = palettes.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "draw_surface",
        Box::new(move |vm, args| {
            if args.is_empty() {
                return Ok(RObject::nil_rc());
            }
            let opts = parse_draw_surface_options(vm, args);
            if opts.alpha <= 0.0 {
                return Ok(RObject::nil_rc());
            }

            let mut surfs_mut = surfs_draw.borrow_mut();
            if surfs_mut.active_target() == surface::DrawTarget::Surface(opts.id) {
                eprintln!(
                    "Warning: draw_surface({}) skipped while rendering to the same surface",
                    opts.id
                );
                return Ok(RObject::nil_rc());
            }
            if headless {
                return Ok(RObject::nil_rc());
            }

            let mut state = *state_draw.borrow();
            if let Some(pid) = opts.pal_override
                && let Some(target_pal) = pals_draw.borrow().get(&pid)
            {
                state.palette_rgba = *target_pal;
            }
            let Some(entry) = surfs_mut.entries.get_mut(&opts.id) else {
                return Ok(RObject::nil_rc());
            };
            if let Some(bm) = opts.blend_override {
                apply_gl_blend(bm);
            }
            let has_subrect = opts.u_opt.is_some()
                || opts.v_opt.is_some()
                || opts.w_opt.is_some()
                || opts.h_opt.is_some();
            match entry {
                surface::SurfaceEntry::Gpu(gpu) => {
                    if let Some(ref rt) = gpu.render_target {
                        let surf_w = gpu.width as i32;
                        let surf_h = gpu.height as i32;
                        let u = opts.u_opt.unwrap_or(0).clamp(0, surf_w);
                        let v = opts.v_opt.unwrap_or(0).clamp(0, surf_h);
                        let src_w = opts.w_opt.unwrap_or(surf_w - u).clamp(0, surf_w - u);
                        let src_h = opts.h_opt.unwrap_or(surf_h - v).clamp(0, surf_h - v);
                        if src_w > 0 && src_h > 0 {
                            let src_rect = if has_subrect {
                                Some(Rect::new(
                                    u as f32,
                                    (surf_h - v - src_h) as f32,
                                    src_w as f32,
                                    src_h as f32,
                                ))
                            } else {
                                None
                            };
                            if let Some((draw_x, draw_y, mut params)) =
                                compute_surface_draw_params(
                                    src_w as f32,
                                    src_h as f32,
                                    opts.x - state.cam_x,
                                    opts.y - state.cam_y,
                                    opts.flip_x,
                                    !opts.flip_y,
                                    opts.rot,
                                    opts.scale_x,
                                    opts.scale_y,
                                )
                            {
                                params.source = src_rect;
                                draw_texture_ex(
                                    &rt.texture,
                                    draw_x,
                                    draw_y,
                                    Color::new(1.0, 1.0, 1.0, opts.alpha),
                                    params,
                                );
                            }
                        }
                    }
                }
                surface::SurfaceEntry::Pixel(pix) => {
                    let surf_w = pix.width as i32;
                    let surf_h = pix.height as i32;
                    if let Some(tex) =
                        pix.sync_texture(&state.pal_map, state.palt_mask, &state.palette_rgba)
                    {
                        let u = opts.u_opt.unwrap_or(0).clamp(0, surf_w);
                        let v = opts.v_opt.unwrap_or(0).clamp(0, surf_h);
                        let src_w = opts.w_opt.unwrap_or(surf_w - u).clamp(0, surf_w - u);
                        let src_h = opts.h_opt.unwrap_or(surf_h - v).clamp(0, surf_h - v);
                        if src_w > 0 && src_h > 0 {
                            let src_rect = if has_subrect {
                                Some(Rect::new(u as f32, v as f32, src_w as f32, src_h as f32))
                            } else {
                                None
                            };
                            if let Some((draw_x, draw_y, mut params)) =
                                compute_surface_draw_params(
                                    src_w as f32,
                                    src_h as f32,
                                    opts.x - state.cam_x,
                                    opts.y - state.cam_y,
                                    opts.flip_x,
                                    opts.flip_y,
                                    opts.rot,
                                    opts.scale_x,
                                    opts.scale_y,
                                )
                            {
                                params.source = src_rect;
                                draw_texture_ex(
                                    tex,
                                    draw_x,
                                    draw_y,
                                    Color::new(1.0, 1.0, 1.0, opts.alpha),
                                    params,
                                );
                            }
                        }
                    }
                }
            }
            if opts.blend_override.is_some() {
                apply_gl_blend(state.blend);
            }
            Ok(RObject::nil_rc())
        }),
    );

    // pget(x, y, surf = nil) -> 0..15 / nil
    let surfs_pget = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "pget",
        Box::new(move |_vm, args| {
            let x = arg_i32(args, 0, 0);
            let y = arg_i32(args, 1, 0);
            let surf_opt = if args.len() >= 3 && !matches!(args[2].value, RValue::Nil) {
                Some(arg_i32(args, 2, 0))
            } else {
                None
            };
            let store = surfs_pget.borrow();
            let target_id = match surf_opt {
                Some(id) => id,
                None => match store.active_pixel_surface_id() {
                    Some(id) => id,
                    None => {
                        return Err(mrubyedge::Error::RuntimeError(
                            "pget: direct pget on screen or :gpu surface is not supported. Use create_surface(w, h, :pixel) and surface_pget(surf, x, y) or pget(x, y, surf).".to_string(),
                        ));
                    }
                },
            };
            let pix = store
                .get_pixel_surface(target_id)
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(match pix.get_pixel(x, y) {
                Some(c) => RObject::integer_rc(c as i64),
                None => RObject::nil_rc(),
            })
        }),
    );

    // surface_pget(surf, x, y) -> 0..15 / nil
    let surfs_spget = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "surface_pget",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            let x = arg_i32(args, 1, 0);
            let y = arg_i32(args, 2, 0);
            let store = surfs_spget.borrow();
            let pix = store
                .get_pixel_surface(id)
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(match pix.get_pixel(x, y) {
                Some(c) => RObject::integer_rc(c as i64),
                None => RObject::nil_rc(),
            })
        }),
    );

    // surface_pset(surf, x, y, col = nil) -> nil
    let surfs_spset = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "surface_pset",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            let x = arg_i32(args, 1, 0);
            let y = arg_i32(args, 2, 0);
            let col = if args.len() < 4 || matches!(args[3].value, RValue::Nil) {
                None
            } else {
                Some((arg_i32(args, 3, 0).rem_euclid(16)) as u8)
            };
            let mut store = surfs_spset.borrow_mut();
            let pix = store
                .get_pixel_surface_mut(id)
                .map_err(mrubyedge::Error::RuntimeError)?;
            pix.set_pixel(x, y, col);
            Ok(RObject::nil_rc())
        }),
    );

    // surface_swap(surf, x0, y0, x1, y1) -> nil
    let surfs_swap = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "surface_swap",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            let x0 = arg_i32(args, 1, 0);
            let y0 = arg_i32(args, 2, 0);
            let x1 = arg_i32(args, 3, 0);
            let y1 = arg_i32(args, 4, 0);
            let mut store = surfs_swap.borrow_mut();
            let pix = store
                .get_pixel_surface_mut(id)
                .map_err(mrubyedge::Error::RuntimeError)?;
            pix.swap_pixels(x0, y0, x1, y1);
            Ok(RObject::nil_rc())
        }),
    );

    // surface_solid?(surf, x, y, w = 1, h = 1) -> Boolean
    let surfs_solid = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "surface_solid?",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            let x = arg_i32(args, 1, 0);
            let y = arg_i32(args, 2, 0);
            let w = arg_i32(args, 3, 1);
            let h = arg_i32(args, 4, 1);
            let store = surfs_solid.borrow();
            let pix = store
                .get_pixel_surface(id)
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(RObject::boolean_rc(pix.is_rect_solid(x, y, w, h)))
        }),
    );

    // surface_circle_solid?(surf, cx, cy, r) -> Boolean
    let surfs_csolid = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "surface_circle_solid?",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            let cx = arg_i32(args, 1, 0);
            let cy = arg_i32(args, 2, 0);
            let r = arg_i32(args, 3, 0);
            let store = surfs_csolid.borrow();
            let pix = store
                .get_pixel_surface(id)
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(RObject::boolean_rc(pix.is_circle_solid(cx, cy, r)))
        }),
    );

    // surface_raycast(surf, x0, y0, x1, y1) -> [hx, hy, col] / nil
    let surfs_ray = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "surface_raycast",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            let x0 = arg_i32(args, 1, 0);
            let y0 = arg_i32(args, 2, 0);
            let x1 = arg_i32(args, 3, 0);
            let y1 = arg_i32(args, 4, 0);
            let store = surfs_ray.borrow();
            let pix = store
                .get_pixel_surface(id)
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(match pix.raycast(x0, y0, x1, y1) {
                Some((hx, hy, col)) => Rc::new(RObject::array(vec![
                    RObject::integer_rc(hx as i64),
                    RObject::integer_rc(hy as i64),
                    RObject::integer_rc(col as i64),
                ])),
                None => RObject::nil_rc(),
            })
        }),
    );

    // surface_count(surf, col = nil, x = 0, y = 0, w = nil, h = nil) -> Integer
    let surfs_cnt = surfaces;
    mrb_define_cmethod(
        vm,
        obj_class,
        "surface_count",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            let col = if args.len() < 2 || matches!(args[1].value, RValue::Nil) {
                None
            } else {
                Some((arg_i32(args, 1, 0).rem_euclid(16)) as u8)
            };
            let x = arg_i32(args, 2, 0);
            let y = arg_i32(args, 3, 0);
            let w = if args.len() < 5 || matches!(args[4].value, RValue::Nil) {
                None
            } else {
                Some(arg_i32(args, 4, 0))
            };
            let h = if args.len() < 6 || matches!(args[5].value, RValue::Nil) {
                None
            } else {
                Some(arg_i32(args, 5, 0))
            };
            let store = surfs_cnt.borrow();
            let pix = store
                .get_pixel_surface(id)
                .map_err(mrubyedge::Error::RuntimeError)?;
            Ok(RObject::integer_rc(pix.count_pixels(col, x, y, w, h) as i64))
        }),
    );
}

fn parse_map_name_arg(args: &[Rc<RObject>], idx: usize) -> Result<Option<String>, mrubyedge::Error> {
    let Some(arg) = args.get(idx) else {
        return Ok(None);
    };
    if arg.is_nil() {
        return Ok(None);
    }
    match &arg.value {
        RValue::Symbol(sym) => Ok(Some(normalize_map_name(&sym.name))),
        RValue::String(_, _) => {
            let s = String::try_from(arg.as_ref()).map_err(|_| mrubyedge::Error::TypeMismatch)?;
            Ok(Some(normalize_map_name(&s)))
        }
        _ => Err(mrubyedge::Error::TypeMismatch),
    }
}

fn parse_tile_id_arg(
    arg: &RObject,
    sprite_names: &HashMap<String, Vec<i32>>,
    map_aliases: &HashMap<char, i32>,
    api_name: &str,
) -> Result<i32, mrubyedge::Error> {
    match &arg.value {
        RValue::Integer(n) => Ok(*n as i32),
        RValue::Float(f) => Ok(*f as i32),
        RValue::Symbol(sym) => {
            let clean = sym.name.trim_start_matches(':');
            if let Some(ids) = sprite_names.get(clean).or_else(|| sprite_names.get(&format!(":{}", clean))) {
                Ok(ids.first().copied().unwrap_or(0))
            } else {
                Err(mrubyedge::Error::ArgumentError(format!(
                    "unknown sprite symbol :{clean} for {api_name}"
                )))
            }
        }
        RValue::String(_, _) => {
            let s = String::try_from(arg).map_err(|_| mrubyedge::Error::TypeMismatch)?;
            let clean = s.trim_start_matches(':');
            if s.chars().count() == 1
                && let Some(&id) = map_aliases.get(&s.chars().next().unwrap())
            {
                Ok(id)
            } else if let Some(ids) = sprite_names.get(clean).or_else(|| sprite_names.get(&format!(":{}", clean))) {
                Ok(ids.first().copied().unwrap_or(0))
            } else {
                Err(mrubyedge::Error::ArgumentError(format!(
                    "unknown sprite label or alias '{s}' for {api_name}"
                )))
            }
        }
        _ => Err(mrubyedge::Error::TypeMismatch),
    }
}

struct ParsedMapDrawArgs {
    tilemap: Rc<RefCell<Tilemap>>,
    cel_x: i32,
    cel_y: i32,
    sx: i32,
    sy: i32,
    cel_w: i32,
    cel_h: i32,
    target_bank_id: i32,
}

fn parse_map_draw_args(
    args: &[Rc<RObject>],
    store: &TilemapStore,
    default_bank_id: i32,
) -> Result<ParsedMapDrawArgs, mrubyedge::Error> {
    let (tilemap, offset) = match args.first().map(|a| &a.value) {
        Some(RValue::Symbol(sym)) => {
            let name = normalize_map_name(&sym.name);
            (store.resolve_map(Some(&name))?, 1)
        }
        Some(RValue::String(_, _)) => {
            let s = String::try_from(args[0].as_ref()).map_err(|_| mrubyedge::Error::TypeMismatch)?;
            let name = normalize_map_name(&s);
            (store.resolve_map(Some(&name))?, 1)
        }
        _ => (store.current_map(), 0),
    };
    let (default_w, default_h) = {
        let t = tilemap.borrow();
        (t.width.max(16), t.height.max(16))
    };
    let cel_x = arg_i32(args, offset, 0);
    let cel_y = arg_i32(args, offset + 1, 0);
    let sx = arg_i32(args, offset + 2, 0);
    let sy = arg_i32(args, offset + 3, 0);
    let cel_w = arg_i32(args, offset + 4, default_w);
    let cel_h = arg_i32(args, offset + 5, default_h);
    let target_bank_id = if args.len() > offset + 6 && !args[offset + 6].is_nil() {
        arg_i32(args, offset + 6, default_bank_id)
    } else {
        default_bank_id
    };
    Ok(ParsedMapDrawArgs {
        tilemap,
        cel_x,
        cel_y,
        sx,
        sy,
        cel_w,
        cel_h,
        target_bank_id,
    })
}

pub fn compute_visible_map_range(
    cel_w: i32,
    cel_h: i32,
    sx: i32,
    sy: i32,
    step: i32,
    tile_size_scaled: f32,
    cam_x: f32,
    cam_y: f32,
    sw: f32,
    sh: f32,
) -> (i32, i32, i32, i32) {
    if cel_w <= 0 || cel_h <= 0 || tile_size_scaled <= 0.0 || sw <= 0.0 || sh <= 0.0 {
        return (0, 0, 0, 0);
    }
    if step <= 0 {
        return (0, cel_w, 0, cel_h);
    }
    let step_f = step as f32;
    let dx0 = (((cam_x - tile_size_scaled - sx as f32) / step_f).floor() as i32).clamp(0, cel_w);
    let dx1 = (((cam_x + sw - sx as f32) / step_f).ceil() as i32).clamp(0, cel_w);
    let dy0 = (((cam_y - tile_size_scaled - sy as f32) / step_f).floor() as i32).clamp(0, cel_h);
    let dy1 = (((cam_y + sh - sy as f32) / step_f).ceil() as i32).clamp(0, cel_h);
    (dx0, dx1, dy0, dy1)
}

fn register_engine_api(
    vm: &mut VM,
    sprites: Rc<RefCell<HashMap<i32, SpriteData>>>,
    bgs: Rc<RefCell<HashMap<String, bg::BgImage>>>,
    banks: Rc<RefCell<HashMap<i32, BankData>>>,
    active_spr_bank: Rc<RefCell<i32>>,
    active_map_bank: Rc<RefCell<i32>>,
    palettes: Rc<RefCell<HashMap<i32, PaletteRgba>>>,
    active_pal_bank: Rc<RefCell<i32>>,
    tilemap_store: Rc<RefCell<TilemapStore>>,
    emoji_atlas: Rc<RefCell<emoji::EmojiAtlas>>,
    bitmap_font: Rc<BitmapFont>,
    draw_state: Rc<RefCell<DrawState>>,
    config: Rc<RefCell<AppConfig>>,
    restart_requested: Rc<RefCell<bool>>,
    input_state: Rc<RefCell<InputState>>,
    sprite_names: Rc<RefCell<HashMap<String, Vec<i32>>>>,
    map_aliases: Rc<RefCell<HashMap<char, i32>>>,
    current_scene: Rc<RefCell<Option<Rc<RObject>>>>,
    next_scene: Rc<RefCell<Option<NextSceneRequest>>>,
    is_hot_reloading: Rc<RefCell<bool>>,
    save_store: Rc<RefCell<save::SaveStore>>,
    surfaces: Rc<RefCell<surface::SurfaceStore>>,
    check_diagnostics: Rc<RefCell<CheckDiagnostics>>,
    trace_state: Rc<RefCell<TraceState>>,
    stats_collector: Rc<RefCell<StatsCollector>>,
    headless: bool,
) {
    register_numeric_extensions(vm);
    register_array_extensions(vm);
    register_math_toplevel_aliases(vm);
    register_rand_extension(vm);
    register_reflection_extensions(vm);
    register_surface_api(
        vm,
        surfaces.clone(),
        draw_state.clone(),
        palettes.clone(),
        config.clone(),
        headless,
    );
    let obj_class = vm.object_class.clone();

    // trace(hash): トレース有効時のみそのフレームの状態を記録（通常時は no-op）
    let trace_for_state = trace_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "trace",
        Box::new(move |_vm, args| {
            if !trace_for_state.borrow().enabled {
                return Ok(Rc::new(RObject::nil()));
            }
            let Some(first) = args.first() else {
                return Ok(Rc::new(RObject::nil()));
            };
            if first.is_nil() {
                return Ok(Rc::new(RObject::nil()));
            }
            if !matches!(first.value, RValue::Hash(_)) {
                return Err(mrubyedge::Error::ArgumentError(
                    "trace requires a Hash argument".to_string(),
                ));
            }
            if let save::SaveValue::Object(map) = robject_to_save_value(first.as_ref(), 0)? {
                trace_for_state.borrow_mut().merge_state(map);
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // trace_event(name, data = nil): トレース有効時のみイベント発生フレームと付随データを記録（通常時は no-op）
    let trace_for_event = trace_state;
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "trace_event",
        Box::new(move |_vm, args| {
            if !trace_for_event.borrow().enabled {
                return Ok(Rc::new(RObject::nil()));
            }
            let Some(first) = args.first() else {
                return Err(mrubyedge::Error::ArgumentError(
                    "trace_event requires an event name".to_string(),
                ));
            };
            let name = match &first.value {
                RValue::Symbol(sym) => sym.name.trim_start_matches(':').to_string(),
                RValue::String(_, _) => String::try_from(first.as_ref())
                    .map_err(|_| mrubyedge::Error::TypeMismatch)?
                    .trim_start_matches(':')
                    .to_string(),
                _ => {
                    return Err(mrubyedge::Error::ArgumentError(
                        "trace_event name must be a Symbol or String".to_string(),
                    ));
                }
            };
            let data = match args.get(1) {
                Some(v) if !v.is_nil() => Some(robject_to_save_value(v.as_ref(), 0)?),
                _ => None,
            };
            trace_for_event.borrow_mut().push_event(name, data);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // run / scene: オブジェクト指向のシーン管理（遅延切り替え）
    let next_scene_for_run = next_scene.clone();
    let is_hot_reloading_for_run = is_hot_reloading.clone();
    let scene_runner = Rc::new(move |vm_caller: &mut VM, args: &[Rc<RObject>]| {
        if *is_hot_reloading_for_run.borrow() {
            // ホットリロードのためのスクリプト再評価中はトップレベルの run(App.new) 呼び出しを無視
            return Ok(Rc::new(RObject::nil()));
        }
        let scene_obj = match args.get(0) {
            Some(obj) => obj.clone(),
            None => {
                return Err(mrubyedge::Error::ArgumentError(
                    "run / scene requires a scene object".to_string(),
                ));
            }
        };
        let reset_state = parse_reset_state_arg(vm_caller, args, 1);
        *next_scene_for_run.borrow_mut() = Some(NextSceneRequest {
            scene: scene_obj,
            reset_state,
        });
        Ok(Rc::new(RObject::nil()))
    });

    let run_fn = scene_runner.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "run",
        Box::new(move |vm, args| run_fn(vm, args)),
    );
    let scene_fn = scene_runner;
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "scene",
        Box::new(move |vm, args| scene_fn(vm, args)),
    );

    // current_scene: 現在アクティブなシーンオブジェクトを返す（未設定時は nil）
    let current_scene_for_api = current_scene.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "current_scene",
        Box::new(move |_vm, _args| {
            Ok(current_scene_for_api
                .borrow()
                .clone()
                .unwrap_or_else(|| Rc::new(RObject::nil())))
        }),
    );

    // restart / reset: ゲームの先頭からのリスタートを要求する
    let restart_flag_for_restart = restart_requested.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "restart",
        Box::new(move |_vm, _args| {
            *restart_flag_for_restart.borrow_mut() = true;
            Ok(Rc::new(RObject::nil()))
        }),
    );
    let restart_flag_for_reset = restart_requested;
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "reset",
        Box::new(move |_vm, _args| {
            *restart_flag_for_reset.borrow_mut() = true;
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // spr_bank(id = 0): spr の参照先バンクを設定（同番号の @PALETTE があれば自動連動）
    let active_spr_bank_for_spr_bank = active_spr_bank.clone();
    let active_pal_bank_for_spr_bank = active_pal_bank.clone();
    let palettes_for_spr_bank = palettes.clone();
    let state_for_spr_bank = draw_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "spr_bank",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            *active_spr_bank_for_spr_bank.borrow_mut() = id;
            if let Some(pal) = palettes_for_spr_bank.borrow().get(&id) {
                *active_pal_bank_for_spr_bank.borrow_mut() = id;
                let mut state = state_for_spr_bank.borrow_mut();
                state.active_pal_bank = id;
                state.palette_rgba = *pal;
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // pal_bank(id = 0): 描画用カラーパレットバンクを設定
    let active_pal_bank_for_pal_bank = active_pal_bank.clone();
    let palettes_for_pal_bank = palettes.clone();
    let state_for_pal_bank = draw_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "pal_bank",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            *active_pal_bank_for_pal_bank.borrow_mut() = id;
            let mut state = state_for_pal_bank.borrow_mut();
            state.active_pal_bank = id;
            if id == 0 {
                state.palette_rgba = PALETTE_RGBA;
            } else if let Some(pal) = palettes_for_pal_bank.borrow().get(&id) {
                state.palette_rgba = *pal;
            } else {
                state.palette_rgba = PALETTE_RGBA;
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // map_bank(id = 0): map の参照先バンクを設定
    let active_map_bank_for_map_bank = active_map_bank.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "map_bank",
        Box::new(move |_vm, args| {
            let id = arg_i32(args, 0, 0);
            *active_map_bank_for_map_bank.borrow_mut() = id;
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // config(opts): 画面解像度・倍率・フォント等の設定
    let cfg_for_config = config.clone();
    let state_for_config = draw_state.clone();
    let active_pal_bank_for_config = active_pal_bank.clone();
    let palettes_for_config = palettes.clone();
    let save_store_for_config = save_store.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "config",
        Box::new(move |_vm, args| {
            if let Some(arg) = args.first() {
                if let RValue::Hash(ref hash_cell) = arg.value {
                    let hash = hash_cell.borrow();
                    let mut cfg = cfg_for_config.borrow_mut();
                    for (_k_obj, (k, v)) in hash.iter() {
                        let key_str = match &k.value {
                            RValue::Symbol(s) => s.name.to_string(),
                            RValue::String(s, _) => String::from_utf8_lossy(&s.borrow()).to_string(),
                            _ => continue,
                        };
                        match key_str.as_str() {
                            "width" => {
                                if let Some(n) = robject_to_u32(v) {
                                    cfg.screen_width = n;
                                }
                            }
                            "height" => {
                                if let Some(n) = robject_to_u32(v) {
                                    cfg.screen_height = n;
                                }
                            }
                            "scale" => {
                                if let Some(f) = robject_to_f32(v) {
                                    cfg.window_scale = f;
                                }
                            }
                            "sprite_scale" => {
                                if let Some(f) = robject_to_f32(v) {
                                    cfg.sprite_scale = f;
                                }
                            }
                            "text_size" => {
                                if let Some(n) = robject_to_u32(v) {
                                    cfg.text_size = n;
                                }
                            }
                            "title" => {
                                if let Ok(s) = String::try_from(v.as_ref()) {
                                    cfg.title = s;
                                }
                            }
                            "show_fps" | "fps" => {
                                if let Some(b) = robject_to_bool(v) {
                                    cfg.show_fps = b;
                                }
                            }
                            "palette" | "pal" => {
                                if let Some(n) = robject_to_u32(v).map(|x| x as i32) {
                                    cfg.default_palette = n;
                                    *active_pal_bank_for_config.borrow_mut() = n;
                                    let mut state = state_for_config.borrow_mut();
                                    state.active_pal_bank = n;
                                    if n == 0 {
                                        state.palette_rgba = PALETTE_RGBA;
                                    } else if let Some(pal) = palettes_for_config.borrow().get(&n) {
                                        state.palette_rgba = *pal;
                                    } else {
                                        state.palette_rgba = PALETTE_RGBA;
                                    }
                                }
                            }
                            "save_id" => {
                                let s_opt = match &v.value {
                                    RValue::Symbol(sym) => Some(sym.name.to_string()),
                                    RValue::String(_, _) => String::try_from(v.as_ref()).ok(),
                                    RValue::Nil => None,
                                    _ => None,
                                };
                                cfg.save_id = s_opt.filter(|s| !s.trim().is_empty());
                            }
                            "save_salt" => {
                                let s_opt = match &v.value {
                                    RValue::Symbol(sym) => Some(sym.name.to_string()),
                                    RValue::String(_, _) => String::try_from(v.as_ref()).ok(),
                                    RValue::Nil => None,
                                    _ => None,
                                };
                                cfg.save_salt = s_opt.filter(|s| !s.trim().is_empty());
                            }
                            _ => {}
                        }
                    }
                    save_store_for_config
                        .borrow_mut()
                        .configure(cfg.save_id.clone(), cfg.save_salt.clone());
                    state_for_config.borrow_mut().screen_w = cfg.screen_width as i32;
                    state_for_config.borrow_mut().screen_h = cfg.screen_height as i32;
                }
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // 組み込みクラス拡張: ! 演算子 (FalseClass, NilClass, TrueClass, Object)
    if let Some(false_class) = vm.builtin_class_table.get("FalseClass").cloned() {
        mrb_define_cmethod(
            vm,
            false_class,
            "!",
            Box::new(|_vm, _args| Ok(Rc::new(RObject::boolean(true)))),
        );
    }
    if let Some(nil_class) = vm.builtin_class_table.get("NilClass").cloned() {
        mrb_define_cmethod(
            vm,
            nil_class.clone(),
            "!",
            Box::new(|_vm, _args| Ok(Rc::new(RObject::boolean(true)))),
        );
        mrb_define_cmethod(
            vm,
            nil_class.clone(),
            "to_i",
            Box::new(|_vm, _args| Ok(Rc::new(RObject::integer(0)))),
        );
        mrb_define_cmethod(
            vm,
            nil_class.clone(),
            "to_f",
            Box::new(|_vm, _args| Ok(Rc::new(RObject::float(0.0)))),
        );
        mrb_define_cmethod(
            vm,
            nil_class.clone(),
            "to_a",
            Box::new(|_vm, _args| Ok(Rc::new(RObject::array(Vec::new())))),
        );
        mrb_define_cmethod(
            vm,
            nil_class,
            "to_h",
            Box::new(|_vm, _args| {
                Ok(Rc::new(RObject::hash(
                    mrubyedge::yamrb::value::RHash::default(),
                )))
            }),
        );
    }
    if let Some(true_class) = vm.builtin_class_table.get("TrueClass").cloned() {
        mrb_define_cmethod(
            vm,
            true_class,
            "!",
            Box::new(|_vm, _args| Ok(Rc::new(RObject::boolean(false)))),
        );
    }
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "!",
        Box::new(|_vm, _args| Ok(Rc::new(RObject::boolean(false)))),
    );

    // Symbol#upcase, Symbol#downcase, Symbol#to_sym, Symbol#intern
    if let Some(sym_class) = vm.builtin_class_table.get("Symbol").cloned() {
        mrb_define_cmethod(
            vm,
            sym_class.clone(),
            "upcase",
            Box::new(|vm, _args| {
                let s: String = vm.getself()?.as_ref().try_into()?;
                Ok(Rc::new(RObject::string(s.to_uppercase())))
            }),
        );
        mrb_define_cmethod(
            vm,
            sym_class.clone(),
            "downcase",
            Box::new(|vm, _args| {
                let s: String = vm.getself()?.as_ref().try_into()?;
                Ok(Rc::new(RObject::string(s.to_lowercase())))
            }),
        );
        mrb_define_cmethod(
            vm,
            sym_class.clone(),
            "to_sym",
            Box::new(|vm, _args| Ok(vm.getself()?)),
        );
        mrb_define_cmethod(
            vm,
            sym_class,
            "intern",
            Box::new(|vm, _args| Ok(vm.getself()?)),
        );
    }

    // camera(x = 0, y = 0): カメラオフセットを設定（引数なしで (0, 0) にリセット）
    let state_for_cam = draw_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "camera",
        Box::new(move |_vm, args| {
            let x = arg_f32(args, 0, 0.0);
            let y = arg_f32(args, 1, 0.0);
            state_for_cam.borrow_mut().set_camera(x, y);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // clip(x = nil, y = nil, w = nil, h = nil): 画面座標系での描画クリッピング領域を設定（引数なしまたは nil で解除）
    let state_for_clip = draw_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "clip",
        Box::new(move |_vm, args| {
            let mut state = state_for_clip.borrow_mut();
            if args.is_empty() || matches!(args[0].value, RValue::Nil) {
                state.reset_clip();
            } else {
                let x = arg_i32(args, 0, 0);
                let y = arg_i32(args, 1, 0);
                let w = arg_i32(args, 2, SCREEN_WIDTH as i32);
                let h = arg_i32(args, 3, SCREEN_HEIGHT as i32);
                state.set_clip(x, y, w, h);
            }
            if !headless {
                apply_gl_scissor(state.clip);
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // blend(mode = :normal): ブレンドモードを設定（:normal / :add / :mul、引数なしまたは nil で :normal にリセット）
    let state_for_blend = draw_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "blend",
        Box::new(move |_vm, args| {
            let mode = if args.is_empty() || matches!(args[0].value, RValue::Nil) {
                BlendMode::Normal
            } else {
                parse_blend_mode(&args[0])
            };
            state_for_blend.borrow_mut().set_blend(mode);
            if !headless {
                apply_gl_blend(mode);
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // pal(c0 = nil, c1 = nil): パレット色 c0 を c1 に置き換える（引数なしまたは nil でパレット置換と palt をリセット）
    let state_for_pal = draw_state.clone();
    let palettes_for_pal = palettes.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "pal",
        Box::new(move |_vm, args| {
            let mut state = state_for_pal.borrow_mut();
            if args.is_empty() || matches!(args[0].value, RValue::Nil) {
                state.reset_pal();
                state.reset_palt();
                let bank_id = state.active_pal_bank;
                if let Some(pal) = palettes_for_pal.borrow().get(&bank_id) {
                    state.palette_rgba = *pal;
                } else {
                    state.palette_rgba = PALETTE_RGBA;
                }
            } else if let RValue::Array(ref arr_cell) = args[0].value {
                for (idx, item) in arr_cell.borrow().iter().take(16).enumerate() {
                    let dst = match item.value {
                        RValue::Integer(v) => v as i32,
                        RValue::Float(v) => v as i32,
                        _ => idx as i32,
                    };
                    state.set_pal(idx as i32, dst);
                }
            } else if args.len() >= 4 {
                // pal(c0, r, g, b): RGB直接変更
                let c0 = (arg_i32(args, 0, 0).rem_euclid(16)) as usize;
                let r = arg_i32(args, 1, 0).clamp(0, 255) as u8;
                let g = arg_i32(args, 2, 0).clamp(0, 255) as u8;
                let b = arg_i32(args, 3, 0).clamp(0, 255) as u8;
                state.palette_rgba[c0] = [r, g, b, 255];
            } else {
                let c0 = arg_i32(args, 0, 0);
                if let Some(arg1) = args.get(1) {
                    if let Ok(color_str) = String::try_from(arg1.as_ref()) {
                        if let Some(rgba) = config::parse_hex_color(&color_str) {
                            let idx = (c0.rem_euclid(16)) as usize;
                            state.palette_rgba[idx] = rgba;
                            return Ok(Rc::new(RObject::nil()));
                        }
                    }
                }
                let c1 = arg_i32(args, 1, c0);
                state.set_pal(c0, c1);
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // palt(col = nil, t = false): スプライト描画時にパレット色 col を透明として扱うか設定（引数なしまたは nil でリセット）
    let state_for_palt = draw_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "palt",
        Box::new(move |_vm, args| {
            let mut state = state_for_palt.borrow_mut();
            if args.is_empty() || matches!(args[0].value, RValue::Nil) {
                state.reset_palt();
            } else {
                let col = arg_i32(args, 0, 0);
                let transparent = arg_bool(args, 1, true);
                state.set_palt(col, transparent);
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // mget(cel_x = 0, cel_y = 0): タイルマップ上のセル (cel_x, cel_y) のタイル番号を取得（未設定・空セルは nil）
    let store_for_mget = tilemap_store.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "mget",
        Box::new(move |_vm, args| {
            let cx = arg_i32(args, 0, 0);
            let cy = arg_i32(args, 1, 0);
            let map_rc = store_for_mget.borrow().current_map();
            let val = map_rc.borrow().get(cx, cy);
            if val < 0 {
                Ok(Rc::new(RObject::nil()))
            } else {
                Ok(Rc::new(RObject::integer(val as i64)))
            }
        }),
    );

    // mset(cel_x = 0, cel_y = 0, val = nil): タイルマップ上のセル (cel_x, cel_y) にタイル番号 val を設定（nil で消去、負数は ArgumentError）
    let store_for_mset = tilemap_store.clone();
    let names_for_mset = sprite_names.clone();
    let aliases_for_mset = map_aliases.clone();
    let diag_for_mset = check_diagnostics.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "mset",
        Box::new(move |_vm, args| {
            let cx = arg_i32(args, 0, 0);
            let cy = arg_i32(args, 1, 0);
            let map_rc = store_for_mset.borrow().current_map();
            if args.len() < 3 || args[2].is_nil() {
                map_rc.borrow_mut().remove(cx, cy);
                return Ok(Rc::new(RObject::nil()));
            }
            let val = {
                let names_ref = names_for_mset.borrow();
                let aliases_ref = aliases_for_mset.borrow();
                let id = parse_tile_id_arg(&args[2], &names_ref, &aliases_ref, "mset")?;
                match &args[2].value {
                    RValue::Symbol(sym) => diag_for_mset.borrow_mut().record_sprite_use(&sym.name),
                    RValue::String(_, _) => {
                        if let Ok(s) = String::try_from(args[2].as_ref()) {
                            let clean = s.trim_start_matches(':');
                            if names_ref.contains_key(clean) {
                                diag_for_mset.borrow_mut().record_sprite_use(clean);
                            }
                        }
                    }
                    _ => {}
                }
                id
            };
            if val < 0 {
                return Err(mrubyedge::Error::ArgumentError(format!(
                    "tile ID cannot be negative ({val}). Use nil or mdel(x, y) to erase a tile."
                )));
            }
            map_rc.borrow_mut().set(cx, cy, val);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // mdel(cel_x = 0, cel_y = 0): タイルマップ上のセル (cel_x, cel_y) のタイルを消去
    let store_for_mdel = tilemap_store.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "mdel",
        Box::new(move |_vm, args| {
            let cx = arg_i32(args, 0, 0);
            let cy = arg_i32(args, 1, 0);
            let map_rc = store_for_mdel.borrow().current_map();
            map_rc.borrow_mut().remove(cx, cy);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // mclear(cel_x = 0, cel_y = 0): mdel のエイリアス
    let store_for_mclear = tilemap_store.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "mclear",
        Box::new(move |_vm, args| {
            let cx = arg_i32(args, 0, 0);
            let cy = arg_i32(args, 1, 0);
            let map_rc = store_for_mclear.borrow().current_map();
            map_rc.borrow_mut().remove(cx, cy);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // map_use(name = :default) / use_map(name = :default): 操作対象のカレントマップを切り替える
    let store_for_map_use = tilemap_store.clone();
    let map_use_fn = Rc::new(move |_vm: &mut VM, args: &[Rc<RObject>]| {
        let name = parse_map_name_arg(args, 0)?.unwrap_or_else(|| "default".to_string());
        let mut st = store_for_map_use.borrow_mut();
        st.resolve_map(Some(&name))?;
        st.current = name;
        Ok(Rc::new(RObject::nil()))
    });
    let map_use_fn_alias = map_use_fn.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "map_use",
        Box::new(move |vm, args| map_use_fn(vm, args)),
    );
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "use_map",
        Box::new(move |vm, args| map_use_fn_alias(vm, args)),
    );

    // map_reset(name = nil): マップを初期 @MAP 定義状態へ復元する（nil でカレント、:all で全マップ）
    let store_for_map_reset = tilemap_store.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "map_reset",
        Box::new(move |_vm, args| {
            let name = parse_map_name_arg(args, 0)?;
            store_for_map_reset.borrow_mut().reset_map(name.as_deref())?;
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // map_size(name = nil): マップの [width, height] を返す（nil でカレント）
    let store_for_map_size = tilemap_store.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "map_size",
        Box::new(move |_vm, args| {
            let name = parse_map_name_arg(args, 0)?;
            let map_rc = store_for_map_size.borrow().resolve_map(name.as_deref())?;
            let tmap = map_rc.borrow();
            Ok(Rc::new(RObject::array(vec![
                Rc::new(RObject::integer(tmap.width as i64)),
                Rc::new(RObject::integer(tmap.height as i64)),
            ])))
        }),
    );

    // mfind(tile_or_sym, name = nil): 指定タイルに一致する全セル座標 [[x, y], ...] を y 昇順 -> x 昇順で返す
    let store_for_mfind = tilemap_store.clone();
    let names_for_mfind = sprite_names.clone();
    let aliases_for_mfind = map_aliases.clone();
    let diag_for_mfind = check_diagnostics.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "mfind",
        Box::new(move |_vm, args| {
            let Some(first) = args.first() else {
                return Err(mrubyedge::Error::ArgumentError(
                    "mfind requires a tile ID, sprite symbol, or alias".to_string(),
                ));
            };
            if first.is_nil() {
                return Err(mrubyedge::Error::ArgumentError(
                    "mfind tile argument cannot be nil".to_string(),
                ));
            }
            let target_id = {
                let names_ref = names_for_mfind.borrow();
                let aliases_ref = aliases_for_mfind.borrow();
                let id = parse_tile_id_arg(first, &names_ref, &aliases_ref, "mfind")?;
                match &first.value {
                    RValue::Symbol(sym) => diag_for_mfind.borrow_mut().record_sprite_use(&sym.name),
                    RValue::String(_, _) => {
                        if let Ok(s) = String::try_from(first.as_ref()) {
                            let clean = s.trim_start_matches(':');
                            if names_ref.contains_key(clean) {
                                diag_for_mfind.borrow_mut().record_sprite_use(clean);
                            }
                        }
                    }
                    _ => {}
                }
                id
            };
            let name = parse_map_name_arg(args, 1)?;
            let map_rc = store_for_mfind.borrow().resolve_map(name.as_deref())?;
            let tmap = map_rc.borrow();
            if target_id < 0 {
                return Ok(Rc::new(RObject::array(Vec::new())));
            }
            let mut coords: Vec<(i32, i32)> = tmap
                .cells
                .iter()
                .filter_map(|(&(x, y), &v)| if v == target_id { Some((x, y)) } else { None })
                .collect();
            coords.sort_by_key(|&(x, y)| (y, x));
            let result = coords
                .into_iter()
                .map(|(x, y)| {
                    Rc::new(RObject::array(vec![
                        Rc::new(RObject::integer(x as i64)),
                        Rc::new(RObject::integer(y as i64)),
                    ]))
                })
                .collect();
            Ok(Rc::new(RObject::array(result)))
        }),
    );

    // read_file(path): 指定パスのテキストを読み込み、文字列またはnilを返す
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "read_file",
        Box::new(|_vm, args| {
            let path = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            if path.is_empty() {
                return Ok(Rc::new(RObject::nil()));
            }
            match std::fs::read_to_string(&path) {
                Ok(text) => Ok(Rc::new(RObject::string(text))),
                Err(_) => Ok(Rc::new(RObject::nil())),
            }
        }),
    );

    // save_file(path, content): 指定パスにテキストを書き込む
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "save_file",
        Box::new(|_vm, args| {
            let path = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let content = args
                .get(1)
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            if path.is_empty() {
                return Ok(Rc::new(RObject::boolean(false)));
            }
            match std::fs::write(&path, content) {
                Ok(()) => Ok(Rc::new(RObject::boolean(true))),
                Err(e) => {
                    eprintln!("[save_file] Error writing `{}`: {}", path, e);
                    Ok(Rc::new(RObject::boolean(false)))
                }
            }
        }),
    );

    // is_resource_read_only(path) / resource_read_only?(path): リソースが外部PNG直接参照で読み込み専用かどうか判定
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "is_resource_read_only",
        Box::new(|_vm, args| {
            let path = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            Ok(Rc::new(RObject::boolean(check_resource_read_only(&path))))
        }),
    );
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "resource_read_only?",
        Box::new(|_vm, args| {
            let path = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            Ok(Rc::new(RObject::boolean(check_resource_read_only(&path))))
        }),
    );

    // load_resource_sprites(path, num_slots = 16): 指定スクリプトまたは外部リソースファイルから
    // スプライト（16x16）を読み込み、スロットごとのドット配列 (256要素 or nil) の配列を返す。
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "load_resource_sprites",
        Box::new(|_vm, args| {
            let path_str = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let num_slots = arg_i32(args, 1, 16).max(1) as usize;

            if path_str.is_empty() {
                return Ok(Rc::new(RObject::array(vec![Rc::new(RObject::nil()); num_slots])));
            }

            let p = std::path::Path::new(&path_str);
            let tail = if p.extension().and_then(|s| s.to_str()) == Some("rb") {
                compile_tail_from_rb_file(p)
            } else if p.is_file() {
                std::fs::read_to_string(p).unwrap_or_default()
            } else {
                String::new()
            };

            let (sprites, banks, _, _) = parse_tail_resources_full(&tail, p.parent());
            let bank0_opt = banks.get(&0);
            let mut slot_list = Vec::with_capacity(num_slots);

            for sid in 0..num_slots {
                if let Some(sp) = sprites.get(&(sid as i32)) {
                    let mut pixels = Vec::with_capacity(256);
                    let w = sp.width.min(16) as usize;
                    let h = sp.height.min(16) as usize;
                    for y in 0..16 {
                        for x in 0..16 {
                            if x < w && y < h {
                                let off = (y * sp.width as usize + x) * 4;
                                if off + 4 <= sp.rgba.len() {
                                    let r = sp.rgba[off];
                                    let g = sp.rgba[off + 1];
                                    let b = sp.rgba[off + 2];
                                    let a = sp.rgba[off + 3];
                                    if a == 0 {
                                        pixels.push(Rc::new(RObject::nil()));
                                    } else {
                                        let c = nearest_palette_index(r, g, b) as i64;
                                        pixels.push(Rc::new(RObject::integer(c)));
                                    }
                                } else {
                                    pixels.push(Rc::new(RObject::nil()));
                                }
                            } else {
                                pixels.push(Rc::new(RObject::nil()));
                            }
                        }
                    }
                    slot_list.push(Rc::new(RObject::array(pixels)));
                } else if let Some(bank) = bank0_opt {
                    let mut pixels = Vec::with_capacity(256);
                    let slot_x = (sid % 16) * 16;
                    let slot_y = (sid / 16) * 16;
                    let mut has_pixel = false;
                    for y in 0..16 {
                        for x in 0..16 {
                            let off = ((slot_y + y) * BANK_WIDTH + slot_x + x) * 4;
                            if off + 4 <= bank.rgba.len() {
                                let a = bank.rgba[off + 3];
                                if a == 0 {
                                    pixels.push(Rc::new(RObject::nil()));
                                } else {
                                    has_pixel = true;
                                    let c = nearest_palette_index(bank.rgba[off], bank.rgba[off + 1], bank.rgba[off + 2]) as i64;
                                    pixels.push(Rc::new(RObject::integer(c)));
                                }
                            } else {
                                pixels.push(Rc::new(RObject::nil()));
                            }
                        }
                    }
                    if has_pixel || sid == 0 {
                        slot_list.push(Rc::new(RObject::array(pixels)));
                    } else {
                        slot_list.push(Rc::new(RObject::nil()));
                    }
                } else {
                    slot_list.push(Rc::new(RObject::nil()));
                }
            }

            Ok(Rc::new(RObject::array(slot_list)))
        }),
    );

    // load_resource_bank(path, bank_id = 0): バンク（256x256）全体のドット配列 (65536要素) を返す
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "load_resource_bank",
        Box::new(|_vm, args| {
            let path_str = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let bank_id = arg_i32(args, 1, 0);

            let p = std::path::Path::new(&path_str);
            let base_dir = p.parent();

            if p.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("png")) == Some(true)
                && p.is_file()
            {
                if let Ok(bank) = BankData::from_file_or_base64(bank_id, &path_str, None) {
                    let mut pixels = Vec::with_capacity(BANK_PIXELS);
                    for px in bank.rgba.chunks_exact(4) {
                        if px[3] == 0 {
                            pixels.push(Rc::new(RObject::nil()));
                        } else {
                            let c = nearest_palette_index(px[0], px[1], px[2]) as i64;
                            pixels.push(Rc::new(RObject::integer(c)));
                        }
                    }
                    return Ok(Rc::new(RObject::array(pixels)));
                }
            }

            let tail = if p.extension().and_then(|s| s.to_str()) == Some("rb") {
                compile_tail_from_rb_file(p)
            } else if p.is_file() {
                std::fs::read_to_string(p).unwrap_or_default()
            } else {
                String::new()
            };

            let (sprites, banks, _, _) = parse_tail_resources_full(&tail, base_dir);
            let has_bank_directive = tail.lines().any(|l| {
                let t = l.trim();
                t.starts_with("@BANK")
                    || t.starts_with("@SHEET")
                    || t.starts_with("@SPRITE")
                    || t.starts_with("@PNG")
                    || t.starts_with("@B64")
            });
            if (!has_bank_directive && sprites.is_empty()) || !banks.contains_key(&bank_id) {
                return Ok(Rc::new(RObject::nil()));
            }
            if let Some(bank) = banks.get(&bank_id) {
                let mut pixels = Vec::with_capacity(BANK_PIXELS);
                for px in bank.rgba.chunks_exact(4) {
                    if px[3] == 0 {
                        pixels.push(Rc::new(RObject::nil()));
                    } else {
                        let c = nearest_palette_index(px[0], px[1], px[2]) as i64;
                        pixels.push(Rc::new(RObject::integer(c)));
                    }
                }
                Ok(Rc::new(RObject::array(pixels)))
            } else {
                Ok(Rc::new(RObject::nil()))
            }
        }),
    );

    // load_resource_palettes(path): ターゲットファイル内の全パレットをランタイムに登録し、有効なパレットID配列を返す
    let palettes_for_load_palettes = palettes.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "load_resource_palettes",
        Box::new(move |_vm, args| {
            let path_str = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let p = std::path::Path::new(&path_str);
            let tail = if p.extension().and_then(|s| s.to_str()) == Some("rb") {
                compile_tail_from_rb_file(p)
            } else if p.is_file() {
                let content = std::fs::read_to_string(p).unwrap_or_default();
                if p.extension().and_then(|s| s.to_str()) == Some("map") {
                    let spr_path = p.with_extension("spr");
                    if spr_path.is_file() {
                        let spr_content = std::fs::read_to_string(&spr_path).unwrap_or_default();
                        format!("{}\n{}", content, spr_content)
                    } else {
                        content
                    }
                } else {
                    content
                }
            } else {
                String::new()
            };

            let parsed_pals = parse_tail_palettes(&tail);
            let mut pal_ids: Vec<i32> = Vec::new();
            if !parsed_pals.is_empty() {
                let mut pals_mut = palettes_for_load_palettes.borrow_mut();
                for (id, pal) in parsed_pals {
                    pals_mut.insert(id, pal);
                    pal_ids.push(id);
                }
            }
            if !pal_ids.contains(&0) {
                pal_ids.push(0);
            }
            pal_ids.sort();
            let ary: Vec<Rc<RObject>> = pal_ids
                .into_iter()
                .map(|id| Rc::new(RObject::integer(id as i64)))
                .collect();
            Ok(Rc::new(RObject::array(ary)))
        }),
    );

    // load_resource_sprite_palettes(path): ターゲットファイル内の全スプライトのパレット割り当て { sprite_id => palette_id } を返す
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "load_resource_sprite_palettes",
        Box::new(move |_vm, args| {
            let path_str = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let p = std::path::Path::new(&path_str);
            let base_dir = p.parent();
            let tail = if p.extension().and_then(|s| s.to_str()) == Some("rb") {
                compile_tail_from_rb_file(p)
            } else if p.is_file() {
                let content = std::fs::read_to_string(p).unwrap_or_default();
                if p.extension().and_then(|s| s.to_str()) == Some("map") {
                    let spr_path = p.with_extension("spr");
                    if spr_path.is_file() {
                        let spr_content = std::fs::read_to_string(&spr_path).unwrap_or_default();
                        format!("{}\n{}", content, spr_content)
                    } else {
                        content
                    }
                } else {
                    content
                }
            } else {
                String::new()
            };

            let (sprites, _, _, _) = parse_tail_resources_full(&tail, base_dir);
            let mut hash = mrubyedge::yamrb::value::RHash::default();
            for (id, sp) in &sprites {
                let slot_x = *id as usize % 16;
                let slot_y = *id as usize / 16;
                let tiles_w = (sp.width as usize + 15) / 16;
                let tiles_h = (sp.height as usize + 15) / 16;
                for ty in slot_y..slot_y + tiles_h {
                    for tx in slot_x..slot_x + tiles_w {
                        if tx < 16 && ty < 16 {
                            let tile_id = (ty * 16 + tx) as i64;
                            let key = Rc::new(RObject::integer(tile_id));
                            let val = Rc::new(RObject::integer(sp.palette_id as i64));
                            if let Ok(hkey) = key.as_hash_key() {
                                hash.insert(hkey, (key, val));
                            }
                        }
                    }
                }
            }
            Ok(Rc::new(RObject::hash(hash)))
        }),
    );

    // load_bank(bank_id, path_or_source, src_bank_id = nil):
    // 外部ファイル（PNG画像、.spr、.rb、.map等の定義）から減色処理を行わずにフルカラーRGBAのまま直接バンクへロードする。
    let banks_for_load_bank = banks.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "load_bank",
        Box::new(move |_vm, args| {
            let bank_id = arg_i32(args, 0, 0);
            let path_str = args
                .get(1)
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let src_bank_id = if args.len() >= 3 && !args[2].is_nil() {
                arg_i32(args, 2, bank_id)
            } else {
                bank_id
            };

            let p = std::path::Path::new(&path_str);
            let base_dir = p.parent();

            // 1. PNG 画像ファイル直接指定の場合
            if p.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("png")) == Some(true)
                && p.is_file()
            {
                if let Ok(bank) = BankData::from_file_or_base64(bank_id, &path_str, None) {
                    if !headless {
                        bank.build_texture();
                    }
                    let mut banks_mut = banks_for_load_bank.borrow_mut();
                    banks_mut.insert(bank_id, bank);
                    return Ok(Rc::new(RObject::boolean(true)));
                }
            }

            // 2. スクリプトまたは外部リソースファイルからのパース
            let tail = if p.extension().and_then(|s| s.to_str()) == Some("rb") {
                compile_tail_from_rb_file(p)
            } else if p.is_file() {
                let content = std::fs::read_to_string(p).unwrap_or_default();
                if p.extension().and_then(|s| s.to_str()) == Some("map") {
                    let spr_path = p.with_extension("spr");
                    if spr_path.is_file() {
                        let spr_content = std::fs::read_to_string(&spr_path).unwrap_or_default();
                        format!("{}\n{}", content, spr_content)
                    } else {
                        content
                    }
                } else {
                    content
                }
            } else {
                path_str.clone()
            };

            let (parsed_sprites, parsed_banks, _, _) = parse_tail_resources_full(&tail, base_dir);
            let has_bank_directive = tail.lines().any(|l| {
                let t = l.trim();
                t.starts_with("@BANK")
                    || t.starts_with("@SHEET")
                    || t.starts_with("@SPRITE")
                    || t.starts_with("@PNG")
                    || t.starts_with("@B64")
            });
            if !has_bank_directive && parsed_sprites.is_empty() {
                return Ok(Rc::new(RObject::boolean(false)));
            }
            let source_bank = parsed_banks
                .get(&src_bank_id)
                .or_else(|| parsed_banks.get(&0))
                .or_else(|| parsed_banks.values().next());

            if let Some(src_bank) = source_bank {
                let mut loaded_bank = src_bank.clone();
                loaded_bank.id = bank_id;
                if !headless {
                    loaded_bank.build_texture();
                }
                let mut banks_mut = banks_for_load_bank.borrow_mut();
                banks_mut.insert(bank_id, loaded_bank);
                Ok(Rc::new(RObject::boolean(true)))
            } else {
                Ok(Rc::new(RObject::boolean(false)))
            }
        }),
    );

    // bank_size(bank_id = 0): バンクのシートサイズ [sheet_width, sheet_height] を返す
    let banks_for_bank_size = banks.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "bank_size",
        Box::new(move |_vm, args| {
            let bank_id = arg_i32(args, 0, 0);
            let banks_ref = banks_for_bank_size.borrow();
            let (w, h) = if let Some(bank) = banks_ref.get(&bank_id) {
                (bank.sheet_width as i64, bank.sheet_height as i64)
            } else {
                (BANK_WIDTH as i64, BANK_HEIGHT as i64)
            };
            Ok(Rc::new(RObject::array(vec![
                Rc::new(RObject::integer(w)),
                Rc::new(RObject::integer(h)),
            ])))
        }),
    );

    // bank_to_b64_png(pixels): 65536要素のカラーインデックス配列から Base64 PNG を生成
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "bank_to_b64_png",
        Box::new(|_vm, args| {
            if let Some(first) = args.first()
                && let RValue::Array(ref ary_cell) = first.value
            {
                let ary = ary_cell.borrow();
                let mut bank = BankData::new(0);
                for (i, val) in ary.iter().take(BANK_PIXELS).enumerate() {
                    let col_idx = match &val.value {
                        RValue::Integer(c) if (0..=15).contains(c) => Some(*c as usize),
                        _ => None,
                    };
                    if let Some(idx) = col_idx {
                        let off = i * 4;
                        bank.rgba[off..off + 4].copy_from_slice(&PALETTE_RGBA[idx]);
                    }
                }
                if let Ok(b64) = bank.to_base64_png() {
                    return Ok(Rc::new(RObject::string(b64)));
                }
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // load_resource_map(path, width = nil, height = nil): 指定スクリプトまたは外部リソースから
    // タイルマップデータを読み込み、(width * height) 要素のタイルID配列を返す。@MAPがない場合はnilを返す。
    // width / height が省略された場合は @MAP の実サイズ（幅・高さ）を自動検出する。
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "load_resource_map",
        Box::new(|_vm, args| {
            let path_str = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();

            if path_str.is_empty() {
                return Ok(Rc::new(RObject::nil()));
            }

            let p = std::path::Path::new(&path_str);
            let tail = if p.extension().and_then(|s| s.to_str()) == Some("rb") {
                compile_tail_from_rb_file(p)
            } else if p.is_file() {
                std::fs::read_to_string(p).unwrap_or_default()
            } else {
                String::new()
            };

            if !tail.contains("@MAP") {
                return Ok(Rc::new(RObject::nil()));
            }

            let tmap = parse_tail_map(&tail);
            let opt_w = args.get(1).and_then(|v| match v.value {
                RValue::Integer(n) if n > 0 => Some(n as usize),
                _ => None,
            });
            let opt_h = args.get(2).and_then(|v| match v.value {
                RValue::Integer(n) if n > 0 => Some(n as usize),
                _ => None,
            });
            let width = opt_w.unwrap_or(tmap.width.max(1) as usize);
            let height = opt_h.unwrap_or(tmap.height.max(1) as usize);

            let mut tiles = Vec::with_capacity(width * height);
            for y in 0..height {
                for x in 0..width {
                    let tid = tmap.get(x as i32, y as i32);
                    if tid < 0 {
                        tiles.push(Rc::new(RObject::nil()));
                    } else {
                        tiles.push(Rc::new(RObject::integer(tid as i64)));
                    }
                }
            }

            Ok(Rc::new(RObject::array(tiles)))
        }),
    );

    // load_resource_map_dimensions(path): 指定スクリプトまたは外部リソースから
    // タイルマップの幅と高さを [width, height] 配列で返す。@MAP がない場合は nil を返す。
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "load_resource_map_dimensions",
        Box::new(|_vm, args| {
            let path_str = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            if path_str.is_empty() {
                return Ok(Rc::new(RObject::nil()));
            }
            let p = std::path::Path::new(&path_str);
            let tail = if p.extension().and_then(|s| s.to_str()) == Some("rb") {
                compile_tail_from_rb_file(p)
            } else if p.is_file() {
                std::fs::read_to_string(p).unwrap_or_default()
            } else {
                String::new()
            };
            if !tail.contains("@MAP") {
                return Ok(Rc::new(RObject::nil()));
            }
            let tmap = parse_tail_map(&tail);
            let dims = vec![
                Rc::new(RObject::integer(tmap.width.max(1) as i64)),
                Rc::new(RObject::integer(tmap.height.max(1) as i64)),
            ];
            Ok(Rc::new(RObject::array(dims)))
        }),
    );

    // load_resource_objects(path, filter_type = nil): 指定スクリプトまたは外部マップファイルから
    // オブジェクト一覧を読み込んで配列で返す。@OBJECTS がない場合は空配列を返す。
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "load_resource_objects",
        Box::new(|_vm, args| {
            let path_str = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            if path_str.is_empty() {
                return Ok(Rc::new(RObject::array(Vec::new())));
            }

            let filter_opt: Option<String> = args.get(1).and_then(|arg| {
                match &arg.value {
                    RValue::Symbol(sym) => Some(sym.name.to_string()),
                    RValue::String(s, _) => String::from_utf8(s.borrow().clone()).ok(),
                    _ => None,
                }
            });

            let p = std::path::Path::new(&path_str);
            let tail = if p.extension().and_then(|s| s.to_str()) == Some("rb") {
                compile_tail_from_rb_file(p)
            } else if p.is_file() {
                std::fs::read_to_string(p).unwrap_or_default()
            } else {
                String::new()
            };

            let objs = parse_tail_objects(&tail);
            let mut result = Vec::new();
            for obj in objs.iter() {
                if let Some(ref filter) = filter_opt {
                    if &obj.obj_type != filter {
                        continue;
                    }
                }
                result.push(obj.to_ruby_hash());
            }

            Ok(Rc::new(RObject::array(result)))
        }),
    );

    // map_objects(filter_type = nil, name = nil) / objects(filter_type = nil, name = nil):
    // 指定マップ（nil でカレントマップ）に配置されたオブジェクト一覧を取得する。
    let store_for_objects = tilemap_store.clone();
    let diag_for_objects = check_diagnostics.clone();
    let map_objects_fn = Rc::new(move |_vm: &mut VM, args: &[Rc<RObject>]| {
        let filter_opt: Option<String> = args.first().and_then(|arg| {
            if arg.is_nil() {
                return None;
            }
            match &arg.value {
                RValue::Symbol(sym) => Some(sym.name.to_string()),
                RValue::String(s, _) => String::from_utf8(s.borrow().clone()).ok(),
                _ => None,
            }
        });
        if let Some(ref filter) = filter_opt {
            diag_for_objects.borrow_mut().record_object_use(filter);
        }
        let map_name_opt = parse_map_name_arg(args, 1)?;
        let st = store_for_objects.borrow();
        let target_name = match map_name_opt {
            Some(ref name) => {
                if !st.has_map_or_objects(name) {
                    return Err(mrubyedge::Error::ArgumentError(format!(
                        "unknown map :{}",
                        name
                    )));
                }
                name.as_str()
            }
            None => st.current.as_str(),
        };

        let mut result = Vec::new();
        if let Some(list) = st.objects_by_map.get(target_name) {
            for obj in list.iter() {
                if let Some(ref filter) = filter_opt {
                    if &obj.obj_type != filter {
                        continue;
                    }
                }
                result.push(obj.to_ruby_hash());
            }
        }

        Ok(Rc::new(RObject::array(result)))
    });
    let map_objects_fn_alias = map_objects_fn.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "map_objects",
        Box::new(move |vm, args| map_objects_fn(vm, args)),
    );
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "objects",
        Box::new(move |vm, args| map_objects_fn_alias(vm, args)),
    );

    // file_mtime(path): 指定ファイルの最終更新時刻（UNIXミリ秒）を返す。存在しない場合は0。
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "file_mtime",
        Box::new(|_vm, args| {
            let path_str = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            if path_str.is_empty() {
                return Ok(Rc::new(RObject::integer(0)));
            }
            let mtime_ms = std::fs::metadata(&path_str)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            Ok(Rc::new(RObject::integer(mtime_ms)))
        }),
    );

    // get_palette_color(pal_id, col_idx): 指定パレットの色番号 col_idx (0..15) の [r, g, b, is_modified] を返す
    let palettes_for_get_pal_col = palettes.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "get_palette_color",
        Box::new(move |_vm, args| {
            let pal_id = arg_i32(args, 0, 0);
            let col_idx = (arg_i32(args, 1, 0).rem_euclid(16)) as usize;
            let base = PALETTE_RGBA[col_idx];
            let rgba = if pal_id <= 0 {
                base
            } else {
                palettes_for_get_pal_col
                    .borrow()
                    .get(&pal_id)
                    .map(|p| p[col_idx])
                    .unwrap_or(base)
            };
            let is_mod = pal_id > 0
                && (rgba[0] != base[0] || rgba[1] != base[1] || rgba[2] != base[2]);
            Ok(Rc::new(RObject::array(vec![
                Rc::new(RObject::integer(rgba[0] as i64)),
                Rc::new(RObject::integer(rgba[1] as i64)),
                Rc::new(RObject::integer(rgba[2] as i64)),
                Rc::new(RObject::boolean(is_mod)),
            ])))
        }),
    );

    // set_palette_color(pal_id, col_idx, r, g, b): パレット色を変更 (pal_id >= 1)
    let palettes_for_set_pal_col = palettes.clone();
    let state_for_set_pal_col = draw_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "set_palette_color",
        Box::new(move |_vm, args| {
            let pal_id = arg_i32(args, 0, 1);
            if pal_id <= 0 {
                return Ok(Rc::new(RObject::boolean(false)));
            }
            let col_idx = (arg_i32(args, 1, 0).rem_euclid(16)) as usize;
            let r = arg_i32(args, 2, 0).clamp(0, 255) as u8;
            let g = arg_i32(args, 3, 0).clamp(0, 255) as u8;
            let b = arg_i32(args, 4, 0).clamp(0, 255) as u8;
            {
                let mut pals = palettes_for_set_pal_col.borrow_mut();
                let entry = pals.entry(pal_id).or_insert(PALETTE_RGBA);
                entry[col_idx] = [r, g, b, 255];
            }
            {
                let mut st = state_for_set_pal_col.borrow_mut();
                if st.active_pal_bank == pal_id {
                    st.palette_rgba[col_idx] = [r, g, b, 255];
                }
            }
            Ok(Rc::new(RObject::boolean(true)))
        }),
    );

    // copy_palette(src_pal_id, dst_pal_id): src_pal_id の16色を dst_pal_id (>= 1) に複製
    let palettes_for_copy_pal = palettes.clone();
    let state_for_copy_pal = draw_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "copy_palette",
        Box::new(move |_vm, args| {
            let src_id = arg_i32(args, 0, 0);
            let dst_id = arg_i32(args, 1, 1);
            if dst_id <= 0 {
                return Ok(Rc::new(RObject::boolean(false)));
            }
            let src_pal = if src_id <= 0 {
                PALETTE_RGBA
            } else {
                palettes_for_copy_pal
                    .borrow()
                    .get(&src_id)
                    .copied()
                    .unwrap_or(PALETTE_RGBA)
            };
            palettes_for_copy_pal.borrow_mut().insert(dst_id, src_pal);
            let mut st = state_for_copy_pal.borrow_mut();
            if st.active_pal_bank == dst_id {
                st.palette_rgba = src_pal;
            }
            Ok(Rc::new(RObject::boolean(true)))
        }),
    );

    // hsv_to_rgb(h_deg, s_pct, v_pct) -> [r, g, b]
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "hsv_to_rgb",
        Box::new(|_vm, args| {
            let h = arg_f32(args, 0, 0.0).rem_euclid(360.0);
            let s = (arg_f32(args, 1, 100.0) / 100.0).clamp(0.0, 1.0);
            let v = (arg_f32(args, 2, 100.0) / 100.0).clamp(0.0, 1.0);
            let c = v * s;
            let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
            let m = v - c;
            let (r1, g1, b1) = if h < 60.0 {
                (c, x, 0.0)
            } else if h < 120.0 {
                (x, c, 0.0)
            } else if h < 180.0 {
                (0.0, c, x)
            } else if h < 240.0 {
                (0.0, x, c)
            } else if h < 300.0 {
                (x, 0.0, c)
            } else {
                (c, 0.0, x)
            };
            let r = ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as i64;
            let g = ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as i64;
            let b = ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as i64;
            Ok(Rc::new(RObject::array(vec![
                Rc::new(RObject::integer(r)),
                Rc::new(RObject::integer(g)),
                Rc::new(RObject::integer(b)),
            ])))
        }),
    );

    // rgb_to_hsv(r, g, b) -> [h_deg, s_pct, v_pct]
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "rgb_to_hsv",
        Box::new(|_vm, args| {
            let r = arg_i32(args, 0, 0).clamp(0, 255) as f32 / 255.0;
            let g = arg_i32(args, 1, 0).clamp(0, 255) as f32 / 255.0;
            let b = arg_i32(args, 2, 0).clamp(0, 255) as f32 / 255.0;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let delta = max_c - min_c;
            let h = if delta < 1e-5 {
                0.0
            } else if (max_c - r).abs() < 1e-5 {
                60.0 * (((g - b) / delta).rem_euclid(6.0))
            } else if (max_c - g).abs() < 1e-5 {
                60.0 * (((b - r) / delta) + 2.0)
            } else {
                60.0 * (((r - g) / delta) + 4.0)
            };
            let s = if max_c < 1e-5 { 0.0 } else { delta / max_c };
            let v = max_c;
            let h_deg = (h.round() as i64).rem_euclid(360);
            let s_pct = (s * 100.0).round().clamp(0.0, 100.0) as i64;
            let v_pct = (v * 100.0).round().clamp(0.0, 100.0) as i64;
            Ok(Rc::new(RObject::array(vec![
                Rc::new(RObject::integer(h_deg)),
                Rc::new(RObject::integer(s_pct)),
                Rc::new(RObject::integer(v_pct)),
            ])))
        }),
    );

    // rectfill_rgb(x, y, w, h, r, g, b, alpha = 1.0): 任意のRGB値で塗りつぶし矩形を描画
    let state_for_rect_rgb = draw_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "rectfill_rgb",
        Box::new(move |_vm, args| {
            if headless {
                return Ok(Rc::new(RObject::nil()));
            }
            let x = arg_i32(args, 0, 0);
            let y = arg_i32(args, 1, 0);
            let w = arg_i32(args, 2, 16);
            let h = arg_i32(args, 3, 16);
            let r = arg_i32(args, 4, 255).clamp(0, 255) as u8;
            let g = arg_i32(args, 5, 255).clamp(0, 255) as u8;
            let b = arg_i32(args, 6, 255).clamp(0, 255) as u8;
            let alpha = arg_alpha(args, 7);
            if w > 0 && h > 0 && alpha > 0.0 {
                let state = state_for_rect_rgb.borrow();
                let sx = x as f32 - state.cam_x;
                let sy = y as f32 - state.cam_y;
                draw_rectangle(
                    sx,
                    sy,
                    w as f32,
                    h as f32,
                    Color::from_rgba(r, g, b, (alpha * 255.0).round() as u8),
                );
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // draw_hsv_picker(sv_x, sv_y, sv_w, sv_h, h_x, h_y, h_w, h_h, hue_deg):
    // 2D 彩度・明度グラデーションボックスと色相バーを高速描画する
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "draw_hsv_picker",
        Box::new(move |_vm, args| {
            if headless {
                return Ok(Rc::new(RObject::nil()));
            }
            let sv_x = arg_i32(args, 0, 0);
            let sv_y = arg_i32(args, 1, 0);
            let sv_w = arg_i32(args, 2, 80).max(1);
            let sv_h = arg_i32(args, 3, 80).max(1);
            let h_x = arg_i32(args, 4, 90);
            let h_y = arg_i32(args, 5, 0);
            let h_w = arg_i32(args, 6, 12).max(1);
            let h_h = arg_i32(args, 7, 80).max(1);
            let hue = arg_f32(args, 8, 0.0).rem_euclid(360.0);

            let hsv_rgb = |hh: f32, ss: f32, vv: f32| -> Color {
                let c = vv * ss;
                let x = c * (1.0 - ((hh / 60.0) % 2.0 - 1.0).abs());
                let m = vv - c;
                let (r1, g1, b1) = if hh < 60.0 {
                    (c, x, 0.0)
                } else if hh < 120.0 {
                    (x, c, 0.0)
                } else if hh < 180.0 {
                    (0.0, c, x)
                } else if hh < 240.0 {
                    (0.0, x, c)
                } else if hh < 300.0 {
                    (x, 0.0, c)
                } else {
                    (c, 0.0, x)
                };
                Color::new(r1 + m, g1 + m, b1 + m, 1.0)
            };

            let step = 2;
            let mut dy = 0;
            while dy < sv_h {
                let bh = (sv_h - dy).min(step);
                let v = 1.0 - (dy as f32 / (sv_h - 1).max(1) as f32);
                let mut dx = 0;
                while dx < sv_w {
                    let bw = (sv_w - dx).min(step);
                    let s = dx as f32 / (sv_w - 1).max(1) as f32;
                    let col = hsv_rgb(hue, s, v);
                    draw_rectangle(
                        (sv_x + dx) as f32,
                        (sv_y + dy) as f32,
                        bw as f32,
                        bh as f32,
                        col,
                    );
                    dx += step;
                }
                dy += step;
            }

            let mut hy = 0;
            while hy < h_h {
                let bh = (h_h - hy).min(step);
                let bar_hue = (hy as f32 / (h_h - 1).max(1) as f32) * 359.9;
                let col = hsv_rgb(bar_hue, 1.0, 1.0);
                draw_rectangle(
                    h_x as f32,
                    (h_y + hy) as f32,
                    h_w as f32,
                    bh as f32,
                    col,
                );
                hy += step;
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // save_resource_bank(path, bank_id = 0, format = nil, sprite_palettes = nil):
    // 指定ファイル（game.rb または .spr等）へ指定バンクのデータ・パレットを非破壊パッチ保存する。
    // format が "text" / :text の場合は @SPRITE テキスト形式。
    // format が "b64" / :b64 / true の場合は @BANK <id> (Base64 PNG) 形式。
    // format が nil / false の場合は自動判定:
    //   - bank_id == 0: 既存ファイルに @BANK 0 がありかつ @SPRITE が無い場合は Base64 を維持、それ以外は @SPRITE テキスト形式。
    //   - bank_id > 0: Base64 形式。
    let banks_for_save_bank = banks.clone();
    let emoji_for_save_bank = emoji_atlas.clone();
    let palettes_for_save_bank = palettes.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "save_resource_bank",
        Box::new(move |_vm, args| {
            let path_str = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            if path_str.is_empty() {
                return Ok(Rc::new(RObject::boolean(false)));
            }
            let bank_id = arg_i32(args, 1, 0);
            let format_arg = args.get(2).and_then(|v| match &v.value {
                RValue::Symbol(s) => Some(s.name.to_string()),
                RValue::String(s, _) => String::from_utf8(s.borrow().clone()).ok(),
                RValue::Bool(true) => Some("b64".to_string()),
                _ => None,
            });
            let sprite_pals_opt: Option<HashMap<i32, i32>> = args.get(3).and_then(|v| {
                if let RValue::Hash(ref h_cell) = v.value {
                    let mut map = HashMap::new();
                    for (_, (k, val)) in h_cell.borrow().iter() {
                        if let (RValue::Integer(kid), RValue::Integer(pid)) = (&k.value, &val.value) {
                            map.insert(*kid as i32, *pid as i32);
                        }
                    }
                    Some(map)
                } else {
                    None
                }
            });

            let banks_ref = banks_for_save_bank.borrow();
            let bank = match banks_ref.get(&bank_id) {
                Some(b) => b,
                None => return Ok(Rc::new(RObject::boolean(false))),
            };

            let current_content = std::fs::read_to_string(&path_str).unwrap_or_default();
            let is_text_mode = match format_arg.as_deref() {
                Some("text") => true,
                Some("b64") => false,
                _ => {
                    if bank_id == 0 {
                        let has_bank0 = current_content.lines().any(|l| l.trim().starts_with("@BANK 0"));
                        let has_sprite = current_content.lines().any(|l| l.trim().starts_with("@SPRITE"));
                        !(has_bank0 && !has_sprite)
                    } else {
                        false
                    }
                }
            };

            let new_content = if is_text_mode {
                let pixels = bank.get_pixels();
                let emoji_ref = emoji_for_save_bank.borrow();
                let pals_ref = palettes_for_save_bank.borrow();
                let checker = |em: &str| -> Option<Vec<Option<u8>>> {
                    emoji_ref.extract_sprite(em).map(|sp| {
                        sp.rgba.chunks_exact(4).map(rgba_to_palette_opt).collect()
                    })
                };
                bundle::patch_resource_sprites_and_palettes_as_text(
                    &current_content,
                    bank_id,
                    &pixels,
                    Some(&checker),
                    Some(&*pals_ref),
                    sprite_pals_opt.as_ref(),
                )
            } else {
                let b64 = match bank.to_base64_png() {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("[save_resource_bank] Base64 error: {}", e);
                        return Ok(Rc::new(RObject::boolean(false)));
                    }
                };
                bundle::patch_resource_bank_b64(&current_content, bank_id, &b64)
            };

            match std::fs::write(&path_str, new_content) {
                Ok(()) => Ok(Rc::new(RObject::boolean(true))),
                Err(e) => {
                    eprintln!("[save_resource_bank] Failed to write `{}`: {}", path_str, e);
                    Ok(Rc::new(RObject::boolean(false)))
                }
            }
        }),
    );

    // save_sprite_pixels_in_place(path, updates_hash):
    // updates_hash: { sprite_order_idx => [ [row_str, ...], ... ] }
    // 指定ファイルのコメント・空行・ヘッダー・他ブロックを一切破壊せず、該当 @SPRITE のピクセル行のみを更新する。
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "save_sprite_pixels_in_place",
        Box::new(|_vm, args| {
            let path_str = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            if path_str.is_empty() {
                return Ok(Rc::new(RObject::boolean(false)));
            }

            let mut updates: HashMap<usize, Vec<Vec<String>>> = HashMap::new();
            if let Some(arg1) = args.get(1) {
                if let RValue::Hash(ref h_cell) = arg1.value {
                    for (_, (k, v)) in h_cell.borrow().iter() {
                        if let RValue::Integer(idx) = k.value {
                            if idx >= 0 {
                                if let RValue::Array(ref frames_arr) = v.value {
                                    let mut frames = Vec::new();
                                    for f_obj in frames_arr.borrow().iter() {
                                        if let RValue::Array(ref rows_arr) = f_obj.value {
                                            let mut rows = Vec::new();
                                            for r_obj in rows_arr.borrow().iter() {
                                                if let Ok(s) = String::try_from(r_obj.as_ref()) {
                                                    rows.push(s);
                                                }
                                            }
                                            frames.push(rows);
                                        }
                                    }
                                    updates.insert(idx as usize, frames);
                                }
                            }
                        }
                    }
                }
            }

            let current_content = match std::fs::read_to_string(&path_str) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("[save_sprite_pixels_in_place] Failed to read `{}`: {}", path_str, e);
                    return Ok(Rc::new(RObject::boolean(false)));
                }
            };

            let patched = match bundle::patch_sprite_pixels_in_place(&current_content, &updates) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("[save_sprite_pixels_in_place] Patch error: {}", e);
                    return Ok(Rc::new(RObject::boolean(false)));
                }
            };

            match std::fs::write(&path_str, patched) {
                Ok(()) => Ok(Rc::new(RObject::boolean(true))),
                Err(e) => {
                    eprintln!("[save_sprite_pixels_in_place] Failed to write `{}`: {}", path_str, e);
                    Ok(Rc::new(RObject::boolean(false)))
                }
            }
        }),
    );

    // save_resource_map(path, map_text): 指定ファイル（game.rb または .map）へ @MAP / @OBJECTS を非破壊保存する。
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "save_resource_map",
        Box::new(|_vm, args| {
            let path_str = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let map_text = args
                .get(1)
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            if path_str.is_empty() {
                return Ok(Rc::new(RObject::boolean(false)));
            }

            let current_content = std::fs::read_to_string(&path_str).unwrap_or_default();
            let new_content = bundle::patch_resource_map_and_objects(&current_content, &map_text);

            match std::fs::write(&path_str, new_content) {
                Ok(()) => Ok(Rc::new(RObject::boolean(true))),
                Err(e) => {
                    eprintln!("[save_resource_map] Failed to write `{}`: {}", path_str, e);
                    Ok(Rc::new(RObject::boolean(false)))
                }
            }
        }),
    );

    // export_bank_sprites_text(path_or_bank_id = 0, bank_id = 0, sprite_palettes = nil):
    // バンク内の非空スプライトおよびカスタムパレットを @PALETTE / @SPRITE テキスト形式で生成して返す。
    let banks_for_export = banks.clone();
    let palettes_for_export = palettes.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "export_bank_sprites_text",
        Box::new(move |_vm, args| {
            let (path_str, bank_id) = match args.first() {
                Some(arg) => match &arg.value {
                    RValue::Integer(id) => (None, *id as i32),
                    RValue::String(s, _) => {
                        let path = String::from_utf8(s.borrow().clone()).ok();
                        let id = arg_i32(args, 1, 0);
                        (path, id)
                    }
                    _ => (None, 0),
                },
                None => (None, 0),
            };
            let sprite_pals_opt: Option<HashMap<i32, i32>> = args.get(2).and_then(|v| {
                if let RValue::Hash(ref h_cell) = v.value {
                    let mut map = HashMap::new();
                    for (_, (k, val)) in h_cell.borrow().iter() {
                        if let (RValue::Integer(kid), RValue::Integer(pid)) = (&k.value, &val.value) {
                            map.insert(*kid as i32, *pid as i32);
                        }
                    }
                    Some(map)
                } else {
                    None
                }
            });

            let banks_ref = banks_for_export.borrow();
            let pixels = if let Some(bank) = banks_ref.get(&bank_id) {
                bank.get_pixels()
            } else {
                vec![None; BANK_PIXELS]
            };

            let pals_ref = palettes_for_export.borrow();
            let current_content = path_str.and_then(|p| std::fs::read_to_string(p).ok());
            let exported = if let Some(ref content) = current_content {
                let dummy_emoji: Option<&fn(&str) -> Option<Vec<Option<u8>>>> = None;
                let patched = bundle::patch_tail_sprites_and_palettes_as_text(
                    content,
                    bank_id,
                    &pixels,
                    dummy_emoji,
                    Some(&*pals_ref),
                    sprite_pals_opt.as_ref(),
                );
                let blocks = bundle::parse_tail_blocks(&patched);
                let sprite_blocks: Vec<_> = blocks
                    .into_iter()
                    .filter(|b| match b {
                        bundle::TailBlock::Sprite { .. } => true,
                        bundle::TailBlock::Other { header, .. } => {
                            header.trim().starts_with("@PALETTE")
                        }
                        _ => false,
                    })
                    .collect();
                bundle::format_tail_blocks(&sprite_blocks)
            } else {
                bundle::export_bank_sprites_text_from_pixels(&pixels)
            };

            Ok(Rc::new(RObject::string(exported)))
        }),
    );

    // spawn_editor(kind = "spr", target_path = "game.rb"):
    // スプライトエディタ ("spr") またはタイルマップエディタ ("map") を別プロセスで起動する。
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "spawn_editor",
        Box::new(move |_vm, args| {
            let kind = args
                .first()
                .and_then(|v| match &v.value {
                    RValue::Symbol(sym) => Some(sym.name.to_string()),
                    _ => String::try_from(v.as_ref()).ok(),
                })
                .unwrap_or_else(|| "spr".to_string());
            let target_path = args
                .get(1)
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_else(|| "game.rb".to_string());

            if headless {
                return Ok(Rc::new(RObject::boolean(true)));
            }

            #[cfg(not(target_arch = "wasm32"))]
            {
                if let Ok(exe) = std::env::current_exe() {
                    let ok = std::process::Command::new(exe)
                        .args(["edit", &kind, &target_path])
                        .spawn()
                        .is_ok();
                    return Ok(Rc::new(RObject::boolean(ok)));
                }
            }
            Ok(Rc::new(RObject::boolean(false)))
        }),
    );

    // spawn_app(target_path = "game.rb"):
    // 指定された Ruby スクリプトを別プロセス (`uk run <target_path>`) で起動する。
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "spawn_app",
        Box::new(move |_vm, args| {
            let target_path = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_else(|| "game.rb".to_string());

            if headless {
                return Ok(Rc::new(RObject::boolean(true)));
            }

            #[cfg(not(target_arch = "wasm32"))]
            {
                if let Ok(exe) = std::env::current_exe() {
                    let ok = std::process::Command::new(exe)
                        .args(["run", &target_path])
                        .spawn()
                        .is_ok();
                    return Ok(Rc::new(RObject::boolean(ok)));
                }
            }
            Ok(Rc::new(RObject::boolean(false)))
        }),
    );

    // set_clipboard(text) / clipboard_set(text): OSクリップボード（ヘッドレス時は内部バッファ）にテキストをコピー
    let set_clip_fn = Rc::new(move |_vm: &mut VM, args: &[Rc<RObject>]| -> Result<Rc<RObject>, mrubyedge::Error> {
        let text = args
            .first()
            .and_then(|v| match &v.value {
                RValue::String(s, _) => Some(String::from_utf8_lossy(&s.borrow()).to_string()),
                RValue::Symbol(sym) => Some(sym.name.to_string()),
                _ => String::try_from(v.as_ref()).ok(),
            })
            .unwrap_or_default();
        CLIPBOARD_BUFFER.with(|buf| {
            *buf.borrow_mut() = text.clone();
        });
        if !headless {
            miniquad::window::clipboard_set(&text);
        }
        Ok(Rc::new(RObject::boolean(true)))
    });
    let set_clip_1 = set_clip_fn.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "set_clipboard",
        Box::new(move |vm, args| set_clip_1(vm, args)),
    );
    let set_clip_2 = set_clip_fn;
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "clipboard_set",
        Box::new(move |vm, args| set_clip_2(vm, args)),
    );

    // get_clipboard / clipboard_get: クリップボード（または内部バッファ）からテキストを取得
    let get_clip_fn = Rc::new(move |_vm: &mut VM, _args: &[Rc<RObject>]| -> Result<Rc<RObject>, mrubyedge::Error> {
        let text = if !headless {
            miniquad::window::clipboard_get()
                .unwrap_or_else(|| CLIPBOARD_BUFFER.with(|buf| buf.borrow().clone()))
        } else {
            CLIPBOARD_BUFFER.with(|buf| buf.borrow().clone())
        };
        Ok(Rc::new(RObject::string(text)))
    });
    let get_clip_1 = get_clip_fn.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "get_clipboard",
        Box::new(move |vm, args| get_clip_1(vm, args)),
    );
    let get_clip_2 = get_clip_fn;
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "clipboard_get",
        Box::new(move |vm, args| get_clip_2(vm, args)),
    );

    // key_chars: このフレームに入力された印字可能文字を文字列として返す（日本語・IME入力含む）
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "key_chars",
        Box::new(move |_vm, _args| {
            let mut out = String::new();
            if !headless {
                while let Some(ch) = get_char_pressed() {
                    if !ch.is_control() {
                        out.push(ch);
                    }
                }
            }
            Ok(Rc::new(RObject::string(out)))
        }),
    );

    // llm_edit_sprite_start(w, h, label, current_grid, palette_info, prompt)
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "llm_edit_sprite_start",
        Box::new(move |_vm, args| {
            let w = arg_i32(args, 0, 16).max(1) as usize;
            let h = arg_i32(args, 1, 16).max(1) as usize;
            let label = args
                .get(2)
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let current_grid = args
                .get(3)
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let palette_info = args
                .get(4)
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let prompt = args
                .get(5)
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();

            if prompt.trim().is_empty() {
                return Ok(make_symbol_hash(vec![
                    ("ok", Rc::new(RObject::boolean(false))),
                    (
                        "error",
                        Rc::new(RObject::string("Prompt is empty.".to_string())),
                    ),
                ]));
            }

            if headless {
                return Ok(make_symbol_hash(vec![
                    ("ok", Rc::new(RObject::boolean(false))),
                    (
                        "error",
                        Rc::new(RObject::string(
                            "LLM edit is disabled in headless mode.".to_string(),
                        )),
                    ),
                ]));
            }

            #[cfg(target_arch = "wasm32")]
            {
                return Ok(make_symbol_hash(vec![
                    ("ok", Rc::new(RObject::boolean(false))),
                    (
                        "error",
                        Rc::new(RObject::string(
                            "LLM edit is not supported on WASM.".to_string(),
                        )),
                    ),
                ]));
            }

            #[cfg(not(target_arch = "wasm32"))]
            {
                let provider = match llm::resolve_llm_provider(None, None) {
                    Ok(p) => p,
                    Err(e) => {
                        return Ok(make_symbol_hash(vec![
                            ("ok", Rc::new(RObject::boolean(false))),
                            ("error", Rc::new(RObject::string(e))),
                        ]));
                    }
                };
                let job_id =
                    LLM_SPRITE_NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if let Ok(mut map) = llm_sprite_jobs().lock() {
                    map.insert(job_id, LlmSpriteEditJob::Pending);
                }
                std::thread::spawn(move || {
                    let res = llm::edit_sprite_with_provider(
                        &provider,
                        w,
                        h,
                        &label,
                        &current_grid,
                        &palette_info,
                        &prompt,
                    );
                    if let Ok(mut map) = llm_sprite_jobs().lock() {
                        if map.contains_key(&job_id) {
                            map.insert(job_id, LlmSpriteEditJob::Done(res));
                        }
                    }
                });
                Ok(make_symbol_hash(vec![
                    ("ok", Rc::new(RObject::boolean(true))),
                    ("id", Rc::new(RObject::integer(job_id as i64))),
                ]))
            }
        }),
    );

    // llm_edit_sprite_poll(job_id)
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "llm_edit_sprite_poll",
        Box::new(move |_vm, args| {
            let job_id = arg_i32(args, 0, 0) as u64;
            let mut map = match llm_sprite_jobs().lock() {
                Ok(m) => m,
                Err(_) => {
                    return Ok(make_symbol_hash(vec![
                        ("status", Rc::new(RObject::string("error".to_string()))),
                        (
                            "error",
                            Rc::new(RObject::string("Lock poisoned".to_string())),
                        ),
                    ]));
                }
            };
            match map.get(&job_id) {
                Some(LlmSpriteEditJob::Pending) => Ok(make_symbol_hash(vec![(
                    "status",
                    Rc::new(RObject::string("pending".to_string())),
                )])),
                Some(LlmSpriteEditJob::Done(_)) => {
                    let done = map.remove(&job_id);
                    match done {
                        Some(LlmSpriteEditJob::Done(Ok(grid))) => Ok(make_symbol_hash(vec![
                            ("status", Rc::new(RObject::string("done".to_string()))),
                            ("grid", Rc::new(RObject::string(grid))),
                        ])),
                        Some(LlmSpriteEditJob::Done(Err(e))) => Ok(make_symbol_hash(vec![
                            ("status", Rc::new(RObject::string("error".to_string()))),
                            ("error", Rc::new(RObject::string(e))),
                        ])),
                        _ => Ok(make_symbol_hash(vec![(
                            "status",
                            Rc::new(RObject::string("error".to_string())),
                        )])),
                    }
                }
                None => Ok(make_symbol_hash(vec![
                    ("status", Rc::new(RObject::string("error".to_string()))),
                    (
                        "error",
                        Rc::new(RObject::string("Unknown or cancelled job".to_string())),
                    ),
                ])),
            }
        }),
    );

    // llm_edit_sprite_cancel(job_id)
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "llm_edit_sprite_cancel",
        Box::new(move |_vm, args| {
            let job_id = arg_i32(args, 0, 0) as u64;
            if let Ok(mut map) = llm_sprite_jobs().lock() {
                map.remove(&job_id);
            }
            Ok(Rc::new(RObject::boolean(true)))
        }),
    );

    register_shape_api(vm, draw_state.clone(), surfaces.clone(), headless);

    if headless {
        let emoji_for_headless_print = emoji_atlas.clone();
        let font_for_headless_tw = bitmap_font.clone();
        let cfg_for_headless_tw = config.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "text_width",
            Box::new(move |_vm, args| {
                let text = args
                    .first()
                    .and_then(|v| String::try_from(v.as_ref()).ok())
                    .unwrap_or_default();
                let size = parse_measure_text_size_arg(
                    args,
                    1,
                    cfg_for_headless_tw.borrow().resolved_text_size(),
                );
                let w = font_for_headless_tw.measure_text_width(&text, size);
                Ok(Rc::new(RObject::integer(w as i64)))
            }),
        );
        let font_for_headless_th = bitmap_font.clone();
        let cfg_for_headless_th = config.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "text_height",
            Box::new(move |_vm, args| {
                let text = args
                    .first()
                    .and_then(|v| String::try_from(v.as_ref()).ok())
                    .unwrap_or_default();
                let size = parse_measure_text_size_arg(
                    args,
                    1,
                    cfg_for_headless_th.borrow().resolved_text_size(),
                );
                let h = font_for_headless_th.measure_text_height(&text, size);
                Ok(Rc::new(RObject::integer(h as i64)))
            }),
        );
        let state_for_headless_print = draw_state.clone();
        let surfs_for_headless_print = surfaces.clone();
        let font_for_headless_print = bitmap_font.clone();
        let cfg_for_headless_print = config.clone();
        let diag_for_headless_print = check_diagnostics.clone();
        let stats_for_headless_print = stats_collector.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "print_text",
            Box::new(move |_vm, args| {
                let state = *state_for_headless_print.borrow();
                if state.is_clip_empty() {
                    return Ok(Rc::new(RObject::nil()));
                }
                let x = arg_f32(args, 1, 0.0) - state.cam_x;
                let y = arg_f32(args, 2, 0.0) - state.cam_y;
                let col = arg_i32(args, 3, 7);
                let size = parse_text_size_arg(args, cfg_for_headless_print.borrow().resolved_text_size());
                let alpha = arg_alpha(args, 5);
                let align = arg_text_align(args, 6);
                let outline = arg_opt_i32(args, 7);
                let shadow = arg_opt_i32(args, 8);
                let _ = state.map_color(col);
                if let Some(first) = args.first()
                    && let Ok(text) = String::try_from(first.as_ref())
                {
                    let mut atlas = emoji_for_headless_print.borrow_mut();
                    for ch in text.chars() {
                        let cp = ch as u32;
                        if emoji::is_emoji_codepoint(cp) {
                            let _ = atlas.get_or_insert_8x8_by_cp(cp, false);
                        }
                    }
                    drop(atlas);
                    let emitted_to_surface = emit_text_to_pixel_if_active(
                        &surfs_for_headless_print,
                        &font_for_headless_print,
                        &text,
                        x,
                        y,
                        &state,
                        col,
                        size,
                        alpha,
                        align,
                        outline,
                        shadow,
                    );
                    if alpha > 0.0 && !emitted_to_surface {
                        stats_for_headless_print.borrow_mut().record_draw_op();
                        diag_for_headless_print.borrow_mut().check_print_text_overflow(
                            &font_for_headless_print,
                            &text,
                            x,
                            y,
                            size,
                            align,
                            &state,
                        );
                    }
                }
                Ok(Rc::new(RObject::nil()))
            }),
        );
        let banks_for_headless_blt = banks.clone();
        let state_for_headless_blt = draw_state.clone();
        let palettes_for_headless_blt = palettes.clone();
        let names_for_headless_blt = sprite_names.clone();
        let surfs_for_headless_blt = surfaces.clone();
        let diag_for_headless_blt = check_diagnostics.clone();
        let stats_for_headless_blt = stats_collector.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "blt",
            Box::new(move |_vm, args| {
                let mut state = *state_for_headless_blt.borrow();
                if state.is_clip_empty() {
                    return Ok(Rc::new(RObject::nil()));
                }
                stats_for_headless_blt.borrow_mut().record_draw_op();
                let x = arg_f32(args, 0, 0.0) - state.cam_x as f32;
                let y = arg_f32(args, 1, 0.0) - state.cam_y as f32;
                let (bank_id, offset_u, offset_v) = if let Some(arg_bank) = args.get(2) {
                    match &arg_bank.value {
                        RValue::Symbol(sym) => {
                            let s = &sym.name;
                            let clean = s.trim_start_matches(':');
                            let names_ref = names_for_headless_blt.borrow();
                            if let Some(ids) = names_ref.get(clean).or_else(|| names_ref.get(&format!(":{}", clean))) {
                                diag_for_headless_blt.borrow_mut().record_sprite_use(clean);
                                let slot_id = ids.first().copied().unwrap_or(0);
                                let sx = ((slot_id % 16) * 16) as f32;
                                let sy = ((slot_id / 16) * 16) as f32;
                                (0, sx, sy)
                            } else {
                                (0, 0.0, 0.0)
                            }
                        }
                        _ => (arg_i32(args, 2, 0), 0.0, 0.0),
                    }
                } else {
                    (0, 0.0, 0.0)
                };
                let u = arg_f32(args, 3, 0.0) + offset_u;
                let v = arg_f32(args, 4, 0.0) + offset_v;
                let raw_w = arg_f32(args, 5, 16.0);
                let raw_h = arg_f32(args, 6, 16.0);
                let rotate = arg_f32(args, 7, 0.0);
                let scale = arg_f32(args, 8, 1.0);
                let pal_arg = args.get(9);
                let alpha = arg_alpha(args, 10);

                if let Some(arg) = pal_arg && !arg.is_nil() {
                    let pid = match &arg.value {
                        RValue::Integer(v) => *v as i32,
                        RValue::Float(v) => *v as i32,
                        _ => 0,
                    };
                    if let Some(target_pal) = palettes_for_headless_blt.borrow().get(&pid) {
                        state.palette_rgba = *target_pal;
                    }
                }

                if raw_w == 0.0 || raw_h == 0.0 || scale <= 0.0 || alpha <= 0.0 {
                    return Ok(Rc::new(RObject::nil()));
                }
                let flip_x = raw_w < 0.0;
                let flip_y = raw_h < 0.0;
                let w = raw_w.abs();
                let h = raw_h.abs();
                if let Some(bank) = banks_for_headless_blt.borrow().get(&bank_id) {
                    if !emit_bank_rect_to_pixel_if_active(
                        &surfs_for_headless_blt,
                        bank,
                        &state,
                        x,
                        y,
                        u,
                        v,
                        w,
                        h,
                        flip_x,
                        flip_y,
                        rotate,
                        scale,
                        alpha,
                    ) {
                        if !state.is_default_palette() {
                            let _ = bank.apply_palette(&state.pal_map, state.palt_mask, &state.palette_rgba);
                        }
                        let _ = compute_sprite_draw_params(
                            w, h, x, y, flip_x, flip_y, rotate, scale,
                        );
                    }
                }
                Ok(Rc::new(RObject::nil()))
            }),
        );
        let banks_for_headless_update = banks.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "update_bank",
            Box::new(move |_vm, args| {
                let bank_id = arg_i32(args, 0, 0);
                if let Some(second) = args.get(1)
                    && let RValue::Array(ref ary_cell) = second.value
                {
                    let ary = ary_cell.borrow();
                    let mut pixels = Vec::with_capacity(ary.len());
                    for val in ary.iter() {
                        match &val.value {
                            RValue::Integer(c) if (0..=15).contains(c) => pixels.push(Some(*c as u8)),
                            _ => pixels.push(None),
                        }
                    }
                    let mut banks_mut = banks_for_headless_update.borrow_mut();
                    let bank = banks_mut.entry(bank_id).or_insert_with(|| BankData::new(bank_id));
                    bank.update_pixels(&pixels);
                    return Ok(Rc::new(RObject::boolean(true)));
                }
                Ok(Rc::new(RObject::boolean(false)))
            }),
        );
        let banks_for_headless_set_pixel = banks.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "set_bank_pixel",
            Box::new(move |_vm, args| {
                let bank_id = arg_i32(args, 0, 0);
                let x = arg_i32(args, 1, 0);
                let y = arg_i32(args, 2, 0);
                let col = match args.get(3).map(|v| &v.value) {
                    Some(RValue::Integer(c)) if (0..=15).contains(c) => Some(*c as u8),
                    _ => None,
                };
                if x >= 0 && x < BANK_WIDTH as i32 && y >= 0 && y < BANK_HEIGHT as i32 {
                    let mut banks_mut = banks_for_headless_set_pixel.borrow_mut();
                    let bank = banks_mut.entry(bank_id).or_insert_with(|| BankData::new(bank_id));
                    bank.set_pixel(x as usize, y as usize, col);
                    return Ok(Rc::new(RObject::boolean(true)));
                }
                Ok(Rc::new(RObject::boolean(false)))
            }),
        );
        let banks_for_headless_update_rect = banks.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "update_bank_rect",
            Box::new(move |_vm, args| {
                let bank_id = arg_i32(args, 0, 0);
                let x = arg_i32(args, 1, 0).max(0) as usize;
                let y = arg_i32(args, 2, 0).max(0) as usize;
                let w = arg_i32(args, 3, 32).max(1) as usize;
                let h = arg_i32(args, 4, 32).max(1) as usize;
                if let Some(sixth) = args.get(5)
                    && let RValue::Array(ref ary_cell) = sixth.value
                {
                    let ary = ary_cell.borrow();
                    let mut pixels = Vec::with_capacity(ary.len());
                    for val in ary.iter() {
                        match &val.value {
                            RValue::Integer(c) if (0..=15).contains(c) => pixels.push(Some(*c as u8)),
                            _ => pixels.push(None),
                        }
                    }
                    let mut banks_mut = banks_for_headless_update_rect.borrow_mut();
                    let bank = banks_mut.entry(bank_id).or_insert_with(|| BankData::new(bank_id));
                    bank.update_rect(x, y, w, h, &pixels);
                    return Ok(Rc::new(RObject::boolean(true)));
                }
                Ok(Rc::new(RObject::boolean(false)))
            }),
        );
        let banks_for_headless_get_rect = banks.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "get_bank_rect",
            Box::new(move |_vm, args| {
                let bank_id = arg_i32(args, 0, 0);
                let x = arg_i32(args, 1, 0).max(0) as usize;
                let y = arg_i32(args, 2, 0).max(0) as usize;
                let w = arg_i32(args, 3, 32).max(1) as usize;
                let h = arg_i32(args, 4, 32).max(1) as usize;
                let banks_ref = banks_for_headless_get_rect.borrow();
                let rect_pixels = if let Some(bank) = banks_ref.get(&bank_id) {
                    bank.get_rect(x, y, w, h)
                } else {
                    vec![None; w * h]
                };
                let ary: Vec<Rc<RObject>> = rect_pixels
                    .into_iter()
                    .map(|opt| match opt {
                        Some(c) => Rc::new(RObject::integer(c as i64)),
                        None => Rc::new(RObject::nil()),
                    })
                    .collect();
                Ok(Rc::new(RObject::array(ary)))
            }),
        );
        let banks_for_headless_get_pixel = banks.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "get_bank_pixel",
            Box::new(move |_vm, args| {
                let bank_id = arg_i32(args, 0, 0);
                let x = arg_i32(args, 1, 0);
                let y = arg_i32(args, 2, 0);
                if x >= 0 && x < BANK_WIDTH as i32 && y >= 0 && y < BANK_HEIGHT as i32 {
                    let banks_ref = banks_for_headless_get_pixel.borrow();
                    if let Some(bank) = banks_ref.get(&bank_id) {
                        if let Some(col) = bank.get_pixel(x as usize, y as usize) {
                            return Ok(Rc::new(RObject::integer(col as i64)));
                        }
                    }
                }
                Ok(Rc::new(RObject::nil()))
            }),
        );
        let banks_for_headless_get_pixels = banks.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "get_bank_pixels",
            Box::new(move |_vm, args| {
                let bank_id = arg_i32(args, 0, 0);
                let banks_ref = banks_for_headless_get_pixels.borrow();
                let pixels = if let Some(bank) = banks_ref.get(&bank_id) {
                    bank.get_pixels()
                } else {
                    vec![None; BANK_PIXELS]
                };
                let ary: Vec<Rc<RObject>> = pixels
                    .into_iter()
                    .map(|opt| match opt {
                        Some(c) => Rc::new(RObject::integer(c as i64)),
                        None => Rc::new(RObject::nil()),
                    })
                    .collect();
                Ok(Rc::new(RObject::array(ary)))
            }),
        );
        // spr_id(name, frame = 0, loop = true)
        let names_for_headless_spr_id = sprite_names.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "spr_id",
            Box::new(move |_vm, args| {
                let first = args.first();
                let frame_f64 = if args.len() >= 2 {
                    match args[1].value {
                        RValue::Integer(n) => n as f64,
                        RValue::Float(f) => f,
                        _ => 0.0,
                    }
                } else {
                    0.0
                };
                let loop_flag = if args.len() >= 3 {
                    match args[2].value {
                        RValue::Bool(b) => b,
                        _ => true,
                    }
                } else {
                    true
                };

                let names_ref = names_for_headless_spr_id.borrow();

                if let Some(arg) = first {
                    if let RValue::Integer(n) = arg.value {
                        return Ok(Rc::new(RObject::integer(n)));
                    }
                    if let RValue::Float(f) = arg.value {
                        return Ok(Rc::new(RObject::integer(f as i64)));
                    }

                    let name_str = match &arg.value {
                        RValue::Symbol(sym) => Some(sym.name.to_string()),
                        RValue::String(_, _) => String::try_from(arg.as_ref()).ok(),
                        _ => None,
                    };

                    if let Some(s) = name_str {
                        let clean = s.trim_start_matches(':');
                        if let Some(ids) = names_ref.get(clean).or_else(|| names_ref.get(&format!(":{}", clean))) {
                            if !ids.is_empty() {
                                let count = ids.len() as i64;
                                let frame_int = frame_f64 as i64;
                                let idx = if loop_flag {
                                    frame_int.rem_euclid(count) as usize
                                } else {
                                    frame_int.clamp(0, count - 1) as usize
                                };
                                return Ok(Rc::new(RObject::integer(ids[idx] as i64)));
                            }
                        }
                    }
                }

                Ok(Rc::new(RObject::integer(0)))
            }),
        );

        let banks_for_headless_spr = banks.clone();
        let act_spr_for_headless = active_spr_bank.clone();
        let sprites_for_headless = sprites.clone();
        let emoji_for_headless = emoji_atlas.clone();
        let state_for_headless_spr = draw_state.clone();
        let cfg_for_headless_spr = config.clone();
        let names_for_headless_spr = sprite_names.clone();
        let palettes_for_headless_spr = palettes.clone();
        let surfs_for_headless_spr = surfaces.clone();
        let diag_for_headless_spr = check_diagnostics.clone();
        let stats_for_headless_spr = stats_collector.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "spr",
            Box::new(move |_vm, args| {
                let mut state = *state_for_headless_spr.borrow();
                if state.is_clip_empty() {
                    return Ok(Rc::new(RObject::nil()));
                }
                let default_scale = cfg_for_headless_spr.borrow().sprite_scale;
                let x = arg_f32(args, 1, 0.0) - state.cam_x as f32;
                let y = arg_f32(args, 2, 0.0) - state.cam_y as f32;
                let flip_x = arg_bool(args, 3, false);
                let pal_override = arg_opt_i32(args, 4);
                let rotate = arg_f32(args, 5, 0.0);
                let scale = arg_f32(args, 6, default_scale);
                let alpha = arg_alpha(args, 7);
                let flip_y = false;

                if alpha <= 0.0 {
                    return Ok(Rc::new(RObject::nil()));
                }
                stats_for_headless_spr.borrow_mut().record_spr();

                if let Some(pid) = pal_override {
                    if let Some(target_pal) = palettes_for_headless_spr.borrow().get(&pid) {
                        state.palette_rgba = *target_pal;
                    }
                }

                if let Some(first) = args.first() {
                    if let RValue::Array(_) = first.value {
                        return Ok(Rc::new(RObject::nil()));
                    }
                    if matches!(first.value, RValue::String(_, _)) {
                        if let Ok(s) = String::try_from(first.as_ref()) {
                            let clean = s.trim_start_matches(':');
                            let names_ref = names_for_headless_spr.borrow();
                            if let Some(ids) = names_ref.get(clean).or_else(|| names_ref.get(&format!(":{}", clean))) {
                                diag_for_headless_spr.borrow_mut().record_sprite_use(clean);
                                let id = ids.first().copied().unwrap_or(0);
                                let cur_bank_id = *act_spr_for_headless.borrow();
                                let banks_ref = banks_for_headless_spr.borrow();
                                let sprites_ref = sprites_for_headless.borrow();
                                let (draw_w, draw_h) = if let Some(sp) = sprites_ref.get(&id) {
                                    (sp.width as f32, sp.height as f32)
                                } else {
                                    (16.0, 16.0)
                                };
                                if let Some(bank) = banks_ref.get(&cur_bank_id)
                                    && (cur_bank_id != 0 || (0..=255).contains(&id))
                                {
                                    let cols = (bank.sheet_width / 16).max(1) as i32;
                                    let u = ((id % cols) * 16) as f32;
                                    let v = ((id / cols) * 16) as f32;
                                    let _ = emit_bank_rect_to_pixel_if_active(&surfs_for_headless_spr, bank, &state, x, y, u, v, draw_w, draw_h, flip_x, flip_y, rotate, scale, alpha);
                                } else if let Some(sp) = sprites_ref.get(&id) {
                                    let _ = emit_sprite_to_pixel_if_active(&surfs_for_headless_spr, sp, &state, x, y, flip_x, flip_y, rotate, scale, alpha);
                                }
                                let _ = compute_sprite_draw_params(draw_w, draw_h, x, y, flip_x, flip_y, rotate, scale);
                                return Ok(Rc::new(RObject::nil()));
                            }
                            if let Some(sp) = emoji_for_headless.borrow_mut().get_or_insert(&s, false) {
                                if !emit_sprite_to_pixel_if_active(&surfs_for_headless_spr, sp, &state, x, y, flip_x, flip_y, rotate, scale, alpha) {
                                    if !state.is_default_palette() {
                                        let _ = sp.apply_palette(&state.pal_map, state.palt_mask, &state.palette_rgba);
                                    }
                                    let _ = compute_sprite_draw_params(
                                        sp.width as f32,
                                        sp.height as f32,
                                        x,
                                        y,
                                        flip_x,
                                        flip_y,
                                        rotate,
                                        scale,
                                    );
                                }
                            }
                        }
                        return Ok(Rc::new(RObject::nil()));
                    }
                }

                let id = if let Some(first) = args.first() {
                    if let RValue::Symbol(sym) = &first.value {
                        let clean = sym.name.trim_start_matches(':');
                        if names_for_headless_spr.borrow().contains_key(clean) {
                            diag_for_headless_spr.borrow_mut().record_sprite_use(clean);
                        }
                    }
                    resolve_sprite_arg(first, &names_for_headless_spr.borrow()).unwrap_or(0)
                } else {
                    0
                };
                let cur_bank_id = *act_spr_for_headless.borrow();
                let banks_ref = banks_for_headless_spr.borrow();
                let sprites_ref = sprites_for_headless.borrow();
                let (draw_w, draw_h) = if let Some(sp) = sprites_ref.get(&id) {
                    (sp.width as f32, sp.height as f32)
                } else {
                    (16.0, 16.0)
                };

                if let Some(bank) = banks_ref.get(&cur_bank_id)
                    && (cur_bank_id != 0 || (0..=255).contains(&id))
                {
                    let cols = (bank.sheet_width / 16).max(1) as i32;
                    let u = ((id % cols) * 16) as f32;
                    let v = ((id / cols) * 16) as f32;
                    if !emit_bank_rect_to_pixel_if_active(&surfs_for_headless_spr, bank, &state, x, y, u, v, draw_w, draw_h, flip_x, flip_y, rotate, scale, alpha) {
                        if !state.is_default_palette() {
                            let _ = bank.apply_palette(&state.pal_map, state.palt_mask, &state.palette_rgba);
                        }
                        let _ = compute_sprite_draw_params(
                            draw_w,
                            draw_h,
                            x,
                            y,
                            flip_x,
                            flip_y,
                            rotate,
                            scale,
                        );
                    }
                } else if let Some(sp) = sprites_ref.get(&id) {
                    if !emit_sprite_to_pixel_if_active(&surfs_for_headless_spr, sp, &state, x, y, flip_x, flip_y, rotate, scale, alpha) {
                        if !state.is_default_palette() {
                            let _ = sp.apply_palette(&state.pal_map, state.palt_mask, &state.palette_rgba);
                        }
                        let _ = compute_sprite_draw_params(
                            sp.width as f32,
                            sp.height as f32,
                            x,
                            y,
                            flip_x,
                            flip_y,
                            rotate,
                            scale,
                        );
                    }
                }
                Ok(Rc::new(RObject::nil()))
            }),
        );

        // spr_ext(id, x = 0, y = 0, rot = 0, scale_x = 1.0, scale_y = nil, flip_x = false, flip_y = false, pal = nil, alpha = 1.0)
        for name in ["spr_ext", "spr_ex", "spr_rot"] {
            let names_for_ext = sprite_names.clone();
            let sprites_for_ext = sprites.clone();
            let state_for_ext = draw_state.clone();
            let palettes_for_ext = palettes.clone();
            let emoji_for_ext = emoji_atlas.clone();
            mrb_define_cmethod(
                vm,
                obj_class.clone(),
                name,
                Box::new(move |_vm, args| {
                    let mut state = *state_for_ext.borrow();
                    if state.is_clip_empty() {
                        return Ok(Rc::new(RObject::nil()));
                    }
                    let x = arg_f32(args, 1, 0.0) - state.cam_x as f32;
                    let y = arg_f32(args, 2, 0.0) - state.cam_y as f32;
                    let rot = arg_f32(args, 3, 0.0);
                    let scale_x = arg_f32(args, 4, 1.0);
                    let scale_y = if args.len() >= 6 && !args[5].is_nil() {
                        arg_f32(args, 5, scale_x)
                    } else {
                        scale_x
                    };
                    let flip_x = arg_bool(args, 6, false);
                    let flip_y = arg_bool(args, 7, false);
                    let pal_arg = args.get(8);
                    let alpha = arg_alpha(args, 9);
                    if alpha <= 0.0 {
                        return Ok(Rc::new(RObject::nil()));
                    }

                    if let Some(arg) = pal_arg && !arg.is_nil() {
                        let pid = match &arg.value {
                            RValue::Integer(v) => *v as i32,
                            RValue::Float(v) => *v as i32,
                            _ => 0,
                        };
                        if let Some(target_pal) = palettes_for_ext.borrow().get(&pid) {
                            state.palette_rgba = *target_pal;
                        }
                    }

                    if let Some(first) = args.first() {
                        if matches!(first.value, RValue::String(_, _)) {
                            if let Ok(s) = String::try_from(first.as_ref()) {
                                let clean = s.trim_start_matches(':');
                                let names_ref = names_for_ext.borrow();
                                if let Some(ids) = names_ref.get(clean).or_else(|| names_ref.get(&format!(":{}", clean))) {
                                    let id = ids.first().copied().unwrap_or(0);
                                    let sprites_ref = sprites_for_ext.borrow();
                                    let (draw_w, draw_h) = if let Some(sp) = sprites_ref.get(&id) {
                                        (sp.width as f32, sp.height as f32)
                                    } else {
                                        (16.0, 16.0)
                                    };
                                    let _ = compute_sprite_draw_params_ext(draw_w, draw_h, x, y, flip_x, flip_y, rot, scale_x, scale_y);
                                    return Ok(Rc::new(RObject::nil()));
                                }
                                if let Some(sp) = emoji_for_ext.borrow_mut().get_or_insert(&s, false) {
                                    let _ = compute_sprite_draw_params_ext(sp.width as f32, sp.height as f32, x, y, flip_x, flip_y, rot, scale_x, scale_y);
                                }
                            }
                            return Ok(Rc::new(RObject::nil()));
                        }
                    }

                    let id = if let Some(first) = args.first() {
                        resolve_sprite_arg(first, &names_for_ext.borrow()).unwrap_or(0)
                    } else {
                        0
                    };
                    let sprites_ref = sprites_for_ext.borrow();
                    let (draw_w, draw_h) = if let Some(sp) = sprites_ref.get(&id) {
                        (sp.width as f32, sp.height as f32)
                    } else {
                        (16.0, 16.0)
                    };
                    let _ = compute_sprite_draw_params_ext(draw_w, draw_h, x, y, flip_x, flip_y, rot, scale_x, scale_y);
                    Ok(Rc::new(RObject::nil()))
                }),
            );
        }

        // spr_clip(id, x, y, u, v, w, h, flip_x = false, flip_y = false, pal = nil, alpha = 1.0)
        let names_for_headless_clip = sprite_names.clone();
        let state_for_headless_clip = draw_state.clone();
        let palettes_for_headless_clip = palettes.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "spr_clip",
            Box::new(move |_vm, args| {
                let mut state = *state_for_headless_clip.borrow();
                if state.is_clip_empty() {
                    return Ok(Rc::new(RObject::nil()));
                }
                let id = if let Some(first) = args.first() {
                    resolve_sprite_arg(first, &names_for_headless_clip.borrow()).unwrap_or(0)
                } else {
                    0
                };
                let x = arg_f32(args, 1, 0.0) - state.cam_x as f32;
                let y = arg_f32(args, 2, 0.0) - state.cam_y as f32;
                let _u = arg_f32(args, 3, 0.0);
                let _v = arg_f32(args, 4, 0.0);
                let w = arg_f32(args, 5, 16.0);
                let h = arg_f32(args, 6, 16.0);
                let flip_x = arg_bool(args, 7, false);
                let flip_y = arg_bool(args, 8, false);
                let pal_arg = args.get(9);
                let alpha = arg_alpha(args, 10);
                if alpha <= 0.0 {
                    return Ok(Rc::new(RObject::nil()));
                }

                if let Some(arg) = pal_arg && !arg.is_nil() {
                    let pid = match &arg.value {
                        RValue::Integer(v) => *v as i32,
                        RValue::Float(v) => *v as i32,
                        _ => 0,
                    };
                    if let Some(target_pal) = palettes_for_headless_clip.borrow().get(&pid) {
                        state.palette_rgba = *target_pal;
                    }
                }
                let _ = compute_sprite_draw_params(w, h, x, y, flip_x, flip_y, 0.0, 1.0);
                let _ = id;
                Ok(Rc::new(RObject::nil()))
            }),
        );

        // bg(id, x = 0, y = 0, opts = {}): 高解像度背景描画 (ヘッドレス用)
        let bgs_for_headless_bg = bgs.clone();
        let sprites_for_headless_bg = sprites.clone();
        let names_for_headless_bg = sprite_names.clone();
        let state_for_headless_bg = draw_state.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "bg",
            Box::new(move |vm, args| {
                let state = *state_for_headless_bg.borrow();
                let _opts = parse_bg_draw_options(vm, args, &state.palette_rgba);
                if let Some(first) = args.first()
                    && let Some(key) = resolve_bg_key(first)
                {
                    let mut bgs_mut = bgs_for_headless_bg.borrow_mut();
                    if !bgs_mut.contains_key(&key) {
                        if let Some(preset) = bg::generate_preset_bg(&key) {
                            bgs_mut.insert(key, preset);
                        } else if let Some(id) = resolve_sprite_arg(first, &names_for_headless_bg.borrow()) {
                            let _ = sprites_for_headless_bg.borrow().get(&id);
                        }
                    }
                }
                Ok(Rc::new(RObject::nil()))
            }),
        );
        let banks_for_headless_map = banks.clone();
        let act_map_for_headless = active_map_bank.clone();
        let sprites_for_headless_map = sprites.clone();
        let store_for_headless_map = tilemap_store.clone();
        let state_for_headless_map = draw_state.clone();
        let cfg_for_headless_map = config.clone();
        let surfs_for_headless_map = surfaces.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "map",
            Box::new(move |_vm, args| {
                let parsed = {
                    let st = store_for_headless_map.borrow();
                    parse_map_draw_args(args, &st, *act_map_for_headless.borrow())?
                };
                let state = *state_for_headless_map.borrow();
                if state.is_clip_empty() || parsed.cel_w <= 0 || parsed.cel_h <= 0 {
                    return Ok(Rc::new(RObject::nil()));
                }
                let cfg = cfg_for_headless_map.borrow();
                let sp_scale = cfg.sprite_scale;
                let sw = cfg.screen_width as f32;
                let sh = cfg.screen_height as f32;
                let tmap = parsed.tilemap.borrow();
                let banks_ref = banks_for_headless_map.borrow();
                let bank_opt = banks_ref.get(&parsed.target_bank_id);
                let sprites_ref = sprites_for_headless_map.borrow();
                let step = (SPRITE_SIZE as f32 * sp_scale) as i32;
                let tile_size_scaled = SPRITE_SIZE as f32 * sp_scale;
                let (dx0, dx1, dy0, dy1) = compute_visible_map_range(
                    parsed.cel_w,
                    parsed.cel_h,
                    parsed.sx,
                    parsed.sy,
                    step,
                    tile_size_scaled,
                    state.cam_x,
                    state.cam_y,
                    sw,
                    sh,
                );
                for dy in dy0..dy1 {
                    for dx in dx0..dx1 {
                        let tile_id = tmap.get(parsed.cel_x + dx, parsed.cel_y + dy);
                        if tile_id < 0 {
                            continue;
                        }
                        let draw_x = (parsed.sx + dx * step) as f32 - state.cam_x;
                        let draw_y = (parsed.sy + dy * step) as f32 - state.cam_y;
                        if draw_x + tile_size_scaled <= 0.0
                            || draw_x >= sw
                            || draw_y + tile_size_scaled <= 0.0
                            || draw_y >= sh
                        {
                            continue;
                        }
                        if let Some(bank) = bank_opt {
                            let cols = (bank.sheet_width / 16).max(1) as i32;
                            let u = ((tile_id % cols) * 16) as f32;
                            let v = ((tile_id / cols) * 16) as f32;
                            if !emit_bank_rect_to_pixel_if_active(&surfs_for_headless_map, bank, &state, draw_x, draw_y, u, v, 16.0, 16.0, false, false, 0.0, sp_scale, 1.0) {
                                if !state.is_default_palette() {
                                    let _ = bank.apply_palette(&state.pal_map, state.palt_mask, &state.palette_rgba);
                                }
                                let _ = compute_sprite_draw_params(
                                    16.0,
                                    16.0,
                                    draw_x,
                                    draw_y,
                                    false,
                                    false,
                                    0.0,
                                    sp_scale,
                                );
                            }
                        } else if let Some(sp) = sprites_ref.get(&tile_id) {
                            if !emit_sprite_to_pixel_if_active(&surfs_for_headless_map, sp, &state, draw_x, draw_y, false, false, 0.0, sp_scale, 1.0) {
                                if !state.is_default_palette() {
                                    let _ = sp.apply_palette(&state.pal_map, state.palt_mask, &state.palette_rgba);
                                }
                                let _ = compute_sprite_draw_params(
                                    sp.width as f32,
                                    sp.height as f32,
                                    draw_x,
                                    draw_y,
                                    false,
                                    false,
                                    0.0,
                                    sp_scale,
                                );
                            }
                        }
                    }
                }
                Ok(Rc::new(RObject::nil()))
            }),
        );
        let input_state_for_btn = input_state.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "btn",
            Box::new(move |_vm, args| {
                let btn = parse_button_arg(args, 0)?;
                let player = arg_i32(args, 1, 0);
                let pressed = if player < 0 {
                    false
                } else {
                    let st = input_state_for_btn.borrow();
                    if st.override_enabled {
                        st.is_down_for_player(btn, player as usize)
                    } else {
                        false
                    }
                };
                Ok(Rc::new(RObject::boolean(pressed)))
            }),
        );
        let input_state_for_btnp = input_state.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "btnp",
            Box::new(move |_vm, args| {
                let btn = parse_button_arg(args, 0)?;
                let player = arg_i32(args, 1, 0);
                let pressed = if player < 0 {
                    false
                } else {
                    let st = input_state_for_btnp.borrow();
                    if st.override_enabled {
                        st.is_pressed_for_player(btn, player as usize)
                    } else {
                        false
                    }
                };
                Ok(Rc::new(RObject::boolean(pressed)))
            }),
        );
        let input_state_for_gp_cnt = input_state.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "gamepad_count",
            Box::new(move |_vm, _args| {
                let cnt = input_state_for_gp_cnt.borrow().gamepad.borrow().connected_count();
                Ok(Rc::new(RObject::integer(cnt as i64)))
            }),
        );
        let input_for_headless_mx = input_state.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "mouse_x",
            Box::new(move |_vm, _args| {
                let mx = input_for_headless_mx
                    .borrow()
                    .mouse_override
                    .map(|(x, _)| x as i64)
                    .unwrap_or(0);
                Ok(Rc::new(RObject::integer(mx)))
            }),
        );
        let input_for_headless_my = input_state.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "mouse_y",
            Box::new(move |_vm, _args| {
                let my = input_for_headless_my
                    .borrow()
                    .mouse_override
                    .map(|(_, y)| y as i64)
                    .unwrap_or(0);
                Ok(Rc::new(RObject::integer(my)))
            }),
        );
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "mouse_wheel",
            Box::new(|_vm, _args| Ok(Rc::new(RObject::float(0.0)))),
        );
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "show_mouse",
            Box::new(|_vm, args| {
                let _ = arg_bool(args, 0, true);
                Ok(Rc::new(RObject::nil()))
            }),
        );
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "show_cursor",
            Box::new(|_vm, args| {
                let _ = arg_bool(args, 0, true);
                Ok(Rc::new(RObject::nil()))
            }),
        );
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "fps",
            Box::new(|_vm, _args| Ok(Rc::new(RObject::integer(60)))),
        );
        let banks_for_headless_bank_size = banks.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "bank_size",
            Box::new(move |_vm, args| {
                let bank_id = arg_i32(args, 0, 0);
                let banks_ref = banks_for_headless_bank_size.borrow();
                let (w, h) = if let Some(bank) = banks_ref.get(&bank_id) {
                    (bank.sheet_width as i64, bank.sheet_height as i64)
                } else {
                    (BANK_WIDTH as i64, BANK_HEIGHT as i64)
                };
                Ok(Rc::new(RObject::array(vec![
                    Rc::new(RObject::integer(w)),
                    Rc::new(RObject::integer(h)),
                ])))
            }),
        );
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            "draw_sprite_data",
            Box::new(|_vm, _args| Ok(Rc::new(RObject::nil()))),
        );
        mrb_define_cmethod(
            vm,
            obj_class,
            "spr_data",
            Box::new(|_vm, _args| Ok(Rc::new(RObject::nil()))),
        );
        return;
    }

    // blt(x, y, bank, u, v, w, h, rotate = 0, scale = 1.0, pal = nil, alpha = 1.0): ピクセル矩形転送
    let banks_for_blt = banks.clone();
    let state_for_blt = draw_state.clone();
    let palettes_for_blt = palettes.clone();
    let names_for_blt = sprite_names.clone();
    let surfs_for_blt = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "blt",
        Box::new(move |_vm, args| {
            let mut state = *state_for_blt.borrow();
            if state.is_clip_empty() {
                return Ok(Rc::new(RObject::nil()));
            }
            let x = arg_f32(args, 0, 0.0) - state.cam_x as f32;
            let y = arg_f32(args, 1, 0.0) - state.cam_y as f32;
            let (bank_id, offset_u, offset_v) = if let Some(arg_bank) = args.get(2) {
                match &arg_bank.value {
                    RValue::Symbol(sym) => {
                        let s = &sym.name;
                        let clean = s.trim_start_matches(':');
                        let names_ref = names_for_blt.borrow();
                        if let Some(ids) = names_ref.get(clean).or_else(|| names_ref.get(&format!(":{}", clean))) {
                            let slot_id = ids.first().copied().unwrap_or(0);
                            let sx = ((slot_id % 16) * 16) as f32;
                            let sy = ((slot_id / 16) * 16) as f32;
                            (0, sx, sy)
                        } else {
                            (0, 0.0, 0.0)
                        }
                    }
                    _ => (arg_i32(args, 2, 0), 0.0, 0.0),
                }
            } else {
                (0, 0.0, 0.0)
            };
            let u = arg_f32(args, 3, 0.0) + offset_u;
            let v = arg_f32(args, 4, 0.0) + offset_v;
            let raw_w = arg_f32(args, 5, 16.0);
            let raw_h = arg_f32(args, 6, 16.0);
            let rotate = arg_f32(args, 7, 0.0);
            let scale = arg_f32(args, 8, 1.0);
            let pal_arg = args.get(9);
            let alpha = arg_alpha(args, 10);

            if let Some(arg) = pal_arg && !arg.is_nil() {
                let pid = match &arg.value {
                    RValue::Integer(v) => *v as i32,
                    RValue::Float(v) => *v as i32,
                    _ => 0,
                };
                if let Some(target_pal) = palettes_for_blt.borrow().get(&pid) {
                    state.palette_rgba = *target_pal;
                }
            }

            if raw_w == 0.0 || raw_h == 0.0 || scale <= 0.0 || alpha <= 0.0 {
                return Ok(Rc::new(RObject::nil()));
            }

            let flip_x = raw_w < 0.0;
            let flip_y = raw_h < 0.0;
            let w = raw_w.abs();
            let h = raw_h.abs();

            let banks_ref = banks_for_blt.borrow();
            if let Some(bank) = banks_ref.get(&bank_id)
                && !emit_bank_rect_to_pixel_if_active(
                    &surfs_for_blt,
                    bank,
                    &state,
                    x,
                    y,
                    u,
                    v,
                    w,
                    h,
                    flip_x,
                    flip_y,
                    rotate,
                    scale,
                    alpha,
                )
            {
                draw_bank_rect(
                    bank,
                    &state,
                    x,
                    y,
                    u,
                    v,
                    w,
                    h,
                    flip_x,
                    flip_y,
                    rotate,
                    scale,
                    alpha,
                );
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // update_bank(bank_id, pixels): ランタイム内のバンクデータを更新し、テクスチャを再構築
    let banks_for_update = banks.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "update_bank",
        Box::new(move |_vm, args| {
            let bank_id = arg_i32(args, 0, 0);
            if let Some(second) = args.get(1)
                && let RValue::Array(ref ary_cell) = second.value
            {
                let ary = ary_cell.borrow();
                let mut pixels = Vec::with_capacity(ary.len());
                for val in ary.iter() {
                    match &val.value {
                        RValue::Integer(c) if (0..=15).contains(c) => pixels.push(Some(*c as u8)),
                        _ => pixels.push(None),
                    }
                }
                let mut banks_mut = banks_for_update.borrow_mut();
                let bank = banks_mut.entry(bank_id).or_insert_with(|| BankData::new(bank_id));
                bank.update_pixels(&pixels);
                return Ok(Rc::new(RObject::boolean(true)));
            }
            Ok(Rc::new(RObject::boolean(false)))
        }),
    );

    // set_bank_pixel(bank_id, x, y, col): 1ピクセルを即座に更新 (描画時に自動テクスチャ更新)
    let banks_for_set_pixel = banks.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "set_bank_pixel",
        Box::new(move |_vm, args| {
            let bank_id = arg_i32(args, 0, 0);
            let x = arg_i32(args, 1, 0);
            let y = arg_i32(args, 2, 0);
            let col = match args.get(3).map(|v| &v.value) {
                Some(RValue::Integer(c)) if (0..=15).contains(c) => Some(*c as u8),
                _ => None,
            };
            if x >= 0 && x < BANK_WIDTH as i32 && y >= 0 && y < BANK_HEIGHT as i32 {
                let mut banks_mut = banks_for_set_pixel.borrow_mut();
                let bank = banks_mut.entry(bank_id).or_insert_with(|| BankData::new(bank_id));
                bank.set_pixel(x as usize, y as usize, col);
                return Ok(Rc::new(RObject::boolean(true)));
            }
            Ok(Rc::new(RObject::boolean(false)))
        }),
    );

    // update_bank_rect(bank_id, x, y, w, h, pixels): 矩形領域ピクセル配列で部分更新 (描画時に自動テクスチャ更新)
    let banks_for_update_rect = banks.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "update_bank_rect",
        Box::new(move |_vm, args| {
            let bank_id = arg_i32(args, 0, 0);
            let x = arg_i32(args, 1, 0).max(0) as usize;
            let y = arg_i32(args, 2, 0).max(0) as usize;
            let w = arg_i32(args, 3, 32).max(1) as usize;
            let h = arg_i32(args, 4, 32).max(1) as usize;
            if let Some(sixth) = args.get(5)
                && let RValue::Array(ref ary_cell) = sixth.value
            {
                let ary = ary_cell.borrow();
                let mut pixels = Vec::with_capacity(ary.len());
                for val in ary.iter() {
                    match &val.value {
                        RValue::Integer(c) if (0..=15).contains(c) => pixels.push(Some(*c as u8)),
                        _ => pixels.push(None),
                    }
                }
                let mut banks_mut = banks_for_update_rect.borrow_mut();
                let bank = banks_mut.entry(bank_id).or_insert_with(|| BankData::new(bank_id));
                bank.update_rect(x, y, w, h, &pixels);
                return Ok(Rc::new(RObject::boolean(true)));
            }
            Ok(Rc::new(RObject::boolean(false)))
        }),
    );

    // get_bank_rect(bank_id, x, y, w, h): 矩形領域のピクセル配列を取得 ([Option<u8>])
    let banks_for_get_rect = banks.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "get_bank_rect",
        Box::new(move |_vm, args| {
            let bank_id = arg_i32(args, 0, 0);
            let x = arg_i32(args, 1, 0).max(0) as usize;
            let y = arg_i32(args, 2, 0).max(0) as usize;
            let w = arg_i32(args, 3, 32).max(1) as usize;
            let h = arg_i32(args, 4, 32).max(1) as usize;
            let banks_ref = banks_for_get_rect.borrow();
            let rect_pixels = if let Some(bank) = banks_ref.get(&bank_id) {
                bank.get_rect(x, y, w, h)
            } else {
                vec![None; w * h]
            };
            let ary: Vec<Rc<RObject>> = rect_pixels
                .into_iter()
                .map(|opt| match opt {
                    Some(c) => Rc::new(RObject::integer(c as i64)),
                    None => Rc::new(RObject::nil()),
                })
                .collect();
            Ok(Rc::new(RObject::array(ary)))
        }),
    );

    // get_bank_pixel(bank_id, x, y): 1ピクセルのカラー番号 (0..15 または nil) を取得
    let banks_for_get_pixel = banks.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "get_bank_pixel",
        Box::new(move |_vm, args| {
            let bank_id = arg_i32(args, 0, 0);
            let x = arg_i32(args, 1, 0);
            let y = arg_i32(args, 2, 0);
            if x >= 0 && x < BANK_WIDTH as i32 && y >= 0 && y < BANK_HEIGHT as i32 {
                let banks_ref = banks_for_get_pixel.borrow();
                if let Some(bank) = banks_ref.get(&bank_id) {
                    if let Some(col) = bank.get_pixel(x as usize, y as usize) {
                        return Ok(Rc::new(RObject::integer(col as i64)));
                    }
                }
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // get_bank_pixels(bank_id): 256x256 の全ピクセル配列 (65536要素) を取得
    let banks_for_get_pixels = banks.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "get_bank_pixels",
        Box::new(move |_vm, args| {
            let bank_id = arg_i32(args, 0, 0);
            let banks_ref = banks_for_get_pixels.borrow();
            let pixels = if let Some(bank) = banks_ref.get(&bank_id) {
                bank.get_pixels()
            } else {
                vec![None; BANK_PIXELS]
            };
            let ary: Vec<Rc<RObject>> = pixels
                .into_iter()
                .map(|opt| match opt {
                    Some(c) => Rc::new(RObject::integer(c as i64)),
                    None => Rc::new(RObject::nil()),
                })
                .collect();
            Ok(Rc::new(RObject::array(ary)))
        }),
    );

    // spr_id(name, frame = 0, loop = true)
    let names_for_spr_id = sprite_names.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "spr_id",
        Box::new(move |_vm, args| {
            let first = args.first();
            let frame_f64 = if args.len() >= 2 {
                match args[1].value {
                    RValue::Integer(n) => n as f64,
                    RValue::Float(f) => f,
                    _ => 0.0,
                }
            } else {
                0.0
            };
            let loop_flag = if args.len() >= 3 {
                match args[2].value {
                    RValue::Bool(b) => b,
                    _ => true,
                }
            } else {
                true
            };

            let names_ref = names_for_spr_id.borrow();

            if let Some(arg) = first {
                if let RValue::Integer(n) = arg.value {
                    return Ok(Rc::new(RObject::integer(n)));
                }
                if let RValue::Float(f) = arg.value {
                    return Ok(Rc::new(RObject::integer(f as i64)));
                }

                let name_str = match &arg.value {
                    RValue::Symbol(sym) => Some(sym.name.to_string()),
                    RValue::String(_, _) => String::try_from(arg.as_ref()).ok(),
                    _ => None,
                };

                if let Some(s) = name_str {
                    let clean = s.trim_start_matches(':');
                    if let Some(ids) = names_ref.get(clean).or_else(|| names_ref.get(&format!(":{}", clean))) {
                        if !ids.is_empty() {
                            let count = ids.len() as i64;
                            let frame_int = frame_f64 as i64;
                            let idx = if loop_flag {
                                frame_int.rem_euclid(count) as usize
                            } else {
                                frame_int.clamp(0, count - 1) as usize
                            };
                            return Ok(Rc::new(RObject::integer(ids[idx] as i64)));
                        }
                    }
                }
            }

            Ok(Rc::new(RObject::integer(0)))
        }),
    );

    // spr(id_or_emoji, x = 0, y = 0, flip_x = false, pal = nil) または互換形式
    let banks_for_spr = banks.clone();
    let act_spr_for_spr = active_spr_bank.clone();
    let sprites_for_spr = sprites.clone();
    let emoji_for_spr = emoji_atlas.clone();
    let state_for_spr = draw_state.clone();
    let cfg_for_spr = config.clone();
    let names_for_spr = sprite_names.clone();
    let palettes_for_spr = palettes.clone();
    let surfs_for_spr = surfaces.clone();
    // spr(id, x = 0, y = 0, flip_x = false, pal = nil, rotate = 0.0, scale = default_scale, alpha = 1.0)
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "spr",
        Box::new(move |_vm, args| {
            let mut state = *state_for_spr.borrow();
            if state.is_clip_empty() {
                return Ok(Rc::new(RObject::nil()));
            }
            let default_scale = cfg_for_spr.borrow().sprite_scale;
            let x = arg_f32(args, 1, 0.0) - state.cam_x as f32;
            let y = arg_f32(args, 2, 0.0) - state.cam_y as f32;
            let flip_x = arg_bool(args, 3, false);
            let pal_override = arg_opt_i32(args, 4);
            let rotate = arg_f32(args, 5, 0.0);
            let scale = arg_f32(args, 6, default_scale);
            let alpha = arg_alpha(args, 7);
            let flip_y = false;

            if alpha <= 0.0 {
                return Ok(Rc::new(RObject::nil()));
            }

            if let Some(pid) = pal_override {
                if let Some(target_pal) = palettes_for_spr.borrow().get(&pid) {
                    state.palette_rgba = *target_pal;
                }
            }

            if let Some(first) = args.first() {
                if let RValue::Array(ref ary_cell) = first.value {
                    let ary = ary_cell.borrow();
                    draw_pixel_data_direct(&ary, &state, x, y, flip_x, flip_y, scale, alpha);
                    return Ok(Rc::new(RObject::nil()));
                }
                if matches!(first.value, RValue::String(_, _)) {
                    if let Ok(s) = String::try_from(first.as_ref()) {
                        let clean = s.trim_start_matches(':');
                        let names_ref = names_for_spr.borrow();
                        if let Some(ids) = names_ref.get(clean).or_else(|| names_ref.get(&format!(":{}", clean))) {
                            let id = ids.first().copied().unwrap_or(0);
                            let cur_bank_id = *act_spr_for_spr.borrow();
                            let banks_ref = banks_for_spr.borrow();
                            let sprites_ref = sprites_for_spr.borrow();
                            let (draw_w, draw_h) = if let Some(sp) = sprites_ref.get(&id) {
                                (sp.width as f32, sp.height as f32)
                            } else {
                                (16.0, 16.0)
                            };
                            if let Some(bank) = banks_ref.get(&cur_bank_id) {
                                let cols = (bank.sheet_width / 16).max(1) as i32;
                                let u = ((id % cols) * 16) as f32;
                                let v = ((id / cols) * 16) as f32;
                                if !emit_bank_rect_to_pixel_if_active(&surfs_for_spr, bank, &state, x, y, u, v, draw_w, draw_h, flip_x, flip_y, rotate, scale, alpha) {
                                    draw_bank_rect(bank, &state, x, y, u, v, draw_w, draw_h, flip_x, flip_y, rotate, scale, alpha);
                                }
                            } else if let Some(sp) = sprites_ref.get(&id) {
                                if !emit_sprite_to_pixel_if_active(&surfs_for_spr, sp, &state, x, y, flip_x, flip_y, rotate, scale, alpha) {
                                    draw_sprite_transformed(sp, &state, x, y, flip_x, flip_y, rotate, scale, alpha);
                                }
                            }
                            return Ok(Rc::new(RObject::nil()));
                        }
                        let mut atlas_ref = emoji_for_spr.borrow_mut();
                        if let Some(sprite) = atlas_ref.get_or_insert(&s, true)
                            && !emit_sprite_to_pixel_if_active(&surfs_for_spr, sprite, &state, x, y, flip_x, flip_y, rotate, scale, alpha)
                        {
                            draw_sprite_transformed(sprite, &state, x, y, flip_x, flip_y, rotate, scale, alpha);
                        }
                    }
                    return Ok(Rc::new(RObject::nil()));
                }
            }

            let id = if let Some(first) = args.first() {
                resolve_sprite_arg(first, &names_for_spr.borrow()).unwrap_or(0)
            } else {
                0
            };
            let cur_bank_id = *act_spr_for_spr.borrow();
            let banks_ref = banks_for_spr.borrow();
            let sprites_ref = sprites_for_spr.borrow();
            let (draw_w, draw_h) = if let Some(sp) = sprites_ref.get(&id) {
                (sp.width as f32, sp.height as f32)
            } else {
                (16.0, 16.0)
            };

            if let Some(bank) = banks_ref.get(&cur_bank_id)
                && (cur_bank_id != 0 || (0..=255).contains(&id))
            {
                let cols = (bank.sheet_width / 16).max(1) as i32;
                let u = ((id % cols) * 16) as f32;
                let v = ((id / cols) * 16) as f32;
                if !emit_bank_rect_to_pixel_if_active(
                    &surfs_for_spr,
                    bank,
                    &state,
                    x,
                    y,
                    u,
                    v,
                    draw_w,
                    draw_h,
                    flip_x,
                    flip_y,
                    rotate,
                    scale,
                    alpha,
                ) {
                    draw_bank_rect(
                        bank,
                        &state,
                        x,
                        y,
                        u,
                        v,
                        draw_w,
                        draw_h,
                        flip_x,
                        flip_y,
                        rotate,
                        scale,
                        alpha,
                    );
                }
            } else if let Some(sprite) = sprites_ref.get(&id)
                && !emit_sprite_to_pixel_if_active(
                    &surfs_for_spr,
                    sprite,
                    &state,
                    x,
                    y,
                    flip_x,
                    flip_y,
                    rotate,
                    scale,
                    alpha,
                )
            {
                draw_sprite_transformed(sprite, &state, x, y, flip_x, flip_y, rotate, scale, alpha);
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // spr_ext(id, x = 0, y = 0, rot = 0, scale_x = 1.0, scale_y = nil, flip_x = false, flip_y = false, pal = nil, alpha = 1.0)
    for name in ["spr_ext", "spr_ex", "spr_rot"] {
        let names_for_ext = sprite_names.clone();
        let sprites_for_ext = sprites.clone();
        let banks_for_ext = banks.clone();
        let act_spr_for_ext = active_spr_bank.clone();
        let state_for_ext = draw_state.clone();
        let palettes_for_ext = palettes.clone();
        let emoji_for_ext = emoji_atlas.clone();
        mrb_define_cmethod(
            vm,
            obj_class.clone(),
            name,
            Box::new(move |_vm, args| {
                let mut state = *state_for_ext.borrow();
                if state.is_clip_empty() {
                    return Ok(Rc::new(RObject::nil()));
                }
                let x = arg_f32(args, 1, 0.0) - state.cam_x as f32;
                let y = arg_f32(args, 2, 0.0) - state.cam_y as f32;
                let rot = arg_f32(args, 3, 0.0);
                let scale_x = arg_f32(args, 4, 1.0);
                let scale_y = if args.len() >= 6 && !args[5].is_nil() {
                    arg_f32(args, 5, scale_x)
                } else {
                    scale_x
                };
                let flip_x = arg_bool(args, 6, false);
                let flip_y = arg_bool(args, 7, false);
                let pal_arg = args.get(8);
                let alpha = arg_alpha(args, 9);
                if alpha <= 0.0 {
                    return Ok(Rc::new(RObject::nil()));
                }

                if let Some(arg) = pal_arg && !arg.is_nil() {
                    let pid = match &arg.value {
                        RValue::Integer(v) => *v as i32,
                        RValue::Float(v) => *v as i32,
                        _ => 0,
                    };
                    if let Some(target_pal) = palettes_for_ext.borrow().get(&pid) {
                        state.palette_rgba = *target_pal;
                    }
                }

                if let Some(first) = args.first() {
                    if matches!(first.value, RValue::String(_, _)) {
                        if let Ok(s) = String::try_from(first.as_ref()) {
                            let clean = s.trim_start_matches(':');
                            let names_ref = names_for_ext.borrow();
                            if let Some(ids) = names_ref.get(clean).or_else(|| names_ref.get(&format!(":{}", clean))) {
                                let id = ids.first().copied().unwrap_or(0);
                                let cur_bank_id = *act_spr_for_ext.borrow();
                                let banks_ref = banks_for_ext.borrow();
                                let sprites_ref = sprites_for_ext.borrow();
                                let (draw_w, draw_h) = if let Some(sp) = sprites_ref.get(&id) {
                                    (sp.width as f32, sp.height as f32)
                                } else {
                                    (16.0, 16.0)
                                };
                                if let Some(bank) = banks_ref.get(&cur_bank_id) {
                                    let cols = (bank.sheet_width / 16).max(1) as i32;
                                    let u = ((id % cols) * 16) as f32;
                                    let v = ((id / cols) * 16) as f32;
                                    draw_bank_rect_ext(bank, &state, x, y, u, v, draw_w, draw_h, flip_x, flip_y, rot, scale_x, scale_y, alpha);
                                } else if let Some(sp) = sprites_ref.get(&id) {
                                    draw_sprite_transformed_ext(sp, &state, x, y, flip_x, flip_y, rot, scale_x, scale_y, alpha);
                                }
                                return Ok(Rc::new(RObject::nil()));
                            }
                            let mut atlas_ref = emoji_for_ext.borrow_mut();
                            if let Some(sp) = atlas_ref.get_or_insert(&s, true) {
                                draw_sprite_transformed_ext(sp, &state, x, y, flip_x, flip_y, rot, scale_x, scale_y, alpha);
                            }
                        }
                        return Ok(Rc::new(RObject::nil()));
                    }
                }

                let id = if let Some(first) = args.first() {
                    resolve_sprite_arg(first, &names_for_ext.borrow()).unwrap_or(0)
                } else {
                    0
                };
                let cur_bank_id = *act_spr_for_ext.borrow();
                let banks_ref = banks_for_ext.borrow();
                let sprites_ref = sprites_for_ext.borrow();
                let (draw_w, draw_h) = if let Some(sp) = sprites_ref.get(&id) {
                    (sp.width as f32, sp.height as f32)
                } else {
                    (16.0, 16.0)
                };

                if let Some(bank) = banks_ref.get(&cur_bank_id) {
                    let cols = (bank.sheet_width / 16).max(1) as i32;
                    let u = ((id % cols) * 16) as f32;
                    let v = ((id / cols) * 16) as f32;
                    draw_bank_rect_ext(bank, &state, x, y, u, v, draw_w, draw_h, flip_x, flip_y, rot, scale_x, scale_y, alpha);
                } else if let Some(sp) = sprites_ref.get(&id) {
                    draw_sprite_transformed_ext(sp, &state, x, y, flip_x, flip_y, rot, scale_x, scale_y, alpha);
                }
                Ok(Rc::new(RObject::nil()))
            }),
        );
    }

    // spr_clip(id, x, y, u, v, w, h, flip_x = false, flip_y = false, pal = nil, alpha = 1.0)
    let names_for_clip = sprite_names.clone();
    let banks_for_clip = banks.clone();
    let act_spr_for_clip = active_spr_bank.clone();
    let state_for_clip = draw_state.clone();
    let palettes_for_clip = palettes.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "spr_clip",
        Box::new(move |_vm, args| {
            let mut state = *state_for_clip.borrow();
            if state.is_clip_empty() {
                return Ok(Rc::new(RObject::nil()));
            }
            let id = if let Some(first) = args.first() {
                resolve_sprite_arg(first, &names_for_clip.borrow()).unwrap_or(0)
            } else {
                0
            };
            let x = arg_f32(args, 1, 0.0) - state.cam_x as f32;
            let y = arg_f32(args, 2, 0.0) - state.cam_y as f32;
            let u = arg_f32(args, 3, 0.0);
            let v = arg_f32(args, 4, 0.0);
            let w = arg_f32(args, 5, 16.0);
            let h = arg_f32(args, 6, 16.0);
            let flip_x = arg_bool(args, 7, false);
            let flip_y = arg_bool(args, 8, false);
            let pal_arg = args.get(9);
            let alpha = arg_alpha(args, 10);
            if alpha <= 0.0 {
                return Ok(Rc::new(RObject::nil()));
            }

            if let Some(arg) = pal_arg && !arg.is_nil() {
                let pid = match &arg.value {
                    RValue::Integer(v) => *v as i32,
                    RValue::Float(v) => *v as i32,
                    _ => 0,
                };
                if let Some(target_pal) = palettes_for_clip.borrow().get(&pid) {
                    state.palette_rgba = *target_pal;
                }
            }

            let cur_bank_id = *act_spr_for_clip.borrow();
            let banks_ref = banks_for_clip.borrow();
            if let Some(bank) = banks_ref.get(&cur_bank_id)
                && (cur_bank_id != 0 || (0..=255).contains(&id))
            {
                let cols = (bank.sheet_width / 16).max(1) as i32;
                let slot_u = ((id % cols) * 16) as f32;
                let slot_v = ((id / cols) * 16) as f32;
                draw_bank_rect(
                    bank,
                    &state,
                    x,
                    y,
                    slot_u + u,
                    slot_v + v,
                    w,
                    h,
                    flip_x,
                    flip_y,
                    0.0,
                    1.0,
                    alpha,
                );
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // bg(id, x = 0, y = 0, opts = {}): 高解像度背景描画 (プリセット / @BG / dim / tint / filter / scroll / loop / mirror 対応)
    let bgs_for_bg = bgs.clone();
    let names_for_bg = sprite_names.clone();
    let sprites_for_bg = sprites.clone();
    let state_for_bg = draw_state.clone();
    let cfg_for_bg = config.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "bg",
        Box::new(move |vm, args| {
            let state = *state_for_bg.borrow();
            if state.is_clip_empty() {
                return Ok(Rc::new(RObject::nil()));
            }
            let opts = parse_bg_draw_options(vm, args, &state.palette_rgba);
            let screen_w = cfg_for_bg.borrow().screen_width as f32;
            let screen_h = cfg_for_bg.borrow().screen_height as f32;
            let Some(first) = args.first() else {
                return Ok(Rc::new(RObject::nil()));
            };
            if let Some(key) = resolve_bg_key(first) {
                let mut bgs_mut = bgs_for_bg.borrow_mut();
                if !bgs_mut.contains_key(&key) {
                    if let Some(mut preset) = bg::generate_preset_bg(&key) {
                        preset.build_texture();
                        bgs_mut.insert(key.clone(), preset);
                    }
                }
                if let Some(bg_img) = bgs_mut.get_mut(&key) {
                    bg_img.build_texture();
                    if let Some(ref texture) = bg_img.texture {
                        draw_bg_texture(texture, bg_img.width, bg_img.height, screen_w, screen_h, &opts);
                    }
                    return Ok(Rc::new(RObject::nil()));
                }
            }
            // 後方互換フォールバック: @PNG によるスプライトID指定
            if let Some(id) = resolve_sprite_arg(first, &names_for_bg.borrow()) {
                let sprites_ref = sprites_for_bg.borrow();
                if let Some(sprite) = sprites_ref.get(&id)
                    && let Some(ref texture) = sprite.texture
                {
                    draw_bg_texture(texture, sprite.width, sprite.height, screen_w, screen_h, &opts);
                }
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // draw_sprite_data(pixels, x = 0, y = 0, scale = 1.0, flip_x = false, flip_y = false, alpha = 1.0): ピクセル配列ダイレクト描画
    let state_for_draw_sp_data = draw_state.clone();
    let cfg_for_draw_sp_data = config.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "draw_sprite_data",
        Box::new(move |_vm, args| {
            let state = *state_for_draw_sp_data.borrow();
            if state.is_clip_empty() {
                return Ok(Rc::new(RObject::nil()));
            }
            let default_scale = cfg_for_draw_sp_data.borrow().sprite_scale;
            let x = arg_f32(args, 1, 0.0) - state.cam_x as f32;
            let y = arg_f32(args, 2, 0.0) - state.cam_y as f32;
            let scale = arg_f32(args, 3, default_scale);
            let flip_x = arg_bool(args, 4, false);
            let flip_y = arg_bool(args, 5, false);
            let alpha = arg_alpha(args, 6);

            if let Some(first) = args.first() {
                if let RValue::Array(ref ary_cell) = first.value {
                    let ary = ary_cell.borrow();
                    draw_pixel_data_direct(&ary, &state, x, y, flip_x, flip_y, scale, alpha);
                }
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    let state_for_spr_data = draw_state.clone();
    let cfg_for_spr_data = config.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "spr_data",
        Box::new(move |_vm, args| {
            let state = *state_for_spr_data.borrow();
            if state.is_clip_empty() {
                return Ok(Rc::new(RObject::nil()));
            }
            let default_scale = cfg_for_spr_data.borrow().sprite_scale;
            let x = arg_f32(args, 1, 0.0) - state.cam_x as f32;
            let y = arg_f32(args, 2, 0.0) - state.cam_y as f32;
            let scale = arg_f32(args, 3, default_scale);
            let flip_x = arg_bool(args, 4, false);
            let flip_y = arg_bool(args, 5, false);
            let alpha = arg_alpha(args, 6);

            if let Some(first) = args.first() {
                if let RValue::Array(ref ary_cell) = first.value {
                    let ary = ary_cell.borrow();
                    draw_pixel_data_direct(&ary, &state, x, y, flip_x, flip_y, scale, alpha);
                }
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // map([layer,] cel_x = 0, cel_y = 0, sx = 0, sy = 0, cel_w = map.width, cel_h = map.height, bank = nil): タイルマップを描画
    let banks_for_map = banks.clone();
    let act_map_for_map = active_map_bank.clone();
    let sprites_for_map = sprites.clone();
    let store_for_map = tilemap_store.clone();
    let state_for_map = draw_state.clone();
    let cfg_for_map = config.clone();
    let surfs_for_map = surfaces.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "map",
        Box::new(move |_vm, args| {
            let parsed = {
                let st = store_for_map.borrow();
                parse_map_draw_args(args, &st, *act_map_for_map.borrow())?
            };
            let state = *state_for_map.borrow();
            if state.is_clip_empty() || parsed.cel_w <= 0 || parsed.cel_h <= 0 {
                return Ok(Rc::new(RObject::nil()));
            }
            let cfg = cfg_for_map.borrow();
            let sp_scale = cfg.sprite_scale;
            let sw = state.screen_w as f32;
            let sh = state.screen_h as f32;
            let tmap = parsed.tilemap.borrow();
            let banks_ref = banks_for_map.borrow();
            let bank_opt = banks_ref.get(&parsed.target_bank_id);
            let sprites_ref = sprites_for_map.borrow();
            let step = (SPRITE_SIZE as f32 * sp_scale) as i32;
            let tile_size_scaled = SPRITE_SIZE as f32 * sp_scale;
            let (dx0, dx1, dy0, dy1) = compute_visible_map_range(
                parsed.cel_w,
                parsed.cel_h,
                parsed.sx,
                parsed.sy,
                step,
                tile_size_scaled,
                state.cam_x,
                state.cam_y,
                sw,
                sh,
            );
            for dy in dy0..dy1 {
                for dx in dx0..dx1 {
                    let tile_id = tmap.get(parsed.cel_x + dx, parsed.cel_y + dy);
                    if tile_id < 0 {
                        continue;
                    }
                    let draw_x = (parsed.sx + dx * step) as f32 - state.cam_x;
                    let draw_y = (parsed.sy + dy * step) as f32 - state.cam_y;
                    if draw_x + tile_size_scaled <= 0.0
                        || draw_x >= sw
                        || draw_y + tile_size_scaled <= 0.0
                        || draw_y >= sh
                    {
                        continue;
                    }
                    if let Some(bank) = bank_opt {
                        let cols = (bank.sheet_width / 16).max(1) as i32;
                        let u = ((tile_id % cols) * 16) as f32;
                        let v = ((tile_id / cols) * 16) as f32;
                        if !emit_bank_rect_to_pixel_if_active(
                            &surfs_for_map,
                            bank,
                            &state,
                            draw_x,
                            draw_y,
                            u,
                            v,
                            16.0,
                            16.0,
                            false,
                            false,
                            0.0,
                            sp_scale,
                            1.0,
                        ) {
                            draw_bank_rect(
                                bank,
                                &state,
                                draw_x,
                                draw_y,
                                u,
                                v,
                                16.0,
                                16.0,
                                false,
                                false,
                                0.0,
                                sp_scale,
                                1.0,
                            );
                        }
                    } else if let Some(sprite) = sprites_ref.get(&tile_id)
                        && !emit_sprite_to_pixel_if_active(
                            &surfs_for_map,
                            sprite,
                            &state,
                            draw_x,
                            draw_y,
                            false,
                            false,
                            0.0,
                            sp_scale,
                            1.0,
                        )
                    {
                        draw_sprite_transformed(
                            sprite, &state, draw_x, draw_y, false, false, 0.0, sp_scale, 1.0,
                        );
                    }
                }
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // btn(id_or_sym, player = 0): ボタン入力判定（1P/2Pキーボード・マウス・ゲームパッド対応）
    let input_state_for_btn = input_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "btn",
        Box::new(move |_vm, args| {
            let btn = parse_button_arg(args, 0)?;
            let player = arg_i32(args, 1, 0);
            let pressed = if player < 0 {
                false
            } else {
                let st = input_state_for_btn.borrow();
                if st.override_enabled {
                    st.is_down_for_player(btn, player as usize)
                } else {
                    st.is_live_down_for_player(btn, player as usize)
                }
            };
            Ok(Rc::new(RObject::boolean(pressed)))
        }),
    );

    // btnp(id_or_sym, player = 0): ボタンがこのフレームで押された瞬間か判定
    let input_state_for_btnp = input_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "btnp",
        Box::new(move |_vm, args| {
            let btn = parse_button_arg(args, 0)?;
            let player = arg_i32(args, 1, 0);
            let pressed = if player < 0 {
                false
            } else {
                let st = input_state_for_btnp.borrow();
                if st.override_enabled {
                    st.is_pressed_for_player(btn, player as usize)
                } else {
                    st.is_live_pressed_for_player(btn, player as usize)
                }
            };
            Ok(Rc::new(RObject::boolean(pressed)))
        }),
    );

    // gamepad_count: 接続中の物理ゲームパッド台数を返す
    let input_state_for_gp_cnt = input_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "gamepad_count",
        Box::new(move |_vm, _args| {
            let cnt = input_state_for_gp_cnt.borrow().gamepad.borrow().connected_count();
            Ok(Rc::new(RObject::integer(cnt as i64)))
        }),
    );

    // mouse_x: 仮想スクリーン上のマウス X 座標
    let cfg_for_mouse_x = config.clone();
    let input_for_mouse_x = input_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "mouse_x",
        Box::new(move |_vm, _args| {
            if let Some((mx, _)) = input_for_mouse_x.borrow().mouse_override {
                return Ok(Rc::new(RObject::integer(mx as i64)));
            }
            let cfg = cfg_for_mouse_x.borrow();
            let (mx, _) = virtual_mouse_position_ex(cfg.screen_width as f32, cfg.screen_height as f32);
            Ok(Rc::new(RObject::integer(mx as i64)))
        }),
    );

    // mouse_y: 仮想スクリーン上のマウス Y 座標
    let cfg_for_mouse_y = config.clone();
    let input_for_mouse_y = input_state.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "mouse_y",
        Box::new(move |_vm, _args| {
            if let Some((_, my)) = input_for_mouse_y.borrow().mouse_override {
                return Ok(Rc::new(RObject::integer(my as i64)));
            }
            let cfg = cfg_for_mouse_y.borrow();
            let (_, my) = virtual_mouse_position_ex(cfg.screen_width as f32, cfg.screen_height as f32);
            Ok(Rc::new(RObject::integer(my as i64)))
        }),
    );

    // mouse_wheel: マウスホイールのスクロール量（縦方向）
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "mouse_wheel",
        Box::new(|_vm, _args| {
            let (_, wy) = mouse_wheel();
            Ok(Rc::new(RObject::float(wy as f64)))
        }),
    );

    // show_mouse(visible = true) / show_cursor(visible = true): OS マウスカーソルの表示/非表示を切り替え
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "show_mouse",
        Box::new(|_vm, args| {
            let visible = arg_bool(args, 0, true);
            show_mouse(visible);
            Ok(Rc::new(RObject::nil()))
        }),
    );
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "show_cursor",
        Box::new(|_vm, args| {
            let visible = arg_bool(args, 0, true);
            show_mouse(visible);
            Ok(Rc::new(RObject::nil()))
        }),
    );

    // fps: 現在のフレームレート (FPS) を取得
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "fps",
        Box::new(|_vm, _args| {
            let current_fps = get_fps();
            Ok(Rc::new(RObject::integer(current_fps as i64)))
        }),
    );

    // text_width(text = "", size = nil): テキスト描画幅を計測
    let font_for_tw = bitmap_font.clone();
    let cfg_for_tw = config.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "text_width",
        Box::new(move |_vm, args| {
            let text = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let size =
                parse_measure_text_size_arg(args, 1, cfg_for_tw.borrow().resolved_text_size());
            let w = font_for_tw.measure_text_width(&text, size);
            Ok(Rc::new(RObject::integer(w as i64)))
        }),
    );

    // text_height(text = "", size = nil): テキスト描画高さを計測
    let font_for_th = bitmap_font.clone();
    let cfg_for_th = config.clone();
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "text_height",
        Box::new(move |_vm, args| {
            let text = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let size =
                parse_measure_text_size_arg(args, 1, cfg_for_th.borrow().resolved_text_size());
            let h = font_for_th.measure_text_height(&text, size);
            Ok(Rc::new(RObject::integer(h as i64)))
        }),
    );

    // print_text(text, x = 0, y = 0, col = 7, size = nil, alpha = 1.0, align = :left, outline = nil, shadow = nil): 1-bit ピクセルフォント + 絵文字でくっきりテキスト描画
    let font_for_print = bitmap_font.clone();
    let emoji_for_print = emoji_atlas.clone();
    let state_for_print = draw_state;
    let cfg_for_print = config.clone();
    let surfs_for_print = surfaces;
    mrb_define_cmethod(
        vm,
        obj_class.clone(),
        "print_text",
        Box::new(move |_vm, args| {
            let state = *state_for_print.borrow();
            if state.is_clip_empty() {
                return Ok(Rc::new(RObject::nil()));
            }
            let text = args
                .first()
                .and_then(|v| String::try_from(v.as_ref()).ok())
                .unwrap_or_default();
            let x = arg_f32(args, 1, 0.0) - state.cam_x;
            let y = arg_f32(args, 2, 0.0) - state.cam_y;
            let col = arg_i32(args, 3, 7);
            let size = parse_text_size_arg(args, cfg_for_print.borrow().resolved_text_size());
            let alpha = arg_alpha(args, 5);
            let align = arg_text_align(args, 6);
            let outline = arg_opt_i32(args, 7);
            let shadow = arg_opt_i32(args, 8);
            if alpha > 0.0
                && !emit_text_to_pixel_if_active(
                    &surfs_for_print,
                    &font_for_print,
                    &text,
                    x,
                    y,
                    &state,
                    col,
                    size,
                    alpha,
                    align,
                    outline,
                    shadow,
                )
            {
                let outline_color = outline.map(|c| state.map_color_with_alpha(c, alpha));
                let shadow_color = shadow.map(|c| state.map_color_with_alpha(c, alpha));
                font_for_print.draw_text_crisp_styled(
                    &text,
                    x,
                    y,
                    state.map_color_with_alpha(col, alpha),
                    &emoji_for_print,
                    size,
                    align,
                    outline_color,
                    shadow_color,
                );
            }
            Ok(Rc::new(RObject::nil()))
        }),
    );

    let initial_objs_array: Vec<Rc<RObject>> = tilemap_store
        .borrow()
        .objects_by_map
        .get("default")
        .map(|objs| objs.iter().map(|o| o.to_ruby_hash()).collect())
        .unwrap_or_default();
    vm.globals.insert("$OBJECTS".to_string(), Rc::new(RObject::array(initial_objs_array)));
}

// ==========================================
// ゲームランタイム & ホットリロード管理
// ==========================================
fn deep_clone_robject(obj: &Rc<RObject>) -> Rc<RObject> {
    let cloned_value = match &obj.value {
        RValue::Array(arr) => {
            let items = arr.borrow().iter().map(deep_clone_robject).collect();
            RValue::Array(RefCell::new(items))
        }
        RValue::Hash(map) => {
            let cloned_map = map
                .borrow()
                .iter()
                .map(|(k, (rk, rv))| (k.clone(), (deep_clone_robject(rk), deep_clone_robject(rv))))
                .collect();
            RValue::Hash(RefCell::new(cloned_map))
        }
        RValue::Range(start, end, excl) => {
            RValue::Range(deep_clone_robject(start), deep_clone_robject(end), *excl)
        }
        other => other.clone(),
    };
    let mut cloned = (**obj).clone();
    cloned.value = cloned_value;
    Rc::new(cloned)
}

fn robject_equals(a: &RObject, b: &RObject) -> bool {
    match (&a.value, &b.value) {
        (RValue::Nil, RValue::Nil) => true,
        (RValue::Bool(x), RValue::Bool(y)) => x == y,
        (RValue::Integer(x), RValue::Integer(y)) => x == y,
        (RValue::Float(x), RValue::Float(y)) => x == y,
        (RValue::Symbol(x), RValue::Symbol(y)) => x.name == y.name,
        (RValue::String(x, _), RValue::String(y, _)) => *x.borrow() == *y.borrow(),
        (RValue::Array(x), RValue::Array(y)) => {
            let xb = x.borrow();
            let yb = y.borrow();
            xb.len() == yb.len()
                && xb
                    .iter()
                    .zip(yb.iter())
                    .all(|(xi, yi)| robject_equals(xi, yi))
        }
        (RValue::Range(s1, e1, ex1), RValue::Range(s2, e2, ex2)) => {
            ex1 == ex2 && robject_equals(s1, s2) && robject_equals(e1, e2)
        }
        _ => a.object_id.get() == b.object_id.get(),
    }
}

fn snapshot_globals(vm: &VM) -> HashMap<String, Rc<RObject>> {
    vm.globals
        .iter()
        .map(|(k, v)| (k.clone(), deep_clone_robject(v)))
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptError {
    pub title: String,
    pub backtrace: Vec<String>,
    pub full_message: String,
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.full_message)
    }
}

impl std::error::Error for ScriptError {}

impl From<String> for ScriptError {
    fn from(s: String) -> Self {
        ScriptError {
            title: s.clone(),
            backtrace: Vec::new(),
            full_message: s,
        }
    }
}

impl From<&str> for ScriptError {
    fn from(s: &str) -> Self {
        Self::from(s.to_string())
    }
}

impl From<ScriptError> for String {
    fn from(err: ScriptError) -> Self {
        err.full_message
    }
}

impl ScriptError {
    pub fn from_vm(vm: &mut VM, context: &str) -> Self {
        if let Some(exc) = vm.exception.take() {
            let class_name = exc.class.module.sym_id.name.clone();
            let msg = exc.message.clone();
            let mut bt = exc.backtrace.clone();
            if bt.is_empty() {
                bt = vm.backtrace();
            }

            let title = if msg.is_empty() {
                class_name.to_string()
            } else {
                format!("{}: {}", class_name, msg)
            };

            let mut lines = Vec::new();
            lines.push(format!("[Ruby Exception in `{}`] {}", context, title));
            for frame in &bt {
                if frame.ends_with(":in raise") {
                    continue;
                }
                lines.push(format!("  from {}", frame));
            }
            if lines.len() == 1 {
                for frame in &bt {
                    lines.push(format!("  from {}", frame));
                }
            }
            let full_message = lines.join("\n");
            ScriptError {
                title,
                backtrace: bt,
                full_message,
            }
        } else {
            let title = format!("Error in `{}`", context);
            let full_message = format!("[Ruby Error] {}", title);
            ScriptError {
                title,
                backtrace: Vec::new(),
                full_message,
            }
        }
    }

    pub fn from_message(title: &str, msg: &str) -> Self {
        ScriptError {
            title: title.to_string(),
            backtrace: Vec::new(),
            full_message: msg.to_string(),
        }
    }
}

pub fn wrap_text_lines(text: &str, max_chars: usize) -> Vec<String> {
    let mut result = Vec::new();
    for orig_line in text.lines() {
        if orig_line.chars().count() <= max_chars {
            result.push(orig_line.to_string());
        } else {
            let mut cur = String::new();
            for ch in orig_line.chars() {
                cur.push(ch);
                if cur.chars().count() >= max_chars {
                    result.push(cur);
                    cur = String::new();
                }
            }
            if !cur.is_empty() {
                result.push(cur);
            }
        }
    }
    result
}

pub fn render_error_screen(err: &ScriptError) {
    apply_gl_blend(BlendMode::Normal);
    apply_gl_scissor(None);
    set_default_camera();
    clear_background(Color::new(0.06, 0.06, 0.06, 1.0));

    let win_w = screen_width();
    let win_h = screen_height();

    // 上部赤色ヘッダー
    let header_h = 32.0;
    draw_rectangle(0.0, 0.0, win_w, header_h, Color::new(0.75, 0.1, 0.1, 1.0));
    draw_text("RUBY ERROR OCCURRED", 14.0, 22.0, 20.0, WHITE);

    let red_color = Color::new(1.0, 0.3, 0.3, 1.0);
    let trace_color = Color::new(0.95, 0.5, 0.5, 1.0);
    let font_size = 18.0;
    let line_h = 22.0;
    let max_chars = ((win_w / 11.0) as usize).max(30);
    let mut y = 60.0;

    // タイトル（エラークラス名・メッセージ）
    for line in wrap_text_lines(&err.title, max_chars) {
        if y > win_h - 45.0 {
            break;
        }
        draw_text(&line, 16.0, y, font_size, red_color);
        y += line_h;
    }

    y += 10.0;

    // スタックトレース
    if !err.backtrace.is_empty() {
        draw_text(
            "Traceback (most recent call first):",
            16.0,
            y,
            16.0,
            Color::new(0.85, 0.85, 0.85, 1.0),
        );
        y += line_h;

        for frame in &err.backtrace {
            if frame.ends_with(":in raise") {
                continue;
            }
            if y > win_h - 45.0 {
                break;
            }
            let text = format!("  from {}", frame);
            for line in wrap_text_lines(&text, max_chars) {
                if y > win_h - 45.0 {
                    break;
                }
                draw_text(&line, 16.0, y, 15.0, trace_color);
                y += line_h;
            }
        }
    } else if !err.full_message.is_empty() {
        for line in err.full_message.lines() {
            if y > win_h - 45.0 {
                break;
            }
            for wrapped in wrap_text_lines(line, max_chars) {
                if y > win_h - 45.0 {
                    break;
                }
                draw_text(&wrapped, 16.0, y, 15.0, trace_color);
                y += line_h;
            }
        }
    }

    // 下部フッター案内バー
    let footer_h = 28.0;
    draw_rectangle(
        0.0,
        win_h - footer_h,
        win_w,
        footer_h,
        Color::new(0.12, 0.12, 0.12, 0.95),
    );
    draw_text(
        "Edit and save script to restart",
        16.0,
        win_h - 9.0,
        15.0,
        Color::new(0.8, 0.8, 0.8, 1.0),
    );
}

/// エラーオーバーレイ（トースト通知）の表示フレーム数（60fps環境で約3秒間）
pub const ERROR_OVERLAY_DURATION_FRAMES: u32 = 180;

pub fn render_error_overlay(err: &ScriptError) {
    apply_gl_blend(BlendMode::Normal);
    apply_gl_scissor(None);
    set_default_camera();

    let win_w = screen_width();
    let font_size = 15.0;
    let line_h = 20.0;
    let pad_x = 12.0;
    let pad_y = 8.0;

    let max_chars = ((win_w - pad_x * 2.0) / 9.0).max(20.0) as usize;
    let mut lines: Vec<(String, Color)> = Vec::new();

    // 1. エラータイトル
    let header = format!("[SCRIPT ERROR] {}", err.title);
    for line in wrap_text_lines(&header, max_chars) {
        lines.push((line, Color::new(1.0, 0.35, 0.35, 1.0)));
        if lines.len() >= 2 {
            break;
        }
    }

    // 2. 発生箇所 (バックトレース先頭、または full_message 内の行)
    if lines.len() < 4 {
        if let Some(frame) = err.backtrace.iter().find(|f| !f.ends_with(":in raise")) {
            let trace_text = format!("  at {}", frame);
            for line in wrap_text_lines(&trace_text, max_chars) {
                lines.push((line, Color::new(0.9, 0.7, 0.7, 1.0)));
                if lines.len() >= 3 {
                    break;
                }
            }
        } else if !err.full_message.is_empty() {
            for orig_line in err.full_message.lines().skip(1) {
                let trimmed = orig_line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                for line in wrap_text_lines(trimmed, max_chars) {
                    lines.push((line, Color::new(0.9, 0.7, 0.7, 1.0)));
                    if lines.len() >= 3 {
                        break;
                    }
                }
                if lines.len() >= 3 {
                    break;
                }
            }
        }
    }

    let footer_h = 16.0;
    let box_h = pad_y * 2.0 + (lines.len() as f32) * line_h + footer_h;

    // 半透明背景ボックス
    draw_rectangle(0.0, 0.0, win_w, box_h, Color::new(0.12, 0.02, 0.02, 0.90));
    // 下端の境界線
    draw_rectangle(0.0, box_h - 2.0, win_w, 2.0, Color::new(0.85, 0.22, 0.22, 0.95));

    let mut y = pad_y + line_h * 0.75;
    for (text, col) in &lines {
        draw_text(text, pad_x, y, font_size, *col);
        y += line_h;
    }

    // ヒント案内
    draw_text(
        "Edit and save script to fix / hot-reload",
        pad_x,
        box_h - 6.0,
        12.0,
        Color::new(0.75, 0.75, 0.75, 0.85),
    );
}

pub struct GameRuntime {
    pub vm: VM,
    pub current_scene: Option<Rc<RObject>>,
    pub current_scene_ref: Rc<RefCell<Option<Rc<RObject>>>>,
    pub next_scene: Rc<RefCell<Option<NextSceneRequest>>>,
    pub is_hot_reloading: Rc<RefCell<bool>>,
    pub sprites: Rc<RefCell<HashMap<i32, SpriteData>>>,
    pub bgs: Rc<RefCell<HashMap<String, bg::BgImage>>>,
    pub banks: Rc<RefCell<HashMap<i32, BankData>>>,
    pub active_spr_bank: Rc<RefCell<i32>>,
    pub active_map_bank: Rc<RefCell<i32>>,
    pub palettes: Rc<RefCell<HashMap<i32, PaletteRgba>>>,
    pub active_pal_bank: Rc<RefCell<i32>>,
    pub tilemap: Rc<RefCell<Tilemap>>,
    pub tilemap_store: Rc<RefCell<TilemapStore>>,
    pub objects: Rc<RefCell<Vec<MapObject>>>,
    pub emoji_atlas: Rc<RefCell<emoji::EmojiAtlas>>,
    pub bitmap_font: Rc<BitmapFont>,
    pub draw_state: Rc<RefCell<DrawState>>,
    pub surfaces: Rc<RefCell<surface::SurfaceStore>>,
    pub sound_bank: Rc<RefCell<sound::SoundBank>>,
    pub save_store: Rc<RefCell<save::SaveStore>>,
    pub config: Rc<RefCell<AppConfig>>,
    pub restart_requested: Rc<RefCell<bool>>,
    pub input_state: Rc<RefCell<InputState>>,
    pub sprite_names: Rc<RefCell<HashMap<String, Vec<i32>>>>,
    pub map_aliases: Rc<RefCell<HashMap<char, i32>>>,
    pub script_args: Vec<String>,
    pub named_args: std::collections::BTreeMap<String, String>,
    pub check_diagnostics: Rc<RefCell<CheckDiagnostics>>,
    pub trace_state: Rc<RefCell<TraceState>>,
    pub stats_collector: Rc<RefCell<StatsCollector>>,
    initial_globals: HashMap<String, Rc<RObject>>,
    initial_tail_maps: HashMap<String, Tilemap>,
    headless: bool,
    no_draw: bool,
    base_dir: Option<std::path::PathBuf>,
    ephemeral_save_unless_env: bool,
}

impl Drop for GameRuntime {
    fn drop(&mut self) {
        self.save_store.borrow_mut().flush_if_dirty();
        if !self.headless {
            self.sound_bank.borrow_mut().stop_all_audio();
        }
    }
}

impl GameRuntime {
    pub fn new(tail_data: &str, mrb_bytes: &[u8], headless: bool) -> Result<Self, ScriptError> {
        Self::new_with_base_dir(tail_data, mrb_bytes, headless, &[], None)
    }

    pub fn new_with_args(
        tail_data: &str,
        mrb_bytes: &[u8],
        headless: bool,
        script_args: &[String],
    ) -> Result<Self, ScriptError> {
        Self::new_with_base_dir(tail_data, mrb_bytes, headless, script_args, None)
    }

    pub fn new_with_base_dir(
        tail_data: &str,
        mrb_bytes: &[u8],
        headless: bool,
        script_args: &[String],
        base_dir: Option<&std::path::Path>,
    ) -> Result<Self, ScriptError> {
        Self::new_with_options(tail_data, mrb_bytes, headless, script_args, base_dir, false)
    }

    pub fn new_with_options(
        tail_data: &str,
        mrb_bytes: &[u8],
        headless: bool,
        script_args: &[String],
        base_dir: Option<&std::path::Path>,
        ephemeral_save_unless_env: bool,
    ) -> Result<Self, ScriptError> {
        let named_args = extract_named_args_from_positional(script_args);
        Self::new_with_named_args(
            tail_data,
            mrb_bytes,
            headless,
            script_args,
            &named_args,
            base_dir,
            ephemeral_save_unless_env,
        )
    }

    pub fn new_with_named_args(
        tail_data: &str,
        mrb_bytes: &[u8],
        headless: bool,
        script_args: &[String],
        named_args: &std::collections::BTreeMap<String, String>,
        base_dir: Option<&std::path::Path>,
        ephemeral_save_unless_env: bool,
    ) -> Result<Self, ScriptError> {
        Self::new_with_named_args_and_no_draw(
            tail_data,
            mrb_bytes,
            headless,
            script_args,
            named_args,
            base_dir,
            ephemeral_save_unless_env,
            false,
        )
    }

    pub fn new_with_named_args_and_no_draw(
        tail_data: &str,
        mrb_bytes: &[u8],
        headless: bool,
        script_args: &[String],
        named_args: &std::collections::BTreeMap<String, String>,
        base_dir: Option<&std::path::Path>,
        ephemeral_save_unless_env: bool,
        no_draw: bool,
    ) -> Result<Self, ScriptError> {
        let (mut sprites_map, mut banks_map, palettes_map, sprite_names_map) =
            parse_tail_resources_full(tail_data, base_dir);
        let mut bgs_map = bg::parse_tail_bgs_with_options(tail_data, base_dir, no_draw);
        static EMPTY_ALIASES: std::sync::LazyLock<HashMap<char, i32>> = std::sync::LazyLock::new(HashMap::new);
        let (parsed_store, map_aliases_map) = parse_tail_maps_and_objects(tail_data, &EMPTY_ALIASES, &sprite_names_map);
        let tail_objects = parsed_store
            .objects_by_map
            .get("default")
            .cloned()
            .unwrap_or_default();
        let (mut sfx_map, mut music_map) = sound::parse_tail_sounds(tail_data);

        let mut rite =
            rite::load(mrb_bytes).map_err(|e| format!("Failed to load RITE(.mrb): {:?}", e))?;
        let mut vm = VM::try_open(&mut rite)
            .map_err(|e| format!("Failed to open VM: {:?}", e))?;
        register_mrubyedge_compat(&mut vm)?;

        register_args_and_env_api(&mut vm, script_args, named_args);

        if !headless {
            for sprite in sprites_map.values_mut() {
                sprite.build_texture();
            }
            for bg_img in bgs_map.values_mut() {
                bg_img.build_texture();
            }
            for bank in banks_map.values_mut() {
                bank.build_texture();
            }
        }

        let sprites = Rc::new(RefCell::new(sprites_map));
        let bgs = Rc::new(RefCell::new(bgs_map));
        let banks = Rc::new(RefCell::new(banks_map));
        let active_spr_bank = Rc::new(RefCell::new(0));
        let active_map_bank = Rc::new(RefCell::new(0));
        let palettes = Rc::new(RefCell::new(palettes_map));
        let active_pal_bank = Rc::new(RefCell::new(0));
        let tilemap = parsed_store.default_map();
        let tilemap_store = Rc::new(RefCell::new(parsed_store));
        let objects = Rc::new(RefCell::new(tail_objects));
        let emoji_atlas = Rc::new(RefCell::new(emoji::EmojiAtlas::new()));
        let bitmap_font = Rc::new(BitmapFont::new(!headless));
        let initial_draw_state = DrawState::default();
        let draw_state = Rc::new(RefCell::new(initial_draw_state));
        let surfaces = Rc::new(RefCell::new(surface::SurfaceStore::new(headless)));
        let sound_bank = Rc::new(RefCell::new(sound::SoundBank::new(
            HashMap::new(),
            HashMap::new(),
        )));
        let save_store = Rc::new(RefCell::new(save::SaveStore::new_with_ephemeral(
            headless,
            ephemeral_save_unless_env,
        )));
        let config = Rc::new(RefCell::new(AppConfig::default()));
        let restart_requested = Rc::new(RefCell::new(false));
        let input_state = Rc::new(RefCell::new(InputState::new_with_headless(headless)));
        let sprite_names = Rc::new(RefCell::new(sprite_names_map));
        let map_aliases = Rc::new(RefCell::new(map_aliases_map));
        let current_scene_ref = Rc::new(RefCell::new(None));
        let next_scene = Rc::new(RefCell::new(None));
        let is_hot_reloading = Rc::new(RefCell::new(false));
        let check_diagnostics = Rc::new(RefCell::new(CheckDiagnostics::default()));
        let trace_state = Rc::new(RefCell::new(TraceState::default()));
        let stats_collector = Rc::new(RefCell::new(StatsCollector::default()));

        register_engine_api(
            &mut vm,
            sprites.clone(),
            bgs.clone(),
            banks.clone(),
            active_spr_bank.clone(),
            active_map_bank.clone(),
            palettes.clone(),
            active_pal_bank.clone(),
            tilemap_store.clone(),
            emoji_atlas.clone(),
            bitmap_font.clone(),
            draw_state.clone(),
            config.clone(),
            restart_requested.clone(),
            input_state.clone(),
            sprite_names.clone(),
            map_aliases.clone(),
            current_scene_ref.clone(),
            next_scene.clone(),
            is_hot_reloading.clone(),
            save_store.clone(),
            surfaces.clone(),
            check_diagnostics.clone(),
            trace_state.clone(),
            stats_collector.clone(),
            headless,
        );
        register_sound_api(&mut vm, sound_bank.clone());
        register_save_api(&mut vm, save_store.clone());

        if let Err(_) = vm.run() {
            return Err(ScriptError::from_vm(&mut vm, "top-level"));
        }

        let mut current_sprites = sprites.borrow().clone();
        parse_ruby_sprites_global(&vm, &mut current_sprites, &emoji_atlas.borrow());
        parse_ruby_map_global(&vm, &mut tilemap.borrow_mut());
        sound::parse_ruby_sounds_globals(&vm, &mut sfx_map, &mut music_map);
        sound_bank
            .borrow_mut()
            .update_definitions(sfx_map, music_map);
        if !headless {
            for sprite in current_sprites.values_mut() {
                if sprite.texture.is_none() {
                    sprite.build_texture();
                }
            }
            for bank in banks.borrow_mut().values_mut() {
                if bank.texture.borrow().is_none() {
                    bank.build_texture();
                }
            }
        }
        *sprites.borrow_mut() = current_sprites;

        let initial_globals = snapshot_globals(&vm);
        let initial_tail_maps: HashMap<String, Tilemap> = {
            let mut st = tilemap_store.borrow_mut();
            let snaps: HashMap<String, Tilemap> = st
                .maps
                .iter()
                .map(|(k, v)| (k.clone(), v.borrow().clone()))
                .collect();
            st.initial_maps = snaps.clone();
            snaps
        };

        Ok(Self {
            vm,
            current_scene: None,
            current_scene_ref,
            next_scene,
            is_hot_reloading,
            sprites,
            bgs,
            banks,
            active_spr_bank,
            active_map_bank,
            palettes,
            active_pal_bank,
            tilemap,
            tilemap_store,
            objects,
            emoji_atlas,
            bitmap_font,
            draw_state,
            surfaces,
            sound_bank,
            save_store,
            config,
            restart_requested,
            input_state,
            sprite_names,
            map_aliases,
            script_args: script_args.to_vec(),
            named_args: named_args.clone(),
            check_diagnostics,
            trace_state,
            stats_collector,
            initial_globals,
            initial_tail_maps,
            headless,
            no_draw,
            base_dir: base_dir.map(|p| p.to_path_buf()),
            ephemeral_save_unless_env,
        })
    }

    pub fn is_restart_requested(&self) -> bool {
        *self.restart_requested.borrow()
    }

    pub fn request_restart(&self) {
        *self.restart_requested.borrow_mut() = true;
    }

    pub fn reset_restart_request(&self) {
        *self.restart_requested.borrow_mut() = false;
    }

    /// ランタイムを初期状態から再生成してリスタートする（トップレベルを再実行し、グローバル変数も初期化）
    pub fn restart(&mut self, tail_data: &str, mrb_bytes: &[u8]) -> Result<(), ScriptError> {
        let new_rt = Self::new_with_named_args_and_no_draw(
            tail_data,
            mrb_bytes,
            self.headless,
            &self.script_args,
            &self.named_args,
            self.base_dir.as_deref(),
            self.ephemeral_save_unless_env,
            self.no_draw,
        )?;
        if *self.config.borrow() != AppConfig::default() {
            let cfg = self.config.borrow().clone();
            *new_rt.config.borrow_mut() = cfg.clone();
            new_rt.draw_state.borrow_mut().screen_w = cfg.screen_width as i32;
            new_rt.draw_state.borrow_mut().screen_h = cfg.screen_height as i32;
        }
        *self = new_rt;
        Ok(())
    }

    /// グローバル変数（`$x`, `$y`, `$t` 等）や実行時タイルマップの操作状態を維持したまま、
    /// メソッド定義とスプライト・マップ定義をホットリロードする。
    /// ただしスクリプト上のトップレベル初期値や `@MAP` 自体が書き換えられた場合は新しい定義を採用する。
    pub fn hot_reload(&mut self, new_tail_data: &str, new_mrb_bytes: &[u8]) -> Result<(), ScriptError> {
        let (mut new_sprites_map, mut new_banks_map, new_palettes_map, new_names_map) =
            parse_tail_resources_full(new_tail_data, self.base_dir.as_deref());
        let mut new_bgs_map = bg::parse_tail_bgs_with_options(
            new_tail_data,
            self.base_dir.as_deref(),
            self.no_draw,
        );
        static EMPTY_ALIASES: std::sync::LazyLock<HashMap<char, i32>> = std::sync::LazyLock::new(HashMap::new);
        let (new_parsed_store, new_aliases_map) =
            parse_tail_maps_and_objects(new_tail_data, &EMPTY_ALIASES, &new_names_map);
        let new_tail_objects = new_parsed_store
            .objects_by_map
            .get("default")
            .cloned()
            .unwrap_or_default();
        let (mut new_sfx_map, mut new_music_map) = sound::parse_tail_sounds(new_tail_data);

        *self.objects.borrow_mut() = new_tail_objects;
        *self.palettes.borrow_mut() = new_palettes_map;
        *self.active_pal_bank.borrow_mut() = 0;
        *self.sprite_names.borrow_mut() = new_names_map;
        *self.map_aliases.borrow_mut() = new_aliases_map;

        let mut new_rite = rite::load(new_mrb_bytes)
            .map_err(|e| format!("Failed to load RITE(.mrb) on reload: {:?}", e))?;
        let mut new_vm = VM::try_open(&mut new_rite)
            .map_err(|e| format!("Failed to open VM on reload: {:?}", e))?;
        register_mrubyedge_compat(&mut new_vm)?;

        register_args_and_env_api(&mut new_vm, &self.script_args, &self.named_args);

        // リロード前に再生中だった BGM を記録（トップレベルの `music(...)` 呼び出しで再スタートさせないため）
        let (prev_music_key, prev_music_spec, prev_pending_len) = {
            let bank = self.sound_bank.borrow();
            let key = bank.current_music_key.clone();
            let spec = key.as_ref().and_then(|k| bank.music.get(k).map(|m| m.spec.clone()));
            (key, spec, bank.pending_commands.len())
        };

        *self.is_hot_reloading.borrow_mut() = true;

        let temp_store = Rc::new(RefCell::new(new_parsed_store));
        {
            let mut ds = self.draw_state.borrow_mut();
            *ds = DrawState::default();
            ds.screen_w = self.config.borrow().screen_width as i32;
            ds.screen_h = self.config.borrow().screen_height as i32;
            let def_pal = self.config.borrow().default_palette;
            if def_pal > 0 && let Some(pal) = self.palettes.borrow().get(&def_pal) {
                ds.active_pal_bank = def_pal;
                ds.palette_rgba = *pal;
            }
        }
        register_engine_api(
            &mut new_vm,
            self.sprites.clone(),
            self.bgs.clone(),
            self.banks.clone(),
            self.active_spr_bank.clone(),
            self.active_map_bank.clone(),
            self.palettes.clone(),
            self.active_pal_bank.clone(),
            temp_store.clone(),
            self.emoji_atlas.clone(),
            self.bitmap_font.clone(),
            self.draw_state.clone(),
            self.config.clone(),
            self.restart_requested.clone(),
            self.input_state.clone(),
            self.sprite_names.clone(),
            self.map_aliases.clone(),
            self.current_scene_ref.clone(),
            self.next_scene.clone(),
            self.is_hot_reloading.clone(),
            self.save_store.clone(),
            self.surfaces.clone(),
            self.check_diagnostics.clone(),
            self.trace_state.clone(),
            self.stats_collector.clone(),
            self.headless,
        );
        register_sound_api(&mut new_vm, self.sound_bank.clone());
        register_save_api(&mut new_vm, self.save_store.clone());

        let run_res = new_vm.run();
        *self.is_hot_reloading.borrow_mut() = false;

        if let Err(_) = run_res {
            return Err(ScriptError::from_vm(&mut new_vm, "top-level reload"));
        }

        parse_ruby_sprites_global(&new_vm, &mut new_sprites_map, &self.emoji_atlas.borrow());
        {
            let default_map_rc = temp_store.borrow().default_map();
            parse_ruby_map_global(&new_vm, &mut default_map_rc.borrow_mut());
        }
        sound::parse_ruby_sounds_globals(&new_vm, &mut new_sfx_map, &mut new_music_map);
        {
            let mut bank = self.sound_bank.borrow_mut();
            let top_level_cmds: Vec<sound::AudioCommand> =
                bank.pending_commands.drain(prev_pending_len..).collect();
            bank.current_music_key = prev_music_key.clone();
            bank.update_definitions(new_sfx_map, new_music_map);

            // リロード時に鳴りっぱなしのループ/長尺 SFX を停止する
            bank.queue_stop_sfx(-1);

            // トップレベルで music(...) / stop_music が呼ばれた場合はその変更を反映し、
            // 同じ BGM キーかつ定義変更なしなら途切れず継続する
            let mut top_music_cmd: Option<(Option<sound::SoundKey>, bool, f32)> = None;
            for cmd in top_level_cmds {
                match cmd {
                    sound::AudioCommand::PlayMusic { key, looped, volume } => {
                        top_music_cmd = Some((Some(key), looped, volume));
                    }
                    sound::AudioCommand::StopMusic => {
                        top_music_cmd = Some((None, false, 1.0));
                    }
                    _ => {}
                }
            }

            match top_music_cmd {
                Some((Some(new_key), looped, volume)) => {
                    let new_spec = bank.music.get(&new_key).map(|m| m.spec.clone());
                    let same_bgm = Some(&new_key) == prev_music_key.as_ref()
                        && new_spec == prev_music_spec;
                    if !same_bgm {
                        if new_spec.is_some() {
                            bank.queue_play_music_key(new_key, looped, volume);
                        } else {
                            bank.queue_stop_music();
                        }
                    }
                }
                Some((None, _, _)) => {
                    if prev_music_key.is_some() {
                        bank.queue_stop_music();
                    }
                }
                None => {
                    if let Some(key) = prev_music_key {
                        let new_spec = bank.music.get(&key).map(|m| m.spec.clone());
                        if new_spec != prev_music_spec {
                            if new_spec.is_some() {
                                let looped = bank.current_music_looped;
                                let vol = bank.current_music_base_volume;
                                bank.queue_play_music_key(key, looped, vol);
                            } else {
                                bank.queue_stop_music();
                            }
                        }
                    }
                }
            }
        }
        if !self.headless {
            for sprite in new_sprites_map.values_mut() {
                sprite.build_texture();
            }
            for bg_img in new_bgs_map.values_mut() {
                bg_img.build_texture();
            }
            for bank in new_banks_map.values_mut() {
                bank.build_texture();
            }
        }
        *self.sprites.borrow_mut() = new_sprites_map;
        *self.bgs.borrow_mut() = new_bgs_map;
        *self.banks.borrow_mut() = new_banks_map;
        *self.active_spr_bank.borrow_mut() = 0;
        *self.active_map_bank.borrow_mut() = 0;

        let new_initial_maps: HashMap<String, Tilemap> = {
            let st = temp_store.borrow();
            st.maps
                .iter()
                .map(|(k, v)| (k.clone(), v.borrow().clone()))
                .collect()
        };
        {
            let new_objs_by_map = temp_store.borrow().objects_by_map.clone();
            let mut live_store = self.tilemap_store.borrow_mut();
            live_store.objects_by_map = new_objs_by_map;
            if new_initial_maps != self.initial_tail_maps {
                let new_order = temp_store.borrow().order.clone();
                let new_unresolved = temp_store.borrow().unresolved_tokens.clone();
                if let Some(new_def) = new_initial_maps.get("default") {
                    *self.tilemap.borrow_mut() = new_def.clone();
                } else {
                    *self.tilemap.borrow_mut() = Tilemap::new();
                }
                let mut new_maps = HashMap::new();
                new_maps.insert("default".to_string(), self.tilemap.clone());
                for (k, v) in &new_initial_maps {
                    if k != "default" {
                        new_maps.insert(k.clone(), Rc::new(RefCell::new(v.clone())));
                    }
                }
                live_store.maps = new_maps;
                live_store.order = new_order;
                live_store.initial_maps = new_initial_maps.clone();
                live_store.unresolved_tokens = new_unresolved;
                if !live_store.maps.contains_key(&live_store.current) {
                    live_store.current = "default".to_string();
                }
                self.initial_tail_maps = new_initial_maps;
            }
        }
        // 新VMの mget / mset / map が self.tilemap_store を参照するように再登録
        register_engine_api(
            &mut new_vm,
            self.sprites.clone(),
            self.bgs.clone(),
            self.banks.clone(),
            self.active_spr_bank.clone(),
            self.active_map_bank.clone(),
            self.palettes.clone(),
            self.active_pal_bank.clone(),
            self.tilemap_store.clone(),
            self.emoji_atlas.clone(),
            self.bitmap_font.clone(),
            self.draw_state.clone(),
            self.config.clone(),
            self.restart_requested.clone(),
            self.input_state.clone(),
            self.sprite_names.clone(),
            self.map_aliases.clone(),
            self.current_scene_ref.clone(),
            self.next_scene.clone(),
            self.is_hot_reloading.clone(),
            self.save_store.clone(),
            self.surfaces.clone(),
            self.check_diagnostics.clone(),
            self.trace_state.clone(),
            self.stats_collector.clone(),
            self.headless,
        );
        register_save_api(&mut new_vm, self.save_store.clone());

        let new_initial_globals = snapshot_globals(&new_vm);

        // 以前のVMから現在のグローバル変数を引き継ぐ
        for (name, live_val) in &self.vm.globals {
            if matches!(name.as_str(), "$SPRITES" | "$MAP" | "$SFX" | "$MUSIC" | "$OBJECTS") {
                continue;
            }
            let init_changed = match (
                self.initial_globals.get(name),
                new_initial_globals.get(name),
            ) {
                (Some(old_init), Some(new_init)) => !robject_equals(old_init, new_init),
                _ => false,
            };

            if !init_changed {
                new_vm
                    .globals
                    .insert(name.clone(), deep_clone_robject(live_val));
            }
        }

        // ホットリロード時に現在のシーンインスタンス（およびインスタンス変数）を維持し、新VMのクラス定義に再束縛する
        if let Some(ref current) = self.current_scene {
            let rebound = rebind_object_to_vm(current, &new_vm);
            self.current_scene = Some(rebound.clone());
            *self.current_scene_ref.borrow_mut() = Some(rebound);
        }
        if let Some(ref mut req) = *self.next_scene.borrow_mut() {
            req.scene = rebind_object_to_vm(&req.scene, &new_vm);
        }

        self.vm = new_vm;
        self.initial_globals = new_initial_globals;
        Ok(())
    }

    /// シーン切り替え時に描画ステート（camera, clip, pal, palt）を初期状態にリセットする
    pub fn reset_scene_draw_state(&mut self) {
        let mut state = self.draw_state.borrow_mut();
        state.set_camera(0.0, 0.0);
        state.reset_clip();
        state.reset_pal();
        state.reset_palt();
        state.reset_blend();
        let bank_id = state.active_pal_bank;
        if let Some(pal) = self.palettes.borrow().get(&bank_id) {
            state.palette_rgba = *pal;
        } else {
            state.palette_rgba = PALETTE_RGBA;
        }
        if !self.headless {
            apply_gl_scissor(None);
            apply_gl_blend(BlendMode::Normal);
        }
    }

    /// フレーム先頭で予約された next_scene を current_scene に昇格させる
    pub fn apply_pending_scene_transition(&mut self) {
        let req_opt = self.next_scene.borrow_mut().take();
        if let Some(req) = req_opt {
            self.current_scene = Some(req.scene.clone());
            *self.current_scene_ref.borrow_mut() = Some(req.scene);
            if req.reset_state {
                self.reset_scene_draw_state();
            }
        }
    }

    pub fn set_screen_camera(&self, cam: Option<Camera2D>) {
        self.surfaces.borrow_mut().set_screen_camera(cam);
    }

    pub fn call_update_result(&mut self) -> Result<(), ScriptError> {
        self.apply_pending_scene_transition();
        self.input_state.borrow().gamepad.borrow_mut().poll();
        let res = if let Some(ref scene) = self.current_scene {
            if object_has_method(scene, "update") {
                mrb_funcall(&mut self.vm, Some(scene.clone()), "update", &[])
                    .map(|_| ())
                    .map_err(|_| ScriptError::from_vm(&mut self.vm, "update"))
            } else {
                Ok(())
            }
        } else {
            mrb_funcall(&mut self.vm, None, "update", &[])
                .map(|_| ())
                .map_err(|_| ScriptError::from_vm(&mut self.vm, "update"))
        };
        {
            let cfg = self.config.borrow();
            self.surfaces.borrow_mut().reset_to_screen_if_needed(
                &mut self.draw_state.borrow_mut(),
                cfg.screen_width as i32,
                cfg.screen_height as i32,
            );
        }
        self.save_store.borrow_mut().flush_if_dirty();
        res
    }

    pub fn call_update(&mut self) {
        if let Err(e) = self.call_update_result() {
            eprintln!("{}", e.full_message);
        }
    }

    pub fn call_draw_result(&mut self) -> Result<(), ScriptError> {
        if !self.headless {
            let st = *self.draw_state.borrow();
            apply_gl_scissor(st.clip);
            apply_gl_blend(st.blend);
        }
        let res = if let Some(ref scene) = self.current_scene {
            if object_has_method(scene, "draw") {
                mrb_funcall(&mut self.vm, Some(scene.clone()), "draw", &[])
                    .map(|_| ())
                    .map_err(|_| ScriptError::from_vm(&mut self.vm, "draw"))
            } else {
                Ok(())
            }
        } else {
            mrb_funcall(&mut self.vm, None, "draw", &[])
                .map(|_| ())
                .map_err(|_| ScriptError::from_vm(&mut self.vm, "draw"))
        };
        {
            let cfg = self.config.borrow();
            self.surfaces.borrow_mut().reset_to_screen_if_needed(
                &mut self.draw_state.borrow_mut(),
                cfg.screen_width as i32,
                cfg.screen_height as i32,
            );
        }
        if !self.headless {
            apply_gl_scissor(None);
            apply_gl_blend(BlendMode::Normal);
        }
        res
    }

    pub fn call_draw(&mut self) {
        if let Err(e) = self.call_draw_result() {
            eprintln!("{}", e.full_message);
        }
    }

    /// `@SFX` / `@MUSIC` 定義とプリセットのサウンドを事前ロードする（初回再生の遅延防止）
    pub async fn preload_audio(&mut self) {
        if self.headless {
            return;
        }
        let bank = self.sound_bank.clone();
        bank.borrow_mut().preload_all().await;
    }

    /// フレーム中に `sfx` / `music` で積まれたコマンドを実際に再生する
    pub async fn process_audio(&mut self) {
        if self.headless {
            self.sound_bank.borrow_mut().pending_commands.clear();
            return;
        }
        let bank = self.sound_bank.clone();
        bank.borrow_mut().process_audio().await;
    }
}

// ==========================================
// カメラ・クリップボード・LLM ヘルパ
// ==========================================

pub fn copy_camera(cam: &Camera2D) -> Camera2D {
    Camera2D {
        rotation: cam.rotation,
        zoom: cam.zoom,
        target: cam.target,
        offset: cam.offset,
        render_target: cam.render_target.clone(),
        viewport: cam.viewport,
    }
}

thread_local! {
    static CLIPBOARD_BUFFER: RefCell<String> = const { RefCell::new(String::new()) };
}

enum LlmSpriteEditJob {
    Pending,
    Done(Result<String, String>),
}

static LLM_SPRITE_JOBS: std::sync::OnceLock<std::sync::Mutex<HashMap<u64, LlmSpriteEditJob>>> =
    std::sync::OnceLock::new();
static LLM_SPRITE_NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn llm_sprite_jobs() -> &'static std::sync::Mutex<HashMap<u64, LlmSpriteEditJob>> {
    LLM_SPRITE_JOBS.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn make_symbol_hash(pairs: Vec<(&str, Rc<RObject>)>) -> Rc<RObject> {
    let mut hash = mrubyedge::yamrb::value::RHash::default();
    for (k, v) in pairs {
        let sym_obj = Rc::new(RObject::symbol(mrubyedge::yamrb::value::RSym::new(
            k.to_string(),
        )));
        if let Ok(hkey) = sym_obj.as_hash_key() {
            hash.insert(hkey, (sym_obj, v));
        }
    }
    Rc::new(RObject::hash(hash))
}

// ==========================================
// ウィンドウ & 描画ループ共通処理
// ==========================================
pub fn window_conf_with_title_and_size(title: &str, w: i32, h: i32) -> Conf {
    Conf {
        window_title: title.to_owned(),
        window_width: w,
        window_height: h,
        window_resizable: true,
        ..Default::default()
    }
}

pub fn window_conf_with_title(title: &str) -> Conf {
    window_conf_with_title_and_size(title, WINDOW_WIDTH, WINDOW_HEIGHT)
}

pub fn create_virtual_screen(w: u32, h: u32) -> (RenderTarget, Camera2D) {
    let rt = render_target(w, h);
    rt.texture.set_filter(FilterMode::Nearest);

    let mut cam =
        Camera2D::from_display_rect(Rect::new(0.0, 0.0, w as f32, h as f32));
    cam.render_target = Some(rt.clone());
    (rt, cam)
}

pub fn present_virtual_screen(
    render_target: &RenderTarget,
    virt_w: u32,
    virt_h: u32,
    reload_banner_frames: u32,
    reload_banner_text: &str,
    show_fps: bool,
) {
    apply_gl_blend(BlendMode::Normal);
    apply_gl_scissor(None);
    set_default_camera();
    clear_background(BLACK);

    let win_w = screen_width();
    let win_h = screen_height();
    let scale = (win_w / virt_w as f32).min(win_h / virt_h as f32);
    let draw_w = virt_w as f32 * scale;
    let draw_h = virt_h as f32 * scale;
    let offset_x = ((win_w - draw_w) * 0.5).floor();
    let offset_y = ((win_h - draw_h) * 0.5).floor();

    draw_texture_ex(
        &render_target.texture,
        offset_x,
        offset_y,
        WHITE,
        DrawTextureParams {
            dest_size: Some(vec2(draw_w, draw_h)),
            // Macroquad の RenderTarget は上下反転するため flip_y: true で正立させる
            flip_y: true,
            ..Default::default()
        },
    );

    if reload_banner_frames > 0 {
        let banner_h = 22.0;
        draw_rectangle(
            offset_x,
            offset_y,
            draw_w,
            banner_h,
            Color::new(0.0, 0.53, 0.32, 0.85),
        );
        draw_text(
            reload_banner_text,
            offset_x + 8.0,
            offset_y + 15.0,
            16.0,
            palette_color(7),
        );
    }

    if show_fps {
        let fps_text = format!("FPS: {}", get_fps());
        let fps_w = 64.0;
        let fps_h = 18.0;
        let box_x = (offset_x + draw_w - fps_w - 6.0).max(0.0);
        let box_y = (offset_y + draw_h - fps_h - 6.0).max(0.0);
        draw_rectangle(box_x, box_y, fps_w, fps_h, Color::new(0.0, 0.0, 0.0, 0.75));
        draw_text(
            &fps_text,
            box_x + 6.0,
            box_y + 13.0,
            14.0,
            palette_color(11),
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn scale_rgba_nearest(
    src: &[u8],
    width: usize,
    height: usize,
    scale: usize,
) -> (Vec<u8>, usize, usize) {
    if scale <= 1 {
        return (src.to_vec(), width, height);
    }
    let out_w = width * scale;
    let out_h = height * scale;
    let mut dst = vec![0u8; out_w * out_h * 4];

    for y in 0..height {
        let src_row_start = y * width * 4;
        for sy in 0..scale {
            let dst_y = y * scale + sy;
            let dst_row_start = dst_y * out_w * 4;
            for x in 0..width {
                let px_start = src_row_start + x * 4;
                let px = &src[px_start..px_start + 4];
                for sx in 0..scale {
                    let dst_x = x * scale + sx;
                    let target = dst_row_start + dst_x * 4;
                    dst[target..target + 4].copy_from_slice(px);
                }
            }
        }
    }
    (dst, out_w, out_h)
}

#[cfg(not(target_arch = "wasm32"))]
/// 最終仮想画面（不透明フレーム）を PNG / --strip / GIF へ書き出す際、
/// 意図しない半透明ピクセルの漏れを防ぐため黒背景と合成して A=255 に固定する。
fn flatten_opaque_on_black_rgba(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3];
        if a != 255 {
            let a16 = a as u16;
            px[0] = ((px[0] as u16 * a16 + 127) / 255) as u8;
            px[1] = ((px[1] as u16 * a16 + 127) / 255) as u8;
            px[2] = ((px[2] as u16 * a16 + 127) / 255) as u8;
            px[3] = 255;
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn encode_screenshot_png(
    rgba: &[u8],
    width: usize,
    height: usize,
    scale: usize,
) -> Result<(Vec<u8>, usize, usize), String> {
    if rgba.len() != width * height * 4 {
        return Err(format!(
            "Invalid RGBA buffer length: expected {}, got {}",
            width * height * 4,
            rgba.len()
        ));
    }
    let mut bytes = rgba.to_vec();
    let row_bytes = width * 4;

    // RenderTarget は OpenGL のため上下反転しているのを正立させる
    for y in 0..(height / 2) {
        let top_start = y * row_bytes;
        let bottom_start = (height - 1 - y) * row_bytes;
        for i in 0..row_bytes {
            bytes.swap(top_start + i, bottom_start + i);
        }
    }
    flatten_opaque_on_black_rgba(&mut bytes);

    let (scaled_bytes, out_w, out_h) = scale_rgba_nearest(&bytes, width, height, scale);

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, out_w as u32, out_h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG write_header error: {:?}", e))?;
        writer
            .write_image_data(&scaled_bytes)
            .map_err(|e| format!("PNG write_image_data error: {:?}", e))?;
    }
    Ok((out, out_w, out_h))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_screenshot_from_render_target(
    render_target: &RenderTarget,
    scale: usize,
    custom_path: Option<&std::path::Path>,
) -> Result<(String, usize, usize), String> {
    let image = render_target.texture.get_texture_data();
    let width = image.width as usize;
    let height = image.height as usize;
    let (png_bytes, out_w, out_h) = encode_screenshot_png(&image.bytes, width, height, scale)?;

    let resolved_path = preview::resolve_output_path(
        custom_path,
        std::path::Path::new("screenshots"),
        "screenshot",
        "png",
    );
    if let Some(parent) = resolved_path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create screenshot dir: {}", e))?;
    }
    let filepath = resolved_path.to_string_lossy().into_owned();

    std::fs::write(&resolved_path, png_bytes)
        .map_err(|e| format!("Failed to write screenshot file: {}", e))?;

    Ok((filepath, out_w, out_h))
}

#[cfg(not(target_arch = "wasm32"))]
fn capture_render_target_upright(render_target: &RenderTarget) -> (usize, usize, Vec<u8>) {
    let image = render_target.texture.get_texture_data();
    let width = image.width as usize;
    let height = image.height as usize;
    let row_bytes = width * 4;
    let mut upright = vec![0u8; width * height * 4];
    for y in 0..height {
        let src_start = (height - 1 - y) * row_bytes;
        let dst_start = y * row_bytes;
        upright[dst_start..dst_start + row_bytes]
            .copy_from_slice(&image.bytes[src_start..src_start + row_bytes]);
    }
    flatten_opaque_on_black_rgba(&mut upright);
    (width, height, upright)
}

/// 正立済み RGBA フレーム列 `(frame_number, rgba)` をグリッド状のコンタクトシート PNG へ合成する
#[cfg(not(target_arch = "wasm32"))]
pub fn build_filmstrip_png(
    frames: &[(u64, Vec<u8>)],
    frame_w: usize,
    frame_h: usize,
    scale: usize,
) -> Result<(Vec<u8>, usize, usize), String> {
    if frames.is_empty() {
        return Err("No frames to encode into filmstrip PNG".to_string());
    }
    if frame_w == 0 || frame_h == 0 {
        return Err("Invalid frame dimensions for filmstrip PNG".to_string());
    }
    let expected_len = frame_w * frame_h * 4;
    for (idx, (_, rgba)) in frames.iter().enumerate() {
        if rgba.len() != expected_len {
            return Err(format!(
                "Filmstrip frame {} length mismatch: expected {} bytes, got {}",
                idx,
                expected_len,
                rgba.len()
            ));
        }
    }

    let s = scale.max(1);
    let tile_w = frame_w * s;
    let tile_h = frame_h * s;
    let n = frames.len();
    let cols = if n <= 4 {
        n
    } else if n <= 12 {
        4
    } else if n <= 20 {
        5
    } else {
        6
    };
    let rows = (n + cols - 1) / cols;

    let label_h = 18usize;
    let border = 1usize;
    let cell_w = tile_w + border * 2;
    let cell_h = label_h + tile_h + border * 2;
    let pad = 8usize;
    let gap = 8usize;

    let canvas_w = pad * 2 + cols * cell_w + cols.saturating_sub(1) * gap;
    let canvas_h = pad * 2 + rows * cell_h + rows.saturating_sub(1) * gap;
    let mut canvas = vec![0u8; canvas_w * canvas_h * 4];
    preview::fill_rect_rgba(
        &mut canvas,
        canvas_w,
        canvas_h,
        0,
        0,
        canvas_w as i32,
        canvas_h as i32,
        [24, 24, 30, 255],
    );

    for (idx, (frame_num, rgba)) in frames.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let cx = pad + col * (cell_w + gap);
        let cy = pad + row * (cell_h + gap);

        preview::draw_rect_outline_rgba(
            &mut canvas,
            canvas_w,
            canvas_h,
            cx as i32,
            cy as i32,
            cell_w as i32,
            cell_h as i32,
            [64, 68, 82, 255],
        );
        preview::fill_rect_rgba(
            &mut canvas,
            canvas_w,
            canvas_h,
            (cx + border) as i32,
            (cy + border) as i32,
            tile_w as i32,
            label_h as i32,
            [36, 38, 48, 255],
        );
        let label = format!("#{}", frame_num);
        preview::draw_text_rgba(
            &mut canvas,
            canvas_w,
            canvas_h,
            (cx + border + 4) as i32,
            (cy + border + 2) as i32,
            &label,
            [240, 240, 245, 255],
            2,
        );

        let img_x0 = cx + border;
        let img_y0 = cy + border + label_h;
        for sy in 0..frame_h {
            for sx in 0..frame_w {
                let src_off = (sy * frame_w + sx) * 4;
                let px_rgba = &rgba[src_off..src_off + 4];
                for dy in 0..s {
                    let dst_y = img_y0 + sy * s + dy;
                    for dx in 0..s {
                        let dst_x = img_x0 + sx * s + dx;
                        let dst_off = (dst_y * canvas_w + dst_x) * 4;
                        canvas[dst_off..dst_off + 4].copy_from_slice(px_rgba);
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, canvas_w as u32, canvas_h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG write_header error: {:?}", e))?;
        writer
            .write_image_data(&canvas)
            .map_err(|e| format!("PNG write_image_data error: {:?}", e))?;
    }

    Ok((out, canvas_w, canvas_h))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_filmstrip_png(
    frames: &[(u64, Vec<u8>)],
    frame_w: usize,
    frame_h: usize,
    scale: usize,
    script_path: &std::path::Path,
    custom_path: Option<&std::path::Path>,
) -> Result<(String, usize, usize), String> {
    let (png_bytes, out_w, out_h) = build_filmstrip_png(frames, frame_w, frame_h, scale)?;
    let stem = script_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("game");
    let prefix = format!("{}_strip", stem);
    let resolved_path = preview::resolve_output_path(
        custom_path,
        std::path::Path::new("screenshots"),
        &prefix,
        "png",
    );
    if let Some(parent) = resolved_path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create strip output dir: {}", e))?;
    }
    let filepath = resolved_path.to_string_lossy().into_owned();
    std::fs::write(&resolved_path, png_bytes)
        .map_err(|e| format!("Failed to write strip PNG file: {}", e))?;
    Ok((filepath, out_w, out_h))
}

#[cfg(not(target_arch = "wasm32"))]
/// Ring-buffer + post-event countdown collector for `--capture-on ... --strip`.
/// Records `pad_frames` pre-event frames, the event frame itself, and `pad_frames`
/// post-event frames without duplicating frame numbers when events overlap.
pub struct CaptureOnStripWindow {
    pub pad_frames: usize,
    pub dims: (usize, usize),
    pub pre_ring: std::collections::VecDeque<(u64, Vec<u8>)>,
    pub frames: Vec<(u64, Vec<u8>)>,
    pub post_remaining: usize,
}

#[cfg(not(target_arch = "wasm32"))]
impl CaptureOnStripWindow {
    pub fn new(pad_frames: u32, width: usize, height: usize) -> Self {
        let pad = pad_frames as usize;
        Self {
            pad_frames: pad,
            dims: (width, height),
            pre_ring: std::collections::VecDeque::with_capacity(pad.clamp(1, 256)),
            frames: Vec::new(),
            post_remaining: 0,
        }
    }

    pub fn is_pending_post(&self) -> bool {
        self.post_remaining > 0
    }

    fn reset_if_dims_changed(&mut self, width: usize, height: usize) {
        if self.dims != (width, height) {
            self.dims = (width, height);
            self.pre_ring.clear();
            self.frames.clear();
            self.post_remaining = 0;
        }
    }

    fn push_recorded_frame(&mut self, frame_num: u64, rgba: Vec<u8>) {
        if self.frames.iter().any(|(f, _)| *f == frame_num) {
            return;
        }
        self.frames.push((frame_num, rgba));
    }

    fn push_pre_ring(&mut self, frame_num: u64, rgba: Vec<u8>) {
        if self.pad_frames == 0 {
            return;
        }
        if self.pre_ring.len() >= self.pad_frames {
            self.pre_ring.pop_front();
        }
        self.pre_ring.push_back((frame_num, rgba));
    }

    pub fn on_frame(
        &mut self,
        frame_num: u64,
        width: usize,
        height: usize,
        rgba: Vec<u8>,
        event_fired: bool,
    ) {
        self.reset_if_dims_changed(width, height);
        if event_fired {
            while let Some((pf, prgba)) = self.pre_ring.pop_front() {
                self.push_recorded_frame(pf, prgba);
            }
            self.push_recorded_frame(frame_num, rgba);
            self.post_remaining = self.post_remaining.max(self.pad_frames);
        } else if self.post_remaining > 0 {
            self.post_remaining -= 1;
            if self.pad_frames > 0 {
                self.push_pre_ring(frame_num, rgba.clone());
            }
            self.push_recorded_frame(frame_num, rgba);
        } else {
            self.push_pre_ring(frame_num, rgba);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub const DEFAULT_GIF_MAX_FRAMES: usize = 300; // 30fps * 10秒 = 300フレーム (60fps換算で600フレーム分)
#[cfg(not(target_arch = "wasm32"))]
pub const GIF_CAPTURE_INTERVAL: u64 = 2; // 60fpsの2フレームに1回 (30fps) キャプチャ

#[cfg(not(target_arch = "wasm32"))]
pub struct GifRecorder {
    pub width: usize,
    pub height: usize,
    pub max_frames: usize,
    pub frames: std::collections::VecDeque<Vec<u8>>,
    pub manual_recording: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl GifRecorder {
    pub fn new(width: usize, height: usize, max_frames: usize) -> Self {
        Self {
            width,
            height,
            max_frames: max_frames.max(1),
            frames: std::collections::VecDeque::with_capacity(max_frames.clamp(1, 1024)),
            manual_recording: false,
        }
    }

    pub fn reset(&mut self, width: usize, height: usize) {
        self.width = width;
        self.height = height;
        self.frames.clear();
        self.manual_recording = true;
    }

    pub fn ensure_size(&mut self, width: usize, height: usize) {
        if self.width != width || self.height != height {
            self.width = width;
            self.height = height;
            self.frames.clear();
        }
    }

    /// OpenGL RenderTarget 由来の「上下反転した RGBA バイト列」を正立させながらリングバッファへ追加する。
    /// リングバッファ満杯時は最古の Vec<u8> を pop して再利用することでヒープ再確保を抑える。
    pub fn push_rgba_flipped(&mut self, rgba: &[u8], width: usize, height: usize) {
        let expected_len = width * height * 4;
        if rgba.len() != expected_len || width == 0 || height == 0 {
            return;
        }
        self.ensure_size(width, height);

        let mut buf = if self.frames.len() >= self.max_frames {
            let mut reused = self.frames.pop_front().unwrap_or_default();
            reused.resize(expected_len, 0);
            reused
        } else {
            vec![0u8; expected_len]
        };

        let row_bytes = width * 4;
        for y in 0..height {
            let src_start = (height - 1 - y) * row_bytes;
            let dst_start = y * row_bytes;
            buf[dst_start..dst_start + row_bytes]
                .copy_from_slice(&rgba[src_start..src_start + row_bytes]);
        }
        flatten_opaque_on_black_rgba(&mut buf);

        self.frames.push_back(buf);
    }

    /// 既に正立している RGBA バイト列をリングバッファへ追加する（主にテスト用）。
    pub fn push_rgba_upright(&mut self, rgba: &[u8], width: usize, height: usize) {
        let expected_len = width * height * 4;
        if rgba.len() != expected_len || width == 0 || height == 0 {
            return;
        }
        self.ensure_size(width, height);

        let mut buf = if self.frames.len() >= self.max_frames {
            let mut reused = self.frames.pop_front().unwrap_or_default();
            reused.resize(expected_len, 0);
            reused
        } else {
            vec![0u8; expected_len]
        };
        buf.copy_from_slice(rgba);
        self.frames.push_back(buf);
    }

    pub fn push_render_target_frame(&mut self, render_target: &RenderTarget) {
        let image = render_target.texture.get_texture_data();
        let width = image.width as usize;
        let height = image.height as usize;
        self.push_rgba_flipped(&image.bytes, width, height);
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn duration_secs(&self) -> f32 {
        (self.frames.len() as f32) / 30.0
    }
}

/// 正立済み RGBA フレーム列 (`width` x `height`) を `scale` 倍にニアレストネイバー拡大し、
/// フレーム間差分クロップ・透過マスク・30FPS 正確ディレイ (`[3, 3, 4]` センチ秒周期) を適用して
/// アニメーション GIF バイト列へエンコードする。
/// 戻り値: `(gif_bytes, out_w, out_h, captured_frame_count)`
#[cfg(not(target_arch = "wasm32"))]
pub fn encode_gif_frames(
    frames: &[Vec<u8>],
    width: usize,
    height: usize,
    scale: usize,
) -> Result<(Vec<u8>, usize, usize, usize), String> {
    if frames.is_empty() {
        return Err("No frames to encode into GIF".to_string());
    }
    if width == 0 || height == 0 {
        return Err("Invalid frame dimensions for GIF".to_string());
    }
    let expected_len = width * height * 4;
    for (i, f) in frames.iter().enumerate() {
        if f.len() != expected_len {
            return Err(format!(
                "Invalid RGBA buffer length at frame {}: expected {}, got {}",
                i,
                expected_len,
                f.len()
            ));
        }
    }

    let scale = scale.max(1);
    let out_w = width * scale;
    let out_h = height * scale;
    if out_w > u16::MAX as usize || out_h > u16::MAX as usize {
        return Err(format!("Scaled GIF dimensions too large: {}x{}", out_w, out_h));
    }

    // 1. 同一フレーム結合 & 差分バウンディングボックス算出
    struct PreparedFrame {
        frame_idx: usize,
        prev_idx: Option<usize>,
        delay_cs: u16,
        min_vx: usize,
        min_vy: usize,
        crop_vw: usize,
        crop_vh: usize,
    }

    let mut prepared: Vec<PreparedFrame> = Vec::with_capacity(frames.len());
    for idx in 0..frames.len() {
        // 30FPS 正確な周期: 30ms, 30ms, 40ms (3フレームで100ms = 0.1秒)
        let delay_cs: u16 = if idx % 3 == 2 { 4 } else { 3 };

        if idx == 0 {
            prepared.push(PreparedFrame {
                frame_idx: 0,
                prev_idx: None,
                delay_cs,
                min_vx: 0,
                min_vy: 0,
                crop_vw: width,
                crop_vh: height,
            });
            continue;
        }

        let prev = &frames[idx - 1];
        let curr = &frames[idx];

        let mut min_vx = width;
        let mut min_vy = height;
        let mut max_vx = 0usize;
        let mut max_vy = 0usize;
        let mut changed = false;

        for y in 0..height {
            let row_offset = y * width * 4;
            for x in 0..width {
                let p = row_offset + x * 4;
                if curr[p..p + 3] != prev[p..p + 3] {
                    if x < min_vx {
                        min_vx = x;
                    }
                    if x > max_vx {
                        max_vx = x;
                    }
                    if y < min_vy {
                        min_vy = y;
                    }
                    if y > max_vy {
                        max_vy = y;
                    }
                    changed = true;
                }
            }
        }

        if !changed {
            // 前のフレームと完全一致する場合は前フレームの delay を加算してフレーム自体を省略
            if let Some(last) = prepared.last_mut() {
                last.delay_cs = last.delay_cs.saturating_add(delay_cs);
                continue;
            }
        }

        prepared.push(PreparedFrame {
            frame_idx: idx,
            prev_idx: Some(idx - 1),
            delay_cs,
            min_vx,
            min_vy,
            crop_vw: max_vx - min_vx + 1,
            crop_vh: max_vy - min_vy + 1,
        });
    }

    // 2. 全フレームのユニーク RGB 色数を調査（最大255色以内ならグローバルパレット高速パスを使用）
    // インデックス 0 は差分透過色用として予約
    let mut color_to_index: std::collections::HashMap<[u8; 3], u8> =
        std::collections::HashMap::with_capacity(64);
    let mut global_palette: Vec<u8> = vec![0, 0, 0]; // index 0 = 透過用ダミー黒
    let mut fits_in_global_palette = true;

    'scan: for f in frames {
        for px in f.chunks_exact(4) {
            let rgb = [px[0], px[1], px[2]];
            if !color_to_index.contains_key(&rgb) {
                let next_idx = global_palette.len() / 3;
                if next_idx >= 256 {
                    fits_in_global_palette = false;
                    break 'scan;
                }
                color_to_index.insert(rgb, next_idx as u8);
                global_palette.extend_from_slice(&rgb);
            }
        }
    }

    let mut out = Vec::new();
    {
        let init_palette: &[u8] = if fits_in_global_palette {
            &global_palette
        } else {
            &[]
        };
        let mut encoder = gif::Encoder::new(&mut out, out_w as u16, out_h as u16, init_palette)
            .map_err(|e| format!("GIF Encoder init error: {:?}", e))?;
        encoder
            .set_repeat(gif::Repeat::Infinite)
            .map_err(|e| format!("GIF set_repeat error: {:?}", e))?;

        for pf in &prepared {
            let curr = &frames[pf.frame_idx];
            let prev_opt = pf.prev_idx.map(|pi| &frames[pi]);
            let left = (pf.min_vx * scale) as u16;
            let top = (pf.min_vy * scale) as u16;
            let f_w = (pf.crop_vw * scale) as u16;
            let f_h = (pf.crop_vh * scale) as u16;

            if fits_in_global_palette {
                let mut indexed_pixels = vec![0u8; (f_w as usize) * (f_h as usize)];
                let stride = f_w as usize;

                for vy in 0..pf.crop_vh {
                    let src_y = pf.min_vy + vy;
                    let src_row = src_y * width * 4;
                    for vx in 0..pf.crop_vw {
                        let src_x = pf.min_vx + vx;
                        let p = src_row + src_x * 4;
                        let rgb = [curr[p], curr[p + 1], curr[p + 2]];

                        let color_idx = if let Some(prev) = prev_opt {
                            if prev[p..p + 3] == rgb {
                                0u8 // 未変更ピクセルは透過インデックス 0
                            } else {
                                *color_to_index.get(&rgb).unwrap_or(&1)
                            }
                        } else {
                            *color_to_index.get(&rgb).unwrap_or(&1)
                        };

                        if scale == 1 {
                            indexed_pixels[vy * stride + vx] = color_idx;
                        } else {
                            let base_dy = vy * scale;
                            let base_dx = vx * scale;
                            for sy in 0..scale {
                                let dst_row = (base_dy + sy) * stride + base_dx;
                                indexed_pixels[dst_row..dst_row + scale].fill(color_idx);
                            }
                        }
                    }
                }

                let gif_frame = gif::Frame {
                    delay: pf.delay_cs,
                    dispose: gif::DisposalMethod::Keep,
                    transparent: if prev_opt.is_some() { Some(0) } else { None },
                    needs_user_input: false,
                    top,
                    left,
                    width: f_w,
                    height: f_h,
                    interlaced: false,
                    palette: None,
                    buffer: std::borrow::Cow::Owned(indexed_pixels),
                };
                encoder
                    .write_frame(&gif_frame)
                    .map_err(|e| format!("GIF write_frame error: {:?}", e))?;
            } else {
                // 256色を超えるフレームが含まれる場合のフォールバック（NeuQuant 量子化）
                let mut sub_rgba = vec![0u8; (f_w as usize) * (f_h as usize) * 4];
                let stride_bytes = (f_w as usize) * 4;

                for vy in 0..pf.crop_vh {
                    let src_y = pf.min_vy + vy;
                    let src_row = src_y * width * 4;
                    for vx in 0..pf.crop_vw {
                        let src_x = pf.min_vx + vx;
                        let p = src_row + src_x * 4;
                        let px = if let Some(prev) = prev_opt {
                            if prev[p..p + 3] == curr[p..p + 3] {
                                [0, 0, 0, 0] // 透過
                            } else {
                                [curr[p], curr[p + 1], curr[p + 2], 255]
                            }
                        } else {
                            [curr[p], curr[p + 1], curr[p + 2], 255]
                        };

                        let base_dy = vy * scale;
                        let base_dx = vx * scale;
                        for sy in 0..scale {
                            let dst_row_start = (base_dy + sy) * stride_bytes;
                            for sx in 0..scale {
                                let target = dst_row_start + (base_dx + sx) * 4;
                                sub_rgba[target..target + 4].copy_from_slice(&px);
                            }
                        }
                    }
                }

                let mut gif_frame = gif::Frame::from_rgba_speed(f_w, f_h, &mut sub_rgba, 10);
                gif_frame.left = left;
                gif_frame.top = top;
                gif_frame.delay = pf.delay_cs;
                gif_frame.dispose = gif::DisposalMethod::Keep;
                encoder
                    .write_frame(&gif_frame)
                    .map_err(|e| format!("GIF write_frame (quantized) error: {:?}", e))?;
            }
        }
    }

    Ok((out, out_w, out_h, frames.len()))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_gif_from_recorder(
    recorder: &mut GifRecorder,
    scale: usize,
    custom_path: Option<&std::path::Path>,
) -> Result<(String, usize, usize, usize, f32), String> {
    if recorder.is_empty() {
        return Err("GIF buffer is empty".to_string());
    }
    let duration_secs = recorder.duration_secs();
    let frame_vec: Vec<Vec<u8>> = recorder.frames.iter().cloned().collect();
    let (gif_bytes, out_w, out_h, num_frames) =
        encode_gif_frames(&frame_vec, recorder.width, recorder.height, scale)?;

    let resolved_path = preview::resolve_output_path(
        custom_path,
        std::path::Path::new("screenshots"),
        "screenshot",
        "gif",
    );
    if let Some(parent) = resolved_path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create GIF output dir: {}", e))?;
    }
    let filepath = resolved_path.to_string_lossy().into_owned();

    std::fs::write(&resolved_path, gif_bytes)
        .map_err(|e| format!("Failed to write GIF file: {}", e))?;

    recorder.manual_recording = false;
    Ok((filepath, out_w, out_h, num_frames, duration_secs))
}

// ==========================================
// ネイティブ環境エントリポイント (`uk` CLI)
// ==========================================
#[cfg(not(target_arch = "wasm32"))]
fn build_capture_on_event_path(
    script_path: &std::path::Path,
    screenshot_output: Option<&cli::OutputTarget>,
    event_name: &str,
    frame_count: u64,
) -> std::path::PathBuf {
    let stem = script_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("game");
    let safe_ev: String = event_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let filename = format!("{}_event_{}_f{}.png", stem, safe_ev, frame_count);
    let base_dir = match screenshot_output {
        Some(cli::OutputTarget::Path(p)) => {
            let s = p.to_string_lossy();
            if p.is_dir() || s.ends_with('/') || s.ends_with('\\') {
                p.clone()
            } else {
                p.parent()
                    .filter(|par| !par.as_os_str().is_empty())
                    .unwrap_or_else(|| std::path::Path::new("screenshots"))
                    .to_path_buf()
            }
        }
        _ => std::path::PathBuf::from("screenshots"),
    };
    base_dir.join(filename)
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
async fn run_native_with_hot_reload(
    script_path: std::path::PathBuf,
    script_args: Vec<String>,
    named_args: std::collections::BTreeMap<String, String>,
    initial_source: String,
    initial_tail: String,
    initial_mrb: Vec<u8>,
    initial_error: Option<ScriptError>,
    screenshot_output: Option<cli::OutputTarget>,
    screenshot_gif: bool,
    screenshot_strip: bool,
    screenshot_frames: u32,
    start_frame: u32,
    strip_step: u32,
    gacha: bool,
    inputs_path: Option<PathBuf>,
    record_output: Option<cli::OutputTarget>,
    seed: Option<u64>,
    trace_output: Option<PathBuf>,
    trace_vars: Vec<String>,
    capture_on: Vec<String>,
    capture_pad: u32,
) {
    let input_script: Option<InputScript> = match inputs_path.as_ref() {
        Some(p) => match load_input_script_file(p) {
            Ok(s) => Some(s),
            Err(err) => {
                eprintln!("[uk run] {}", err);
                std::process::exit(1);
            }
        },
        None => None,
    };
    let effective_seed = seed
        .or_else(|| input_script.as_ref().and_then(|s| s.seed))
        .or_else(|| {
            if record_output.is_some() {
                Some(generate_recording_seed())
            } else if input_script.is_some() {
                Some(DEFAULT_REPLAY_SEED)
            } else {
                None
            }
        });
    if let Some(s) = effective_seed {
        engine_srand(s);
    }
    let mut input_recorder: Option<InputRecorder> = record_output.as_ref().map(|target| {
        let out_path = resolve_record_output_path(&script_path, target);
        let rec_seed = effective_seed.unwrap_or(DEFAULT_REPLAY_SEED);
        prevent_quit();
        println!(
            "[record] Recording inputs to {} (seed={}, press F10 to save snapshot or close window to finish)",
            out_path.display(),
            rec_seed
        );
        InputRecorder::new(rec_seed, out_path)
    });
    let mut prev_record_mouse: Option<(i32, i32)> = None;
    let capture_on_active = !capture_on.is_empty();
    let trace_enabled = trace_output.is_some() || capture_on_active;
    let ephemeral_save_unless_env = screenshot_output.is_some() || capture_on_active;
    let mut captured_events: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut current_error: Option<ScriptError> = initial_error;
    let mut runtime_opt: Option<Box<GameRuntime>> = None;
    let mut cur_virt_w = SCREEN_WIDTH as u32;
    let mut cur_virt_h = SCREEN_HEIGHT as u32;

    miniquad::window::set_ime_enabled(false);

    if current_error.is_none() {
        let initial_config = parse_config_from_source(&initial_source);
        match GameRuntime::new_with_named_args(
            &initial_tail,
            &initial_mrb,
            false,
            &script_args,
            &named_args,
            script_path.parent(),
            ephemeral_save_unless_env,
        ) {
            Ok(rt) => {
                if initial_config != AppConfig::default() {
                    let mut cfg = rt.config.borrow_mut();
                    *cfg = initial_config;
                    rt.draw_state.borrow_mut().screen_w = cfg.screen_width as i32;
                    rt.draw_state.borrow_mut().screen_h = cfg.screen_height as i32;
                }
                cur_virt_w = rt.config.borrow().screen_width;
                cur_virt_h = rt.config.borrow().screen_height;
                if trace_enabled {
                    rt.trace_state.borrow_mut().enabled = true;
                }
                runtime_opt = Some(Box::new(rt));
            }
            Err(e) => {
                eprintln!("[uk run] Runtime error in `{}`:\n{}", script_path.display(), e.full_message);
                current_error = Some(e);
            }
        }
    }

    let (mut render_target, mut virtual_camera) = create_virtual_screen(cur_virt_w, cur_virt_h);
    if let Some(ref mut rt) = runtime_opt {
        rt.preload_audio().await;
    }

    let is_auto_gif = screenshot_output.is_some() && screenshot_gif;
    let is_auto_strip = screenshot_output.is_some() && screenshot_strip;
    let max_gif_frames = if is_auto_gif {
        ((screenshot_frames as usize) / (GIF_CAPTURE_INTERVAL as usize) + 2)
            .max(DEFAULT_GIF_MAX_FRAMES)
    } else {
        DEFAULT_GIF_MAX_FRAMES
    };
    let mut gif_recorder = GifRecorder::new(cur_virt_w as usize, cur_virt_h as usize, max_gif_frames);
    let mut strip_frames: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut strip_dims: (usize, usize) = (cur_virt_w as usize, cur_virt_h as usize);
    let mut capture_strip_window =
        CaptureOnStripWindow::new(capture_pad, cur_virt_w as usize, cur_virt_h as usize);
    let strip_step_u64 = (strip_step.max(1)) as u64;
    let mut fuzzer = InputFuzzer::new(0xdeadbeef);
    let start_frame_u64 = (start_frame.max(1)) as u64;
    let end_frame_u64 = start_frame_u64
        .saturating_add(screenshot_frames.max(1) as u64)
        .saturating_sub(1);

    let mut last_snapshot = bundle::get_script_and_resources_snapshot(&script_path);
    let mut frame_count: u64 = 0;
    let mut reload_banner_frames: u32 = 0;
    let mut reload_banner_text: String = "HOT RELOADED".to_string();
    let mut error_overlay_frames: u32 = 0;

    loop {
        if input_recorder.is_some() && is_quit_requested() {
            if let Some(ref tp) = trace_output
                && let Some(ref rt) = runtime_opt
            {
                if let Err(err) = save_trace_json_file(tp, &rt.trace_state.borrow(), effective_seed)
                {
                    eprintln!("[trace] Failed: {}", err);
                } else {
                    println!("[trace] Saved to {}", tp.display());
                }
            }
            if let Some(ref mut rec) = input_recorder {
                match rec.flush_to_file() {
                    Ok(path) => {
                        println!(
                            "[record] Saved to {} ({} frames, {} entries, seed={})",
                            path.display(),
                            rec.total_frames,
                            rec.run_count(),
                            rec.seed
                        );
                    }
                    Err(err) => {
                        eprintln!("[record] Failed: {}", err);
                        std::process::exit(1);
                    }
                }
            }
            std::process::exit(0);
        }

        frame_count = frame_count.wrapping_add(1);

        // リスタート要求判定（ショートカットキー F5 / Ctrl+R / Cmd+R、または Ruby スクリプトからの restart / reset 呼び出し）
        let restart_requested = is_restart_key_pressed()
            || runtime_opt.as_ref().map_or(false, |rt| rt.is_restart_requested());

        if restart_requested {
            if let Some(s) = effective_seed {
                engine_srand(s);
            }
            if let Some(ref mut rec) = input_recorder {
                frame_count = 1;
                rec.reset(effective_seed.unwrap_or(DEFAULT_REPLAY_SEED));
                prev_record_mouse = None;
            }
            last_snapshot = bundle::get_script_and_resources_snapshot(&script_path);
            match cli::compile_ruby_script_file(&script_path) {
                Ok((new_source, new_tail, new_mrb)) => {
                    let new_parsed_config = parse_config_from_source(&new_source);
                    match GameRuntime::new_with_named_args(&new_tail, &new_mrb, false, &script_args, &named_args, script_path.parent(), ephemeral_save_unless_env) {
                        Ok(mut new_rt) => {
                            if new_parsed_config != AppConfig::default() {
                                let mut cfg = new_rt.config.borrow_mut();
                                *cfg = new_parsed_config;
                                new_rt.draw_state.borrow_mut().screen_w = cfg.screen_width as i32;
                                new_rt.draw_state.borrow_mut().screen_h = cfg.screen_height as i32;
                            }
                            new_rt.preload_audio().await;
                            miniquad::window::set_ime_enabled(false);
                            println!("[uk run] Restarted `{}`", script_path.display());
                            current_error = None;
                            error_overlay_frames = 0;
                            reload_banner_text = "RESTARTED".to_string();
                            reload_banner_frames = 60;

                            let (new_w, new_h) = {
                                let cfg = new_rt.config.borrow();
                                (cfg.screen_width, cfg.screen_height)
                            };
                            if new_w != cur_virt_w || new_h != cur_virt_h {
                                cur_virt_w = new_w;
                                cur_virt_h = new_h;
                                let (rt_screen, cam) = create_virtual_screen(cur_virt_w, cur_virt_h);
                                render_target = rt_screen;
                                virtual_camera = cam;
                            }
                            if trace_enabled {
                                if let Some(ref prev_rt) = runtime_opt {
                                    *new_rt.trace_state.borrow_mut() =
                                        prev_rt.trace_state.borrow().clone();
                                }
                                new_rt.trace_state.borrow_mut().enabled = true;
                            }
                            runtime_opt = Some(Box::new(new_rt));
                        }
                        Err(restart_err) => {
                            eprintln!(
                                "[uk run] Restart error in `{}`:\n{}",
                                script_path.display(),
                                restart_err.full_message
                            );
                            current_error = Some(restart_err);
                            error_overlay_frames = ERROR_OVERLAY_DURATION_FRAMES;
                        }
                    }
                }
                Err(e) => {
                    eprintln!(
                        "[uk run] Compile error on restart in `{}`:\n{}",
                        script_path.display(),
                        e
                    );
                    current_error = Some(ScriptError {
                        title: "Syntax / Compilation Error".to_string(),
                        backtrace: Vec::new(),
                        full_message: e,
                    });
                    error_overlay_frames = ERROR_OVERLAY_DURATION_FRAMES;
                }
            }
        } else if frame_count.is_multiple_of(15) {
            // 15フレーム (~0.25秒) ごとにスクリプトファイルおよび外部リソースの変更を検知してホットリロード / 再スタート
            let current_snapshot = bundle::get_script_and_resources_snapshot(&script_path);
            if current_snapshot != last_snapshot {
                last_snapshot = current_snapshot;
                match cli::compile_ruby_script_file(&script_path) {
                    Ok((new_source, new_tail, new_mrb)) => {
                        let new_parsed_config = parse_config_from_source(&new_source);
                        if let Some(ref mut rt) = runtime_opt {
                            // 既存ランタイムがある場合はホットリロード（コード更新＆状態保持）を試みる
                            if new_parsed_config != AppConfig::default() {
                                let mut cfg = rt.config.borrow_mut();
                                *cfg = new_parsed_config.clone();
                            }
                            match rt.hot_reload(&new_tail, &new_mrb) {
                                Ok(()) => {
                                    rt.preload_audio().await;
                                    miniquad::window::set_ime_enabled(false);
                                    println!("[uk run] Hot-reloaded `{}`", script_path.display());
                                    current_error = None;
                                    error_overlay_frames = 0;
                                    reload_banner_text = "HOT RELOADED".to_string();
                                    reload_banner_frames = 60;
                                    let (new_w, new_h) = {
                                        let cfg = rt.config.borrow();
                                        (cfg.screen_width, cfg.screen_height)
                                    };
                                    if new_w != cur_virt_w || new_h != cur_virt_h {
                                        cur_virt_w = new_w;
                                        cur_virt_h = new_h;
                                        let (rt_screen, cam) = create_virtual_screen(cur_virt_w, cur_virt_h);
                                        render_target = rt_screen;
                                        virtual_camera = cam;
                                    }
                                }
                                Err(_e) => {
                                    // hot_reload に失敗した場合はインスタンス再生成での復帰を試みる
                                    match GameRuntime::new_with_named_args(&new_tail, &new_mrb, false, &script_args, &named_args, script_path.parent(), ephemeral_save_unless_env) {
                                        Ok(mut new_rt) => {
                                            if new_parsed_config != AppConfig::default() {
                                                let mut cfg = new_rt.config.borrow_mut();
                                                *cfg = new_parsed_config;
                                                new_rt.draw_state.borrow_mut().screen_w = cfg.screen_width as i32;
                                                new_rt.draw_state.borrow_mut().screen_h = cfg.screen_height as i32;
                                            }
                                            new_rt.preload_audio().await;
                                            miniquad::window::set_ime_enabled(false);
                                            println!("[uk run] Restarted `{}`", script_path.display());
                                            current_error = None;
                                            error_overlay_frames = 0;
                                            reload_banner_text = "RESTARTED".to_string();
                                            reload_banner_frames = 60;

                                            let (new_w, new_h) = {
                                                let cfg = new_rt.config.borrow();
                                                (cfg.screen_width, cfg.screen_height)
                                            };
                                            if new_w != cur_virt_w || new_h != cur_virt_h {
                                                cur_virt_w = new_w;
                                                cur_virt_h = new_h;
                                                let (rt_screen, cam) = create_virtual_screen(cur_virt_w, cur_virt_h);
                                                render_target = rt_screen;
                                                virtual_camera = cam;
                                            }
                                            if trace_enabled {
                                if let Some(ref prev_rt) = runtime_opt {
                                    *new_rt.trace_state.borrow_mut() =
                                        prev_rt.trace_state.borrow().clone();
                                }
                                new_rt.trace_state.borrow_mut().enabled = true;
                            }
                            runtime_opt = Some(Box::new(new_rt));
                                        }
                                        Err(restart_err) => {
                                            eprintln!(
                                                "[uk run] Hot-reload and restart error in `{}`:\n{}",
                                                script_path.display(),
                                                restart_err.full_message
                                            );
                                            current_error = Some(restart_err);
                                            error_overlay_frames = ERROR_OVERLAY_DURATION_FRAMES;
                                        }
                                    }
                                }
                            }
                        } else {
                            // ランタイムが未初期化だった場合（初回エラー等）は新規生成
                            match GameRuntime::new_with_named_args(&new_tail, &new_mrb, false, &script_args, &named_args, script_path.parent(), ephemeral_save_unless_env) {
                                Ok(mut new_rt) => {
                                    if new_parsed_config != AppConfig::default() {
                                        let mut cfg = new_rt.config.borrow_mut();
                                        *cfg = new_parsed_config;
                                        new_rt.draw_state.borrow_mut().screen_w = cfg.screen_width as i32;
                                        new_rt.draw_state.borrow_mut().screen_h = cfg.screen_height as i32;
                                    }
                                    new_rt.preload_audio().await;
                                    miniquad::window::set_ime_enabled(false);
                                    println!("[uk run] Restarted `{}`", script_path.display());
                                    current_error = None;
                                    error_overlay_frames = 0;
                                    reload_banner_text = "RESTARTED".to_string();
                                    reload_banner_frames = 60;

                                    let (new_w, new_h) = {
                                        let cfg = new_rt.config.borrow();
                                        (cfg.screen_width, cfg.screen_height)
                                    };
                                    if new_w != cur_virt_w || new_h != cur_virt_h {
                                        cur_virt_w = new_w;
                                        cur_virt_h = new_h;
                                        let (rt_screen, cam) = create_virtual_screen(cur_virt_w, cur_virt_h);
                                        render_target = rt_screen;
                                        virtual_camera = cam;
                                    }
                                    if trace_enabled {
                                if let Some(ref prev_rt) = runtime_opt {
                                    *new_rt.trace_state.borrow_mut() =
                                        prev_rt.trace_state.borrow().clone();
                                }
                                new_rt.trace_state.borrow_mut().enabled = true;
                            }
                            runtime_opt = Some(Box::new(new_rt));
                                }
                                Err(e) => {
                                    eprintln!(
                                        "[uk run] Restart runtime error in `{}`:\n{}",
                                        script_path.display(),
                                        e.full_message
                                    );
                                    current_error = Some(e);
                                    error_overlay_frames = ERROR_OVERLAY_DURATION_FRAMES;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        eprintln!(
                            "[uk run] Compile error in `{}`:\n{}",
                            script_path.display(),
                            e
                        );
                        current_error = Some(ScriptError {
                            title: "Syntax / Compilation Error".to_string(),
                            backtrace: Vec::new(),
                            full_message: e,
                        });
                        error_overlay_frames = ERROR_OVERLAY_DURATION_FRAMES;
                    }
                }
            }
        }

        if let Some(ref rt) = runtime_opt {
            if is_key_pressed(KeyCode::F3) {
                let mut cfg = rt.config.borrow_mut();
                cfg.show_fps = !cfg.show_fps;
            }
        }

        if runtime_opt.is_none() {
            if let Some(ref err) = current_error {
                render_error_screen(err);
            }
        } else if let Some(ref mut rt) = runtime_opt {
            if trace_enabled {
                rt.trace_state.borrow_mut().begin_frame(frame_count);
            }
            let (frame_btns, frame_mouse) = if let Some(ref script) = input_script {
                let (btns, mouse) = script.inputs_for_frame(frame_count);
                rt.input_state.borrow_mut().set_frame_inputs(btns.clone(), mouse);
                (btns, mouse)
            } else if gacha {
                let btns = fuzzer.next_frame();
                rt.input_state.borrow_mut().set_frame_buttons(btns.clone());
                if let Some(ref mut rec) = input_recorder {
                    rec.record_frame(frame_count, btns.clone(), None);
                }
                (btns, None)
            } else if let Some(ref mut rec) = input_recorder {
                let (btns, mouse) =
                    sample_live_record_inputs(rt, cur_virt_w, cur_virt_h, &mut prev_record_mouse);
                rec.record_frame(frame_count, btns.clone(), mouse);
                (btns, mouse)
            } else {
                (Vec::new(), None)
            };

            if let Err(err) = rt.call_update_result() {
                if current_error.as_ref() != Some(&err) {
                    eprintln!("{}", err.full_message);
                }
                current_error = Some(err);
                error_overlay_frames = ERROR_OVERLAY_DURATION_FRAMES;
            }
            rt.process_audio().await;

            set_camera(&virtual_camera);
            rt.set_screen_camera(Some(copy_camera(&virtual_camera)));
            if let Err(err) = rt.call_draw_result() {
                if current_error.as_ref() != Some(&err) {
                    eprintln!("{}", err.full_message);
                }
                current_error = Some(err);
                error_overlay_frames = ERROR_OVERLAY_DURATION_FRAMES;
            }

            let mut frame_matched_events: Vec<String> = Vec::new();
            if capture_on_active {
                let ts = rt.trace_state.borrow();
                for ev in &ts.current_events {
                    let norm = ev.name.trim_start_matches(':');
                    if capture_on.iter().any(|target| target == norm)
                        && !captured_events.contains(norm)
                        && !frame_matched_events.iter().any(|m| m == norm)
                    {
                        frame_matched_events.push(norm.to_string());
                    }
                }
            }

            if trace_enabled {
                let vars = collect_trace_vars_from_vm(
                    &rt.vm,
                    rt.current_scene.as_ref(),
                    &trace_vars,
                );
                rt.trace_state
                    .borrow_mut()
                    .end_frame(&frame_btns, frame_mouse, vars);
            }

            let show_fps = rt.config.borrow().show_fps;
            present_virtual_screen(
                &render_target,
                cur_virt_w,
                cur_virt_h,
                reload_banner_frames,
                &reload_banner_text,
                show_fps,
            );
            reload_banner_frames = reload_banner_frames.saturating_sub(1);

            if is_key_pressed(KeyCode::F8) {
                gif_recorder.reset(cur_virt_w as usize, cur_virt_h as usize);
                println!("[gif] Recording start point reset (F8)");
                reload_banner_text = "GIF REC START (F8)".to_string();
                reload_banner_frames = 60;
            }

            if frame_count >= start_frame_u64
                && (frame_count - start_frame_u64).is_multiple_of(GIF_CAPTURE_INTERVAL)
            {
                gif_recorder.push_render_target_frame(&render_target);
            }

            if !capture_on_active
                && is_auto_strip
                && frame_count >= start_frame_u64
                && frame_count <= end_frame_u64
                && (frame_count - start_frame_u64).is_multiple_of(strip_step_u64)
            {
                let (w, h, upright) = capture_render_target_upright(&render_target);
                if strip_dims != (w, h) {
                    strip_frames.clear();
                    strip_dims = (w, h);
                }
                strip_frames.push((frame_count, upright));
            }

            if capture_on_active {
                let scale = rt
                    .config
                    .borrow()
                    .window_scale
                    .round()
                    .max(1.0) as usize;
                let event_fired_this_frame = !frame_matched_events.is_empty();
                if is_auto_strip
                    && (capture_pad > 0
                        || event_fired_this_frame
                        || capture_strip_window.is_pending_post())
                {
                    let (w, h, upright) = capture_render_target_upright(&render_target);
                    capture_strip_window.on_frame(
                        frame_count,
                        w,
                        h,
                        upright,
                        event_fired_this_frame,
                    );
                }
                if event_fired_this_frame {
                    if is_auto_strip {
                        for ev_name in &frame_matched_events {
                            captured_events.insert(ev_name.clone());
                        }
                        println!(
                            "[capture-on] Captured event(s) {:?} at frame {} for strip (pad +/-{}F)",
                            frame_matched_events, frame_count, capture_pad
                        );
                    } else {
                        for ev_name in &frame_matched_events {
                            let ev_path = build_capture_on_event_path(
                                &script_path,
                                screenshot_output.as_ref(),
                                ev_name,
                                frame_count,
                            );
                            match save_screenshot_from_render_target(
                                &render_target,
                                scale,
                                Some(&ev_path),
                            ) {
                                Ok((path, out_w, out_h)) => {
                                    println!(
                                        "[capture-on] Saved event :{} at frame {} -> {} ({}x{}, {}x)",
                                        ev_name, frame_count, path, out_w, out_h, scale
                                    );
                                    captured_events.insert(ev_name.clone());
                                }
                                Err(err) => {
                                    eprintln!("[capture-on] Failed to save event :{}: {}", ev_name, err);
                                    std::process::exit(1);
                                }
                            }
                        }
                    }
                }

                let all_events_captured = captured_events.len() >= capture_on.len();
                let waiting_post_pad = is_auto_strip && capture_strip_window.is_pending_post();
                let reached_max_frames = frame_count >= end_frame_u64;
                if (all_events_captured && !waiting_post_pad) || reached_max_frames {
                    if let Some(ref mut rec) = input_recorder {
                        match rec.flush_to_file() {
                            Ok(path) => {
                                println!(
                                    "[record] Saved to {} ({} frames, {} entries, seed={})",
                                    path.display(),
                                    rec.total_frames,
                                    rec.run_count(),
                                    rec.seed
                                );
                            }
                            Err(err) => {
                                eprintln!("[record] Failed: {}", err);
                                std::process::exit(1);
                            }
                        }
                    }
                    if let Some(ref tp) = trace_output {
                        if let Err(err) =
                            save_trace_json_file(tp, &rt.trace_state.borrow(), effective_seed)
                        {
                            eprintln!("[trace] Failed: {}", err);
                            std::process::exit(1);
                        }
                        println!("[trace] Saved to {}", tp.display());
                    }
                    if is_auto_strip {
                        if capture_strip_window.frames.is_empty() {
                            println!(
                                "[capture-on] No target events fired within {} frames; skipping strip output.",
                                frame_count
                            );
                            std::process::exit(0);
                        }
                        let strip_scale = if capture_strip_window.dims.0 < 128
                            && capture_strip_window.dims.1 < 128
                        {
                            2
                        } else {
                            1
                        };
                        let captured_count = capture_strip_window.frames.len();
                        let explicit_path = screenshot_output
                            .as_ref()
                            .and_then(|t| t.as_explicit_path());
                        match save_filmstrip_png(
                            &capture_strip_window.frames,
                            capture_strip_window.dims.0,
                            capture_strip_window.dims.1,
                            strip_scale,
                            &script_path,
                            explicit_path,
                        ) {
                            Ok((path, out_w, out_h)) => {
                                println!(
                                    "[strip] Auto saved to {} ({}x{}, {} frame(s), pad +/-{}F) at frame {}",
                                    path, out_w, out_h, captured_count, capture_pad, frame_count
                                );
                                std::process::exit(0);
                            }
                            Err(err) => {
                                eprintln!("[strip] Auto filmstrip failed: {}", err);
                                std::process::exit(1);
                            }
                        }
                    } else {
                        if all_events_captured {
                            println!(
                                "[capture-on] Captured all {} target event(s) at frame {}",
                                capture_on.len(),
                                frame_count
                            );
                        } else {
                            println!(
                                "[capture-on] Reached max {} frames (captured {}/{} event(s))",
                                frame_count,
                                captured_events.len(),
                                capture_on.len()
                            );
                        }
                        std::process::exit(0);
                    }
                }
            } else if let Some(ref auto_target) = screenshot_output {
                if frame_count >= end_frame_u64 {
                    if let Some(ref mut rec) = input_recorder {
                        match rec.flush_to_file() {
                            Ok(path) => {
                                println!(
                                    "[record] Saved to {} ({} frames, {} entries, seed={})",
                                    path.display(),
                                    rec.total_frames,
                                    rec.run_count(),
                                    rec.seed
                                );
                            }
                            Err(err) => {
                                eprintln!("[record] Failed: {}", err);
                                std::process::exit(1);
                            }
                        }
                    }
                    if let Some(ref tp) = trace_output {
                        if let Err(err) =
                            save_trace_json_file(tp, &rt.trace_state.borrow(), effective_seed)
                        {
                            eprintln!("[trace] Failed: {}", err);
                            std::process::exit(1);
                        }
                        println!("[trace] Saved to {}", tp.display());
                    }
                    let scale = rt
                        .config
                        .borrow()
                        .window_scale
                        .round()
                        .max(1.0) as usize;
                    let explicit_path = auto_target.as_explicit_path();
                    if is_auto_strip {
                        if strip_frames.is_empty() {
                            let (w, h, upright) = capture_render_target_upright(&render_target);
                            strip_dims = (w, h);
                            strip_frames.push((frame_count, upright));
                        }
                        let strip_scale = if strip_dims.0 < 128 && strip_dims.1 < 128 {
                            2
                        } else {
                            1
                        };
                        let captured_count = strip_frames.len();
                        match save_filmstrip_png(
                            &strip_frames,
                            strip_dims.0,
                            strip_dims.1,
                            strip_scale,
                            &script_path,
                            explicit_path,
                        ) {
                            Ok((path, out_w, out_h)) => {
                                println!(
                                    "[strip] Auto saved to {} ({}x{}, {} frames, step {}) at frame {}",
                                    path, out_w, out_h, captured_count, strip_step_u64, frame_count
                                );
                                std::process::exit(0);
                            }
                            Err(err) => {
                                eprintln!("[strip] Auto filmstrip failed: {}", err);
                                std::process::exit(1);
                            }
                        }
                    } else if is_auto_gif {
                        if gif_recorder.is_empty() {
                            gif_recorder.push_render_target_frame(&render_target);
                        }
                        match save_gif_from_recorder(&mut gif_recorder, scale, explicit_path) {
                            Ok((path, out_w, out_h, num_frames, secs)) => {
                                println!(
                                    "[gif] Auto saved to {} ({}x{}, {}x, {} frames / {:.1}s) at frame {}",
                                    path, out_w, out_h, scale, num_frames, secs, frame_count
                                );
                                std::process::exit(0);
                            }
                            Err(err) => {
                                eprintln!("[gif] Auto GIF recording failed: {}", err);
                                std::process::exit(1);
                            }
                        }
                    } else {
                        match save_screenshot_from_render_target(
                            &render_target,
                            scale,
                            explicit_path,
                        ) {
                            Ok((path, out_w, out_h)) => {
                                println!(
                                    "[screenshot] Auto saved to {} ({}x{}, {}x) after {} frames",
                                    path, out_w, out_h, scale, frame_count
                                );
                                std::process::exit(0);
                            }
                            Err(err) => {
                                eprintln!("[screenshot] Auto screenshot failed: {}", err);
                                std::process::exit(1);
                            }
                        }
                    }
                }
            }

            if is_key_pressed(KeyCode::F10)
                && let Some(ref mut rec) = input_recorder
            {
                match rec.flush_to_file() {
                    Ok(path) => {
                        println!(
                            "[record] Saved snapshot to {} ({} frames, {} entries, seed={})",
                            path.display(),
                            rec.total_frames,
                            rec.run_count(),
                            rec.seed
                        );
                        reload_banner_text = format!("RECORD SAVED: {}", path.display());
                        reload_banner_frames = 90;
                    }
                    Err(err) => {
                        eprintln!("[record] Failed: {}", err);
                    }
                }
            }

            let shift_down = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
            let save_gif_pressed =
                is_key_pressed(KeyCode::F9) || (is_key_pressed(KeyCode::F12) && shift_down);
            let save_png_pressed = is_key_pressed(KeyCode::F12) && !shift_down;

            if save_gif_pressed {
                let scale = rt
                    .config
                    .borrow()
                    .window_scale
                    .round()
                    .max(1.0) as usize;
                if gif_recorder.is_empty() {
                    gif_recorder.push_render_target_frame(&render_target);
                }
                match save_gif_from_recorder(&mut gif_recorder, scale, None) {
                    Ok((path, out_w, out_h, num_frames, secs)) => {
                        println!(
                            "[gif] Saved to {} ({}x{}, {}x, {} frames / {:.1}s)",
                            path, out_w, out_h, scale, num_frames, secs
                        );
                        reload_banner_text = format!("GIF SAVED: {} ({:.1}s)", path, secs);
                        reload_banner_frames = 90;
                    }
                    Err(err) => {
                        eprintln!("[gif] Failed: {}", err);
                    }
                }
            } else if save_png_pressed {
                let scale = rt
                    .config
                    .borrow()
                    .window_scale
                    .round()
                    .max(1.0) as usize;
                match save_screenshot_from_render_target(&render_target, scale, None) {
                    Ok((path, out_w, out_h)) => {
                        println!("[screenshot] Saved to {} ({}x{}, {}x)", path, out_w, out_h, scale);
                        reload_banner_text = format!("SCREENSHOT: {} ({}x)", path, scale);
                        reload_banner_frames = 90;
                    }
                    Err(err) => {
                        eprintln!("[screenshot] Failed: {}", err);
                    }
                }
            }

            if error_overlay_frames > 0 {
                if let Some(ref err) = current_error {
                    render_error_overlay(err);
                }
                error_overlay_frames = error_overlay_frames.saturating_sub(1);
                if error_overlay_frames == 0 {
                    current_error = None;
                }
            }
        }

        next_frame().await;
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn run_embedded_game_with_args(
    tail_data: String,
    mrb_bytes: Vec<u8>,
    script_args: Vec<String>,
) {
    let mut runtime = match GameRuntime::new_with_args(&tail_data, &mrb_bytes, false, &script_args) {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("{}", e.full_message);
            return;
        }
    };

    let (mut virt_w, mut virt_h) = {
        let cfg = runtime.config.borrow();
        (cfg.screen_width, cfg.screen_height)
    };
    miniquad::window::set_ime_enabled(false);
    let (mut render_target, mut virtual_camera) = create_virtual_screen(virt_w, virt_h);
    runtime.preload_audio().await;
    let mut gif_recorder = GifRecorder::new(virt_w as usize, virt_h as usize, DEFAULT_GIF_MAX_FRAMES);
    let mut frame_count: u64 = 0;
    let mut reload_banner_frames: u32 = 0;
    let mut reload_banner_text: String = String::new();

    loop {
        frame_count = frame_count.wrapping_add(1);

        if is_key_pressed(KeyCode::F3) {
            let mut cfg = runtime.config.borrow_mut();
            cfg.show_fps = !cfg.show_fps;
        }

        if is_restart_key_pressed() || runtime.is_restart_requested() {
            match GameRuntime::new_with_args(&tail_data, &mrb_bytes, false, &script_args) {
                Ok(mut new_rt) => {
                    new_rt.preload_audio().await;
                    reload_banner_text = "RESTARTED".to_string();
                    reload_banner_frames = 60;
                    let (new_w, new_h) = {
                        let cfg = new_rt.config.borrow();
                        (cfg.screen_width, cfg.screen_height)
                    };
                    if new_w != virt_w || new_h != virt_h {
                        virt_w = new_w;
                        virt_h = new_h;
                        let (rt_screen, cam) = create_virtual_screen(virt_w, virt_h);
                        render_target = rt_screen;
                        virtual_camera = cam;
                    }
                    runtime = new_rt;
                }
                Err(e) => {
                    eprintln!("[embedded] Restart error: {}", e.full_message);
                }
            }
        }

        runtime.call_update();
        runtime.process_audio().await;

        set_camera(&virtual_camera);
        runtime.set_screen_camera(Some(copy_camera(&virtual_camera)));
        runtime.call_draw();

        let show_fps = runtime.config.borrow().show_fps;
        present_virtual_screen(
            &render_target,
            virt_w,
            virt_h,
            reload_banner_frames,
            &reload_banner_text,
            show_fps,
        );
        reload_banner_frames = reload_banner_frames.saturating_sub(1);

        if is_key_pressed(KeyCode::F8) {
            gif_recorder.reset(virt_w as usize, virt_h as usize);
            println!("[gif] Recording start point reset (F8)");
            reload_banner_text = "GIF REC START (F8)".to_string();
            reload_banner_frames = 60;
        }

        if frame_count.is_multiple_of(GIF_CAPTURE_INTERVAL) {
            gif_recorder.push_render_target_frame(&render_target);
        }

        let shift_down = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let save_gif_pressed =
            is_key_pressed(KeyCode::F9) || (is_key_pressed(KeyCode::F12) && shift_down);
        let save_png_pressed = is_key_pressed(KeyCode::F12) && !shift_down;

        if save_gif_pressed {
            let scale = runtime
                .config
                .borrow()
                .window_scale
                .round()
                .max(1.0) as usize;
            if gif_recorder.is_empty() {
                gif_recorder.push_render_target_frame(&render_target);
            }
            match save_gif_from_recorder(&mut gif_recorder, scale, None) {
                Ok((path, out_w, out_h, num_frames, secs)) => {
                    println!(
                        "[gif] Saved to {} ({}x{}, {}x, {} frames / {:.1}s)",
                        path, out_w, out_h, scale, num_frames, secs
                    );
                    reload_banner_text = format!("GIF SAVED: {} ({:.1}s)", path, secs);
                    reload_banner_frames = 90;
                }
                Err(err) => {
                    eprintln!("[gif] Failed: {}", err);
                }
            }
        } else if save_png_pressed {
            let scale = runtime
                .config
                .borrow()
                .window_scale
                .round()
                .max(1.0) as usize;
            match save_screenshot_from_render_target(&render_target, scale, None) {
                Ok((path, out_w, out_h)) => {
                    println!("[screenshot] Saved to {} ({}x{}, {}x)", path, out_w, out_h, scale);
                    reload_banner_text = format!("SCREENSHOT: {} ({}x)", path, scale);
                    reload_banner_frames = 90;
                }
                Err(err) => {
                    eprintln!("[screenshot] Failed: {}", err);
                }
            }
        }

        next_frame().await;
    }
}

/// `uk check` 時のサウンド定義構文・未定義シンボル/ID 静的検証を行う
#[cfg(not(target_arch = "wasm32"))]
fn verify_sound_definitions_and_calls(
    full_source: &str,
    tail_data: &str,
    runtime: &GameRuntime,
) -> Result<(), String> {
    let (ruby_code, _) = bundle::split_ruby_source_and_tail(full_source);
    let (defined_sfx, defined_music): (
        std::collections::HashSet<sound::SoundKey>,
        std::collections::HashSet<sound::SoundKey>,
    ) = {
        let bank = runtime.sound_bank.borrow();
        (
            bank.sfx.keys().cloned().collect(),
            bank.music.keys().cloned().collect(),
        )
    };

    let mut errors = sound::validate_tail_sounds(tail_data, &defined_sfx);
    errors.extend(sound::validate_ruby_sound_calls(
        ruby_code,
        &defined_sfx,
        &defined_music,
    ));

    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("Sound validation error(s):\n  - {}", errors.join("\n  - ")))
    }
}

/// Ruby スクリプト文字列をコンパイルし、ヘッドレス環境で指定フレーム数だけ `update` / `draw` を実行して
/// 構文エラーや `NoMethodError` 等の実行時例外が発生しないかを検証する（デフォルトでガチャキー入力検証を含む）。
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_ruby_script_headless(full_source: &str, frames: u32) -> Result<(), String> {
    verify_ruby_script_headless_ex(full_source, frames, true)
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub struct HeadlessReplayOptions<'a> {
    pub inputs: Option<&'a InputScript>,
    pub seed: Option<u64>,
    pub trace_output: Option<&'a std::path::Path>,
    pub trace_vars: &'a [String],
    pub stats: bool,
    pub no_draw: bool,
    pub stop_on_event: Vec<String>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct HeadlessCheckReport {
    pub warnings: Vec<String>,
    pub stats: Option<StatsCollector>,
    pub frames: u32,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct MultiSeedCheckReport {
    pub seed_reports: Vec<(u64, HeadlessCheckReport)>,
    pub summary: MultiSeedStatsSummary,
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_stats_scene_name(runtime: &GameRuntime) -> String {
    if let Some(ref scene_obj) = runtime.current_scene
        && let RValue::Instance(ref inst) = scene_obj.value
    {
        return inst.class.module.sym_id.name.to_string();
    }
    if let Some(ref st) = runtime.trace_state.borrow().current_state {
        if let Some(save::SaveValue::String(s)) = st.get("scene")
            && !s.is_empty()
        {
            return s.clone();
        }
        if let Some(val) = st.get("stage") {
            return match val {
                save::SaveValue::String(s) if !s.is_empty() => s.clone(),
                save::SaveValue::Int(n) => format!("stage:{}", n),
                _ => "default".to_string(),
            };
        }
    }
    for key in ["$scene", "$stage"] {
        if let Some(obj) = runtime.vm.globals.get(key) {
            match &obj.value {
                RValue::Symbol(sym) => return sym.name.trim_start_matches(':').to_string(),
                RValue::String(s, _) => {
                    let st = String::from_utf8_lossy(&s.borrow()).to_string();
                    if !st.is_empty() {
                        return st;
                    }
                }
                RValue::Integer(n) if key == "$stage" => return format!("stage:{}", n),
                _ => {}
            }
        }
    }
    "default".to_string()
}

#[cfg(not(target_arch = "wasm32"))]
fn run_verification_hooks(
    runtime: &mut GameRuntime,
    run_once_hooks: bool,
) -> Result<Vec<(String, Option<save::SaveValue>)>, String> {
    let mut hook_names: Vec<&str> = Vec::with_capacity(3);
    if run_once_hooks {
        hook_names.push("uk_verify_once");
    }
    hook_names.push("uk_verify");
    hook_names.push("check_balance");
    let mut results = Vec::new();
    for hook_name in hook_names {
        if let Some(proc_rc) = class_find_method(&runtime.vm.object_class, hook_name) {
            let args: Vec<Rc<RObject>> = if proc_accepts_one_arg(&proc_rc) {
                vec![runtime
                    .current_scene
                    .clone()
                    .unwrap_or_else(|| Rc::new(RObject::nil()))]
            } else {
                Vec::new()
            };
            let val = mrb_funcall(&mut runtime.vm, None, hook_name, &args).map_err(|_| {
                let err = ScriptError::from_vm(&mut runtime.vm, hook_name);
                format!(
                    "Verification hook `{}` failed: {}",
                    hook_name, err.full_message
                )
            })?;
            if matches!(val.value, RValue::Bool(false)) {
                return Err(format!("Verification hook `{}` returned false", hook_name));
            }
            let summary_val = match val.value {
                RValue::Nil | RValue::Bool(true) => None,
                _ => robject_to_save_value(val.as_ref(), 0).ok(),
            };
            results.push((hook_name.to_string(), summary_val));
        }
    }
    Ok(results)
}

#[cfg(not(target_arch = "wasm32"))]
fn run_headless_check_loop_with_replay(
    full_source: &str,
    runtime: &mut GameRuntime,
    frames: u32,
    gacha: bool,
    replay_opts: &HeadlessReplayOptions<'_>,
    run_once_hooks: bool,
) -> Result<HeadlessCheckReport, String> {
    runtime.check_diagnostics.borrow_mut().enabled = true;
    let trace_file_enabled = replay_opts.trace_output.is_some();
    let stats_enabled = replay_opts.stats;
    let stop_on_event_active = !replay_opts.stop_on_event.is_empty();
    let trace_state_enabled = trace_file_enabled || stats_enabled || stop_on_event_active;
    runtime.trace_state.borrow_mut().enabled = trace_state_enabled;
    {
        let mut sc = runtime.stats_collector.borrow_mut();
        sc.enabled = stats_enabled;
        sc.no_draw = replay_opts.no_draw;
    }

    let effective_seed = replay_opts
        .seed
        .or_else(|| replay_opts.inputs.and_then(|s| s.seed))
        .or_else(|| {
            if replay_opts.inputs.is_some() {
                Some(DEFAULT_REPLAY_SEED)
            } else {
                None
            }
        });

    let mut fuzzer = InputFuzzer::new(0xdeadbeef);
    let mut executed_frames: u32 = 0;
    for frame in 1..=frames {
        executed_frames = frame;
        if trace_state_enabled {
            runtime.trace_state.borrow_mut().begin_frame(frame as u64);
        }
        if stats_enabled {
            runtime.stats_collector.borrow_mut().begin_frame();
        }
        let sfx_before = if stats_enabled {
            runtime.sound_bank.borrow().total_sfx_triggers
        } else {
            0
        };

        let (btns, mouse, input_desc) = if let Some(script) = replay_opts.inputs {
            let (btns, mouse) = script.inputs_for_frame(frame as u64);
            let desc = format!(
                "[{}]",
                btns.iter()
                    .map(|b| b.as_name())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            runtime.input_state.borrow_mut().set_frame_inputs(btns.clone(), mouse);
            (btns, mouse, desc)
        } else if gacha {
            let btns = fuzzer.next_frame();
            let desc = format!(
                "[{}]",
                btns.iter()
                    .map(|b| b.as_name())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            runtime.input_state.borrow_mut().set_frame_buttons(btns.clone());
            (btns, None, desc)
        } else {
            (Vec::new(), None, "[]".to_string())
        };

        runtime.call_update_result().map_err(|e| {
            if gacha || replay_opts.inputs.is_some() {
                format!(
                    "Runtime error at frame {} in `update` (inputs: {}): {}",
                    frame, input_desc, e.full_message
                )
            } else {
                format!(
                    "Runtime error at frame {} in `update`: {}",
                    frame, e.full_message
                )
            }
        })?;
        if !replay_opts.no_draw {
            runtime
                .call_draw_result()
                .map_err(|e| format!("Runtime error at frame {} in `draw`: {}", frame, e.full_message))?;
        }

        if stats_enabled {
            let sfx_after = runtime.sound_bank.borrow().total_sfx_triggers;
            let frame_sfx = sfx_after.saturating_sub(sfx_before);
            let scene_name = resolve_stats_scene_name(runtime);
            let events = runtime.trace_state.borrow().current_events.clone();
            runtime
                .stats_collector
                .borrow_mut()
                .end_frame(&scene_name, frame_sfx, &events);
        }

        let should_stop = if stop_on_event_active {
            let ts = runtime.trace_state.borrow();
            ts.current_events.iter().any(|ev| {
                let norm = ev.name.trim_start_matches(':');
                replay_opts.stop_on_event.iter().any(|target| target == norm)
            })
        } else {
            false
        };

        if trace_file_enabled {
            let vars = collect_trace_vars_from_vm(
                &runtime.vm,
                runtime.current_scene.as_ref(),
                replay_opts.trace_vars,
            );
            runtime
                .trace_state
                .borrow_mut()
                .end_frame(&btns, mouse, vars);
        }

        if should_stop {
            break;
        }
    }

    let hook_results = run_verification_hooks(runtime, run_once_hooks)?;
    if stats_enabled {
        runtime.stats_collector.borrow_mut().verify_hook_results = hook_results;
    }

    if let Some(trace_path) = replay_opts.trace_output {
        save_trace_json_file(trace_path, &runtime.trace_state.borrow(), effective_seed)?;
    }

    let mut warnings = runtime.check_diagnostics.borrow().warnings.clone();
    warnings.extend(runtime.tilemap_store.borrow().warnings.iter().cloned());
    let (ruby_code, _) = bundle::split_ruby_source_and_tail(full_source);
    warnings.extend(collect_invalid_button_symbol_warnings(ruby_code));
    warnings.extend(collect_unused_resource_warnings(
        full_source,
        runtime,
        replay_opts.no_draw,
    ));
    warnings.extend(collect_oversized_bg_warnings(runtime));
    let stats = if stats_enabled {
        Some(runtime.stats_collector.borrow().clone())
    } else {
        None
    };
    Ok(HeadlessCheckReport {
        warnings,
        stats,
        frames: executed_frames,
    })
}

/// ガチャキー（擬似ボタン連打）の有効・無効を指定可能なヘッドレス検証（警告リスト付き）。
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_ruby_script_headless_with_warnings(
    full_source: &str,
    frames: u32,
    gacha: bool,
) -> Result<Vec<String>, String> {
    let (tail_data, mrb_bytes) =
        cli::compile_ruby_script_str_with_filename(full_source, Some("game.rb"))?;

    let run_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || -> Result<Vec<String>, String> {
            let mut runtime =
                GameRuntime::new(&tail_data, &mrb_bytes, true).map_err(|e| e.full_message)?;
            verify_sound_definitions_and_calls(full_source, &tail_data, &runtime)?;
            run_headless_check_loop_with_replay(
                full_source,
                &mut runtime,
                frames,
                gacha,
                &HeadlessReplayOptions::default(),
                true,
            )
            .map(|r| r.warnings)
        },
    ));

    match run_res {
        Ok(inner_res) => inner_res,
        Err(payload) => {
            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                s.to_string()
            } else if let Some(s) = payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "Internal VM panic occurred during verification".to_string()
            };
            Err(format!("Runtime panic in mrubyedge VM: {}", msg))
        }
    }
}

/// ガチャキー（擬似ボタン連打）の有効・無効を指定可能なヘッドレス検証。
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_ruby_script_headless_ex(
    full_source: &str,
    frames: u32,
    gacha: bool,
) -> Result<(), String> {
    verify_ruby_script_headless_with_warnings(full_source, frames, gacha).map(|_| ())
}

/// 指定ファイルから外部リソース等を含めて読み込み、構文エラーや実行時例外が発生しないかを検証する。
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_ruby_script_file_headless(
    path: &Path,
    frames: u32,
    gacha: bool,
) -> Result<(), String> {
    verify_ruby_script_file_headless_with_args(
        path,
        frames,
        gacha,
        &[],
        &std::collections::BTreeMap::new(),
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub fn verify_ruby_script_file_headless_with_args(
    path: &Path,
    frames: u32,
    gacha: bool,
    script_args: &[String],
    named_args: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    verify_ruby_script_file_headless_with_args_and_warnings(
        path,
        frames,
        gacha,
        script_args,
        named_args,
    )
    .map(|_| ())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn verify_ruby_script_file_headless_with_args_and_warnings(
    path: &Path,
    frames: u32,
    gacha: bool,
    script_args: &[String],
    named_args: &std::collections::BTreeMap<String, String>,
) -> Result<Vec<String>, String> {
    verify_ruby_script_file_headless_with_replay(
        path,
        frames,
        gacha,
        script_args,
        named_args,
        &HeadlessReplayOptions::default(),
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub fn verify_ruby_script_file_headless_with_replay(
    path: &Path,
    frames: u32,
    gacha: bool,
    script_args: &[String],
    named_args: &std::collections::BTreeMap<String, String>,
    replay_opts: &HeadlessReplayOptions<'_>,
) -> Result<Vec<String>, String> {
    verify_ruby_script_file_headless_with_report(
        path,
        frames,
        gacha,
        script_args,
        named_args,
        replay_opts,
    )
    .map(|r| r.warnings)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn verify_ruby_script_file_headless_with_report(
    path: &Path,
    frames: u32,
    gacha: bool,
    script_args: &[String],
    named_args: &std::collections::BTreeMap<String, String>,
    replay_opts: &HeadlessReplayOptions<'_>,
) -> Result<HeadlessCheckReport, String> {
    if !path.exists() {
        return Err(format!("Target script '{}' not found.", path.display()));
    }
    let effective_seed = replay_opts
        .seed
        .or_else(|| replay_opts.inputs.and_then(|s| s.seed))
        .or_else(|| {
            if replay_opts.inputs.is_some() {
                Some(DEFAULT_REPLAY_SEED)
            } else {
                None
            }
        });
    if let Some(s) = effective_seed {
        engine_srand(s);
    }
    let (source, tail_data, mrb_bytes) = cli::compile_ruby_script_file(path)?;
    let mut runtime = GameRuntime::new_with_named_args_and_no_draw(
        &tail_data,
        &mrb_bytes,
        true,
        script_args,
        named_args,
        path.parent(),
        false,
        replay_opts.no_draw,
    )
    .map_err(|e| e.full_message)?;
    verify_sound_definitions_and_calls(&source, &tail_data, &runtime)?;
    run_headless_check_loop_with_replay(&source, &mut runtime, frames, gacha, replay_opts, true)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn format_multi_seed_progress(done: usize, total: usize, elapsed_secs: f64) -> String {
    format!(
        "[uk check --seeds] {}/{} seeds done ({:.1}s)",
        done, total, elapsed_secs
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub fn verify_ruby_script_file_headless_multi_seed(
    path: &Path,
    frames: u32,
    gacha: bool,
    script_args: &[String],
    named_args: &std::collections::BTreeMap<String, String>,
    seeds: &[u64],
    replay_opts: &HeadlessReplayOptions<'_>,
    jobs: usize,
) -> Result<MultiSeedCheckReport, String> {
    verify_ruby_script_file_headless_multi_seed_with_progress(
        path,
        frames,
        gacha,
        script_args,
        named_args,
        seeds,
        replay_opts,
        jobs,
        false,
    )
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
pub fn verify_ruby_script_file_headless_multi_seed_with_progress(
    path: &Path,
    frames: u32,
    gacha: bool,
    script_args: &[String],
    named_args: &std::collections::BTreeMap<String, String>,
    seeds: &[u64],
    replay_opts: &HeadlessReplayOptions<'_>,
    jobs: usize,
    show_progress: bool,
) -> Result<MultiSeedCheckReport, String> {
    if !path.exists() {
        return Err(format!("Target script '{}' not found.", path.display()));
    }
    if seeds.is_empty() {
        return Err("No seeds provided for multi-seed verification.".to_string());
    }
    // コンパイル・末尾リソース解析は最初の 1 回だけ行う
    let (source, tail_data, mrb_bytes) = cli::compile_ruby_script_file(path)?;

    let total_seeds = seeds.len();
    let start_time = std::time::Instant::now();
    let progress_step = (total_seeds / 20).max(1);
    let progress_state = std::sync::Mutex::new((0usize, start_time));
    let report_progress = || {
        if !show_progress || total_seeds <= 1 {
            return;
        }
        if let Ok(mut guard) = progress_state.lock() {
            guard.0 += 1;
            let done = guard.0;
            let now = std::time::Instant::now();
            let should_emit = done == total_seeds
                || total_seeds <= 30
                || done % progress_step == 0
                || now.duration_since(guard.1) >= std::time::Duration::from_secs(1);
            if should_emit {
                guard.1 = now;
                eprintln!(
                    "{}",
                    format_multi_seed_progress(done, total_seeds, start_time.elapsed().as_secs_f64())
                );
            }
        }
    };

    let run_one_seed =
        |idx: usize, seed: u64, check_sound: bool| -> Result<(u64, HeadlessCheckReport), String> {
            let run_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || -> Result<(u64, HeadlessCheckReport), String> {
                    engine_srand(seed);
                    let mut runtime = GameRuntime::new_with_named_args_and_no_draw(
                        &tail_data,
                        &mrb_bytes,
                        true,
                        script_args,
                        named_args,
                        path.parent(),
                        false,
                        replay_opts.no_draw,
                    )
                    .map_err(|e| format!("[seed={}] {}", seed, e.full_message))?;

                    if check_sound {
                        verify_sound_definitions_and_calls(&source, &tail_data, &runtime)?;
                    }

                    let per_seed_opts = HeadlessReplayOptions {
                        inputs: replay_opts.inputs,
                        seed: Some(seed),
                        trace_output: replay_opts.trace_output,
                        trace_vars: replay_opts.trace_vars,
                        stats: true,
                        no_draw: replay_opts.no_draw,
                        stop_on_event: replay_opts.stop_on_event.clone(),
                    };
                    let report = run_headless_check_loop_with_replay(
                        &source,
                        &mut runtime,
                        frames,
                        gacha,
                        &per_seed_opts,
                        idx == 0,
                    )
                    .map_err(|err| format!("[seed={}] {}", seed, err))?;
                    Ok((seed, report))
                },
            ));
            match run_res {
                Ok(res) => res,
                Err(payload) => {
                    let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                        s.to_string()
                    } else if let Some(s) = payload.downcast_ref::<String>() {
                        s.clone()
                    } else {
                        "Internal VM panic occurred during verification".to_string()
                    };
                    Err(format!(
                        "[seed={}] Runtime panic in mrubyedge VM: {}",
                        seed, msg
                    ))
                }
            }
        };

    let mut seed_reports: Vec<(u64, HeadlessCheckReport)> = Vec::with_capacity(seeds.len());
    let mut per_seed_stats: Vec<StatsCollector> = Vec::with_capacity(seeds.len());

    let effective_jobs = jobs.max(1).min(seeds.len());
    if effective_jobs <= 1 {
        for (idx, &seed) in seeds.iter().enumerate() {
            let (s, report) = run_one_seed(idx, seed, idx == 0)?;
            report_progress();
            if let Some(ref st) = report.stats {
                per_seed_stats.push(st.clone());
            }
            seed_reports.push((s, report));
        }
    } else {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        let next_idx = AtomicUsize::new(0);
        let has_error = AtomicBool::new(false);
        let slots: Mutex<Vec<Option<Result<(u64, HeadlessCheckReport), String>>>> =
            Mutex::new((0..seeds.len()).map(|_| None).collect());

        std::thread::scope(|scope| {
            for _ in 0..effective_jobs {
                scope.spawn(|| {
                    loop {
                        if has_error.load(Ordering::Relaxed) {
                            break;
                        }
                        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                        if idx >= seeds.len() {
                            break;
                        }
                        let seed = seeds[idx];
                        let res = run_one_seed(idx, seed, idx == 0);
                        if res.is_err() {
                            has_error.store(true, Ordering::Relaxed);
                        } else {
                            report_progress();
                        }
                        if let Ok(mut guard) = slots.lock() {
                            guard[idx] = Some(res);
                        }
                    }
                });
            }
        });

        let results = slots
            .into_inner()
            .unwrap_or_else(|e| e.into_inner());
        for (idx, slot) in results.into_iter().enumerate() {
            let res = slot.unwrap_or_else(|| {
                Err(format!(
                    "[seed={}] Worker did not produce a result",
                    seeds[idx]
                ))
            })?;
            let (s, report) = res;
            if let Some(ref st) = report.stats {
                per_seed_stats.push(st.clone());
            }
            seed_reports.push((s, report));
        }
    }

    let summary = MultiSeedStatsSummary::aggregate(&per_seed_stats, frames, replay_opts.no_draw);
    Ok(MultiSeedCheckReport {
        seed_reports,
        summary,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let action = match cli::parse_cli_args(std::env::args()) {
        Ok(act) => act,
        Err(err) => {
            eprintln!("Error: {}", err);
            std::process::exit(1);
        }
    };

    match action {
        cli::CliAction::Help => {
            cli::print_help();
        }
        cli::CliAction::Version => {
            cli::print_version();
        }
        cli::CliAction::New(opts) => {
            if let Err(err) = cli::cmd_new(&opts) {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        }
        cli::CliAction::Generate {
            prompt,
            output_path,
            model,
            api_key,
        } => {
            if let Err(err) = cli::cmd_generate(
                &prompt,
                output_path.as_deref(),
                model.as_deref(),
                api_key.as_deref(),
            ) {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        }
        cli::CliAction::Examples { dest_dir } => {
            if let Err(err) = cli::cmd_examples(&dest_dir) {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        }
        cli::CliAction::UpdateDocs { dir } => {
            if let Err(err) = cli::cmd_update_docs(&dir) {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        }
        cli::CliAction::SaveInit {
            script_path,
            save_id,
            rotate,
            print_only,
        } => {
            if let Err(err) = cli::cmd_save_init(
                script_path.as_deref(),
                save_id.as_deref(),
                rotate,
                print_only,
            ) {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        }
        cli::CliAction::Edit { kind, target_path } => {
            if kind == cli::EditorKind::All {
                let _ = cli::spawn_editor_processes(cli::EditorKind::Tilemap, &target_path);
            }
            let (editor_src, editor_filename) = match kind {
                cli::EditorKind::Sprite | cli::EditorKind::All => {
                    (cli::EMBEDDED_SPRITE_EDITOR, "sprite_editor.rb")
                }
                cli::EditorKind::Tilemap => {
                    (cli::EMBEDDED_TILEMAP_EDITOR, "tilemap_editor.rb")
                }
            };
            let (tail_data, mrb_bytes) =
                match cli::compile_ruby_script_str_with_filename(editor_src, Some(editor_filename)) {
                    Ok(res) => res,
                    Err(err) => {
                        eprintln!("Failed to compile built-in editor: {}", err);
                        std::process::exit(1);
                    }
                };
            let parsed_cfg = parse_config_from_source(editor_src);
            let title = format!("{} - {}", parsed_cfg.title, target_path.display());
            let args = vec![target_path.to_string_lossy().to_string()];
            macroquad::Window::from_config(
                window_conf_with_title_and_size(
                    &title,
                    parsed_cfg.window_width(),
                    parsed_cfg.window_height(),
                ),
                run_embedded_game_with_args(tail_data, mrb_bytes, args),
            );
        }
        cli::CliAction::Check {
            script_path,
            script_args,
            named_args,
            frames,
            gacha,
            strict,
            stats,
            no_draw,
            quiet,
            inputs_path,
            seed,
            seeds,
            jobs,
            trace_output,
            trace_vars,
            stop_on_event,
        } => {
            let loaded_inputs = match inputs_path.as_ref() {
                Some(p) => match load_input_script_file(p) {
                    Ok(s) => Some(s),
                    Err(err) => {
                        eprintln!("✗ [uk check] {}", err);
                        std::process::exit(1);
                    }
                },
                None => None,
            };
            let replay_opts = HeadlessReplayOptions {
                inputs: loaded_inputs.as_ref(),
                seed,
                trace_output: trace_output.as_deref(),
                trace_vars: &trace_vars,
                stats,
                no_draw,
                stop_on_event: stop_on_event.clone(),
            };
            if let Some(seed_list) = seeds {
                let effective_jobs = jobs.unwrap_or(1);
                match verify_ruby_script_file_headless_multi_seed_with_progress(
                    &script_path,
                    frames,
                    gacha,
                    &script_args,
                    &named_args,
                    &seed_list,
                    &replay_opts,
                    effective_jobs,
                    !quiet,
                ) {
                    Ok(multi_report) => {
                        let mut first_warn_seed: Option<(u64, usize)> = None;
                        let mut emitted_warnings = std::collections::HashSet::new();
                        for (s, rep) in &multi_report.seed_reports {
                            if !rep.warnings.is_empty() && first_warn_seed.is_none() {
                                first_warn_seed = Some((*s, rep.warnings.len()));
                            }
                            for w in &rep.warnings {
                                if emitted_warnings.insert(w.clone()) {
                                    eprintln!("[seed={}] {}", s, w);
                                }
                            }
                        }
                        if strict
                            && let Some((warn_seed, warn_count)) = first_warn_seed
                        {
                            eprintln!(
                                "✗ [uk check] Strict mode failed for '{}' at seed {}: {} warning(s) found.",
                                script_path.display(),
                                warn_seed,
                                warn_count
                            );
                            std::process::exit(1);
                        }
                        if let Some(ref tp) = trace_output {
                            println!("[trace] Saved to {}", tp.display());
                        }
                        println!(
                            "{}",
                            multi_report
                                .summary
                                .format_summary(&script_path.display().to_string())
                        );
                        let mut flags: Vec<String> = Vec::new();
                        if loaded_inputs.is_some() {
                            flags.push("deterministic input replay".to_string());
                        } else if gacha {
                            flags.push("gacha-key mash mode".to_string());
                        }
                        if no_draw {
                            flags.push("no-draw".to_string());
                        }
                        if effective_jobs > 1 {
                            flags.push(format!("jobs={}", effective_jobs.min(seed_list.len())));
                        }
                        if !stop_on_event.is_empty() {
                            flags.push(format!("stop-on-event={}", stop_on_event.join(",")));
                        }
                        let mode_str = if flags.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", flags.join(", "))
                        };
                        println!(
                            "✓ [uk check] '{}': {} seed(s) x {} frame(s) headless verification succeeded{}.",
                            script_path.display(),
                            seed_list.len(),
                            frames,
                            mode_str
                        );
                    }
                    Err(err) => {
                        eprintln!(
                            "✗ [uk check] Multi-seed verification failed for '{}':\n{}",
                            script_path.display(),
                            err
                        );
                        std::process::exit(1);
                    }
                }
            } else {
                match verify_ruby_script_file_headless_with_report(
                    &script_path,
                    frames,
                    gacha,
                    &script_args,
                    &named_args,
                    &replay_opts,
                ) {
                    Ok(report) => {
                        for w in &report.warnings {
                            eprintln!("{}", w);
                        }
                        if strict && !report.warnings.is_empty() {
                            eprintln!(
                                "✗ [uk check] Strict mode failed for '{}': {} warning(s) found.",
                                script_path.display(),
                                report.warnings.len()
                            );
                            std::process::exit(1);
                        }
                        let mut flags: Vec<String> = Vec::new();
                        if loaded_inputs.is_some() {
                            flags.push("deterministic input replay".to_string());
                        } else if gacha {
                            flags.push("gacha-key mash mode".to_string());
                        }
                        if no_draw {
                            flags.push("no-draw".to_string());
                        }
                        if !stop_on_event.is_empty() {
                            flags.push(format!("stop-on-event={}", stop_on_event.join(",")));
                        }
                        let mode_str = if flags.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", flags.join(", "))
                        };
                        if let Some(ref tp) = trace_output {
                            println!("[trace] Saved to {}", tp.display());
                        }
                        if let Some(ref st) = report.stats {
                            println!("{}", st.format_summary(&script_path.display().to_string()));
                        }
                        println!(
                            "✓ [uk check] '{}': Syntax and {} frame(s) headless execution verified successfully{}.",
                            script_path.display(),
                            report.frames,
                            mode_str
                        );
                    }
                    Err(err) => {
                        eprintln!(
                            "✗ [uk check] Verification failed for '{}':\n{}",
                            script_path.display(),
                            err
                        );
                        std::process::exit(1);
                    }
                }
            }
        }
        act @ cli::CliAction::PreviewSpr { .. } => {
            let live = act.is_live_preview();
            if let cli::CliAction::PreviewSpr {
                script_path,
                target,
                output,
                scale,
                check_only,
                quiet,
            } = act
            {
                if live {
                    let title = match &target {
                        Some(t) => format!("Usakame Preview - {} ({})", script_path.display(), t),
                        None => format!("Usakame Preview - {}", script_path.display()),
                    };
                    macroquad::Window::from_config(
                        window_conf_with_title_and_size(&title, 960, 640),
                        preview::run_live_preview_spr(script_path, target, scale),
                    );
                } else if let Err(err) = preview::cmd_preview_spr(
                    &script_path,
                    target.as_deref(),
                    output.as_ref().and_then(|o| o.as_explicit_path()),
                    scale,
                    check_only,
                    quiet,
                ) {
                    eprintln!("Error: {}", err);
                    std::process::exit(1);
                }
            }
        }
        act @ cli::CliAction::PreviewSfx { .. } => {
            let live = act.is_live_preview();
            if let cli::CliAction::PreviewSfx {
                script_path,
                target,
                output,
                wav_output,
                play,
                watch,
                check_only,
                quiet,
            } = act
            {
                if live {
                    let src_label = script_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "game.rb".to_string());
                    let title = match &target {
                        Some(t) => format!("Usakame Preview - {} ({})", src_label, t),
                        None => format!("Usakame Preview - {}", src_label),
                    };
                    macroquad::Window::from_config(
                        window_conf_with_title_and_size(&title, 960, 640),
                        preview::run_live_preview_sfx(script_path, target),
                    );
                } else if let Err(err) = preview::cmd_preview_sfx_full(
                    script_path.as_deref(),
                    target.as_deref(),
                    output.as_ref(),
                    wav_output.as_ref(),
                    play,
                    watch,
                    check_only,
                    quiet,
                ) {
                    eprintln!("Error: {}", err);
                    std::process::exit(1);
                }
            }
        }
        act @ cli::CliAction::PreviewMap { .. } => {
            let live = act.is_live_preview();
            if let cli::CliAction::PreviewMap {
                script_path,
                target,
                output,
                scale,
                grid,
                check_only,
                quiet,
            } = act
            {
                if live {
                    let title = match &target {
                        Some(t) => format!("Usakame Preview - {} ({})", script_path.display(), t),
                        None => format!("Usakame Preview - {}", script_path.display()),
                    };
                    macroquad::Window::from_config(
                        window_conf_with_title_and_size(&title, 960, 640),
                        preview::run_live_preview_map(script_path, target, scale),
                    );
                } else if let Err(err) = preview::cmd_preview_map(
                    &script_path,
                    target.as_deref(),
                    output.as_ref().and_then(|o| o.as_explicit_path()),
                    scale,
                    grid,
                    check_only,
                    quiet,
                ) {
                    eprintln!("Error: {}", err);
                    std::process::exit(1);
                }
            }
        }
        cli::CliAction::Build {
            script_path,
            output_path,
        } => {
            if let Err(err) = cli::cmd_build(&script_path, output_path.as_deref()) {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        }
        cli::CliAction::Browser {
            script_path,
            port,
            host,
            pad,
            open_browser,
        } => {
            if let Err(err) =
                cli::cmd_browser(&script_path, port, host.as_deref(), pad, open_browser)
            {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        }
        cli::CliAction::ExportWeb {
            output_dir,
            scripts,
            thumb_mode,
            thumb_frame,
            title,
            pad,
            release_wasm,
            portal_scripts,
            portal_css,
        } => {
            if let Err(err) = cli::cmd_export_web(
                &output_dir,
                &scripts,
                thumb_mode,
                thumb_frame,
                title.as_deref(),
                pad,
                release_wasm,
                &portal_scripts,
                &portal_css,
            ) {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        }
        cli::CliAction::Encode {
            image_path,
            start_id,
            tile_size,
        } => {
            if let Err(err) = cli::cmd_encode(&image_path, start_id, tile_size) {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        }
        cli::CliAction::Pack {
            script_path,
            output_path,
            resize_bg,
            max_bg_size,
        } => {
            let opts = bundle::PackOptions {
                resize_bg,
                max_bg_size,
            };
            if let Err(err) = cli::cmd_pack_with_options(&script_path, output_path.as_deref(), &opts) {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        }
        cli::CliAction::Unpack { script_path } => {
            if let Err(err) = cli::cmd_unpack(&script_path) {
                eprintln!("Error: {}", err);
                std::process::exit(1);
            }
        }
        cli::CliAction::RunWithEdit {
            script_path,
            script_args,
            named_args,
            editor_kind,
        } => {
            let _editor_children = cli::spawn_editor_processes(editor_kind, &script_path);
            let compile_res = cli::compile_ruby_script_file(&script_path);
            let initial_error = match &compile_res {
                Ok(_) => None,
                Err(err) => {
                    eprintln!("[uk run] Initial compilation error in `{}`:\n{}", script_path.display(), err);
                    Some(ScriptError {
                        title: "Syntax / Compilation Error".to_string(),
                        backtrace: Vec::new(),
                        full_message: err.clone(),
                    })
                }
            };
            let (initial_source, tail_data, mrb_bytes) = compile_res.unwrap_or_else(|_| (String::new(), String::new(), Vec::new()));
            let parsed_cfg = parse_config_from_source(&initial_source);
            let title = if parsed_cfg.title != "Usakame Retro Engine" {
                parsed_cfg.title.clone()
            } else {
                format!("Usakame - {}", script_path.display())
            };
            macroquad::Window::from_config(
                window_conf_with_title_and_size(&title, parsed_cfg.window_width(), parsed_cfg.window_height()),
                run_native_with_hot_reload(
                    script_path,
                    script_args,
                    named_args,
                    initial_source,
                    tail_data,
                    mrb_bytes,
                    initial_error,
                    None,
                    false,
                    false,
                    10,
                    1,
                    15,
                    false,
                    None,
                    None,
                    None,
                    None,
                    Vec::new(),
                    Vec::new(),
                    2,
                ),
            );
        }
        cli::CliAction::Run {
            script_path,
            script_args,
            named_args,
            screenshot_output,
            screenshot_gif,
            screenshot_strip,
            screenshot_frames,
            start_frame,
            strip_step,
            gacha,
            inputs_path,
            record_output,
            seed,
            trace_output,
            trace_vars,
            capture_on,
            capture_pad,
        } => {
            let compile_res = cli::compile_ruby_script_file(&script_path);
            let initial_error = match &compile_res {
                Ok(_) => None,
                Err(err) => {
                    eprintln!("[uk run] Initial compilation error in `{}`:\n{}", script_path.display(), err);
                    Some(ScriptError {
                        title: "Syntax / Compilation Error".to_string(),
                        backtrace: Vec::new(),
                        full_message: err.clone(),
                    })
                }
            };
            let (initial_source, tail_data, mrb_bytes) = compile_res.unwrap_or_else(|_| (String::new(), String::new(), Vec::new()));
            let parsed_cfg = parse_config_from_source(&initial_source);
            let title = if parsed_cfg.title != "Usakame Retro Engine" {
                parsed_cfg.title.clone()
            } else {
                format!("Usakame - {}", script_path.display())
            };
            macroquad::Window::from_config(
                window_conf_with_title_and_size(&title, parsed_cfg.window_width(), parsed_cfg.window_height()),
                run_native_with_hot_reload(
                    script_path,
                    script_args,
                    named_args,
                    initial_source,
                    tail_data,
                    mrb_bytes,
                    initial_error,
                    screenshot_output,
                    screenshot_gif,
                    screenshot_strip,
                    screenshot_frames,
                    start_frame,
                    strip_step,
                    gacha,
                    inputs_path,
                    record_output,
                    seed,
                    trace_output,
                    trace_vars,
                    capture_on,
                    capture_pad,
                ),
            );
        }
        cli::CliAction::RunEmbedded {
            tail_data,
            mrb_bytes,
            title,
        } => {
            macroquad::Window::from_config(
                window_conf_with_title(&title),
                run_embedded_game_with_args(tail_data, mrb_bytes, Vec::new()),
            );
        }
    }
}

// ==========================================
// WASM (ブラウザ) 環境エントリポイント
// ==========================================
#[cfg(target_arch = "wasm32")]
const EMBEDDED_SOURCE: &str = include_str!("../game.rb");
#[cfg(target_arch = "wasm32")]
const EMBEDDED_MRB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/game.mrb"));

#[cfg(target_arch = "wasm32")]
static WASM_RELOAD_REQUESTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(target_arch = "wasm32")]
unsafe extern "C" {
    fn uk_set_screen_info(width: u32, height: u32, title_ptr: *const u8, title_len: usize);
}

#[cfg(target_arch = "wasm32")]
fn notify_wasm_screen_info(cfg: &AppConfig) {
    let title = cfg.title.as_bytes();
    unsafe {
        uk_set_screen_info(cfg.screen_width, cfg.screen_height, title.as_ptr(), title.len());
    }
}

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn uk_notify_reload() {
    WASM_RELOAD_REQUESTED.store(true, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(target_arch = "wasm32")]
fn window_conf_wasm() -> Conf {
    window_conf_with_title("Usakame Retro Engine")
}

#[cfg(target_arch = "wasm32")]
#[macroquad::main(window_conf_wasm)]
async fn main() {
    miniquad::window::set_ime_enabled(false);
    // `uk browser` サーバーから配信される `/__uk_bundle.bin` を優先取得し、無ければ埋め込みデータへフォールバック
    let (tail_data, mrb_bytes) = match macroquad::file::load_file("__uk_bundle.bin").await {
        Ok(bytes) => bundle::unpack_bundle_from_bytes(&bytes).unwrap_or_else(|| {
            let (_, tail) = bundle::split_ruby_source_and_tail(EMBEDDED_SOURCE);
            (tail.to_string(), EMBEDDED_MRB.to_vec())
        }),
        Err(_) => {
            let (_, tail) = bundle::split_ruby_source_and_tail(EMBEDDED_SOURCE);
            (tail.to_string(), EMBEDDED_MRB.to_vec())
        }
    };

    let mut current_error: Option<ScriptError> = None;
    let mut runtime_opt = match GameRuntime::new(&tail_data, &mrb_bytes, false) {
        Ok(rt) => Some(rt),
        Err(e) => {
            eprintln!("Failed to initialize WASM GameRuntime: {}", e.full_message);
            current_error = Some(e);
            None
        }
    };
    let mut cur_virt_w = runtime_opt.as_ref().map(|rt| rt.config.borrow().screen_width).unwrap_or(SCREEN_WIDTH as u32);
    let mut cur_virt_h = runtime_opt.as_ref().map(|rt| rt.config.borrow().screen_height).unwrap_or(SCREEN_HEIGHT as u32);
    if let Some(ref rt) = runtime_opt {
        notify_wasm_screen_info(&rt.config.borrow());
    }
    let (mut render_target, mut virtual_camera) = create_virtual_screen(cur_virt_w, cur_virt_h);
    if let Some(ref mut rt) = runtime_opt {
        rt.preload_audio().await;
    }
    let mut reload_banner_frames: u32 = 0;
    let mut reload_banner_text: String = "HOT RELOADED".to_string();
    let mut error_overlay_frames: u32 = 0;

    loop {
        // リスタート要求判定（ショートカットキー F5 / Ctrl+R / Cmd+R、または Ruby スクリプトからの restart / reset 呼び出し）
        let restart_requested = is_restart_key_pressed()
            || runtime_opt.as_ref().map_or(false, |rt| rt.is_restart_requested());

        if restart_requested {
            let url = format!("__uk_bundle.bin?t={}", macroquad::time::get_time());
            let (use_tail, use_mrb) = match macroquad::file::load_file(&url).await {
                Ok(bytes) => bundle::unpack_bundle_from_bytes(&bytes).unwrap_or((tail_data.clone(), mrb_bytes.clone())),
                Err(_) => (tail_data.clone(), mrb_bytes.clone()),
            };
            match GameRuntime::new(&use_tail, &use_mrb, false) {
                Ok(mut new_rt) => {
                    new_rt.preload_audio().await;
                    current_error = None;
                    error_overlay_frames = 0;
                    reload_banner_text = "RESTARTED".to_string();
                    reload_banner_frames = 60;
                    let (new_w, new_h) = {
                        let cfg = new_rt.config.borrow();
                        notify_wasm_screen_info(&cfg);
                        (cfg.screen_width, cfg.screen_height)
                    };
                    if new_w != cur_virt_w || new_h != cur_virt_h {
                        cur_virt_w = new_w;
                        cur_virt_h = new_h;
                        let (rt_screen, cam) = create_virtual_screen(cur_virt_w, cur_virt_h);
                        render_target = rt_screen;
                        virtual_camera = cam;
                    }
                    runtime_opt = Some(new_rt);
                }
                Err(e) => {
                    eprintln!("Restart error in browser: {}", e.full_message);
                    current_error = Some(e);
                    error_overlay_frames = ERROR_OVERLAY_DURATION_FRAMES;
                }
            }
        } else if WASM_RELOAD_REQUESTED.swap(false, std::sync::atomic::Ordering::SeqCst) {
            let url = format!("__uk_bundle.bin?t={}", macroquad::time::get_time());
            if let Ok(bytes) = macroquad::file::load_file(&url).await
                && let Some((new_tail, new_mrb)) = bundle::unpack_bundle_from_bytes(&bytes)
            {
                if let Some(ref mut rt) = runtime_opt {
                    match rt.hot_reload(&new_tail, &new_mrb) {
                        Ok(()) => {
                            rt.preload_audio().await;
                            current_error = None;
                            error_overlay_frames = 0;
                            reload_banner_text = "HOT RELOADED".to_string();
                            reload_banner_frames = 60;
                            let (new_w, new_h) = {
                                let cfg = rt.config.borrow();
                                notify_wasm_screen_info(&cfg);
                                (cfg.screen_width, cfg.screen_height)
                            };
                            if new_w != cur_virt_w || new_h != cur_virt_h {
                                cur_virt_w = new_w;
                                cur_virt_h = new_h;
                                let (rt_screen, cam) = create_virtual_screen(cur_virt_w, cur_virt_h);
                                render_target = rt_screen;
                                virtual_camera = cam;
                            }
                        }
                        Err(_e) => {
                            match GameRuntime::new(&new_tail, &new_mrb, false) {
                                Ok(mut new_rt) => {
                                    new_rt.preload_audio().await;
                                    current_error = None;
                                    error_overlay_frames = 0;
                                    reload_banner_text = "RESTARTED".to_string();
                                    reload_banner_frames = 60;
                                    let (new_w, new_h) = {
                                        let cfg = new_rt.config.borrow();
                                        notify_wasm_screen_info(&cfg);
                                        (cfg.screen_width, cfg.screen_height)
                                    };
                                    if new_w != cur_virt_w || new_h != cur_virt_h {
                                        cur_virt_w = new_w;
                                        cur_virt_h = new_h;
                                        let (rt_screen, cam) = create_virtual_screen(cur_virt_w, cur_virt_h);
                                        render_target = rt_screen;
                                        virtual_camera = cam;
                                    }
                                    runtime_opt = Some(new_rt);
                                }
                                Err(restart_err) => {
                                    eprintln!("Hot-reload and restart error in browser: {}", restart_err.full_message);
                                    current_error = Some(restart_err);
                                    error_overlay_frames = ERROR_OVERLAY_DURATION_FRAMES;
                                }
                            }
                        }
                    }
                } else {
                    match GameRuntime::new(&new_tail, &new_mrb, false) {
                        Ok(mut new_rt) => {
                            new_rt.preload_audio().await;
                            current_error = None;
                            error_overlay_frames = 0;
                            reload_banner_text = "RESTARTED".to_string();
                            reload_banner_frames = 60;
                            let (new_w, new_h) = {
                                let cfg = new_rt.config.borrow();
                                notify_wasm_screen_info(&cfg);
                                (cfg.screen_width, cfg.screen_height)
                            };
                            if new_w != cur_virt_w || new_h != cur_virt_h {
                                cur_virt_w = new_w;
                                cur_virt_h = new_h;
                                let (rt_screen, cam) = create_virtual_screen(cur_virt_w, cur_virt_h);
                                render_target = rt_screen;
                                virtual_camera = cam;
                            }
                            runtime_opt = Some(new_rt);
                        }
                        Err(e) => {
                            eprintln!("Restart error in browser: {}", e.full_message);
                            current_error = Some(e);
                            error_overlay_frames = ERROR_OVERLAY_DURATION_FRAMES;
                        }
                    }
                }
            }
        }

        if runtime_opt.is_none() {
            if let Some(ref err) = current_error {
                render_error_screen(err);
            }
        } else if let Some(ref mut rt) = runtime_opt {
            if let Err(err) = rt.call_update_result() {
                if current_error.as_ref() != Some(&err) {
                    eprintln!("{}", err.full_message);
                }
                current_error = Some(err);
                error_overlay_frames = ERROR_OVERLAY_DURATION_FRAMES;
            }
            {
                let cfg = rt.config.borrow();
                if cfg.screen_width != cur_virt_w || cfg.screen_height != cur_virt_h {
                    cur_virt_w = cfg.screen_width;
                    cur_virt_h = cfg.screen_height;
                    let (rt_screen, cam) = create_virtual_screen(cur_virt_w, cur_virt_h);
                    render_target = rt_screen;
                    virtual_camera = cam;
                    notify_wasm_screen_info(&cfg);
                }
            }
            rt.process_audio().await;

            set_camera(&virtual_camera);
            rt.set_screen_camera(Some(copy_camera(&virtual_camera)));
            if let Err(err) = rt.call_draw_result() {
                if current_error.as_ref() != Some(&err) {
                    eprintln!("{}", err.full_message);
                }
                current_error = Some(err);
                error_overlay_frames = ERROR_OVERLAY_DURATION_FRAMES;
            }

            let show_fps = rt.config.borrow().show_fps;
            present_virtual_screen(
                &render_target,
                cur_virt_w,
                cur_virt_h,
                reload_banner_frames,
                &reload_banner_text,
                show_fps,
            );
            reload_banner_frames = reload_banner_frames.saturating_sub(1);

            if error_overlay_frames > 0 {
                if let Some(ref err) = current_error {
                    render_error_overlay(err);
                }
                error_overlay_frames = error_overlay_frames.saturating_sub(1);
                if error_overlay_frames == 0 {
                    current_error = None;
                }
            }
        }

        next_frame().await;
    }
}

// ==========================================
// テスト
// ==========================================
#[cfg(test)]
mod tests;

