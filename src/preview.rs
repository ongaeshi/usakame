use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::bundle::{load_merged_tail_data, split_ruby_source_and_tail};
use crate::emoji::EmojiAtlas;
use crate::font::FONT_5X7;
use crate::sound::{
    MusicData, SAMPLE_RATE, SfxData, SoundKey, is_builtin_preset, parse_tail_sounds,
    synthesize_preset_pcm,
};
use crate::{
    BankData, MapObject, SpriteData, Tilemap, UnresolvedMapToken, normalize_map_name,
    parse_tail_maps_and_objects, parse_tail_resources_full,
};

// ==========================================
// 空き連番パス生成・共通 RGBA / WAV 書き出しヘルパ
// ==========================================

/// 指定ディレクトリ内で `<base>_001.<ext>`, `<base>_002.<ext>`, ... をスキャンし、
/// 既存ファイルと衝突しない最初のパスを返す。
pub fn next_numbered_output_path(dir: &Path, base: &str, ext: &str) -> PathBuf {
    let clean_ext = ext.trim().trim_start_matches('.');
    let clean_base = if base.trim().is_empty() {
        "output"
    } else {
        base.trim()
    };
    for i in 1..=9999 {
        let candidate = dir.join(format!("{}_{:03}.{}", clean_base, i, clean_ext));
        if !candidate.exists() {
            return candidate;
        }
    }
    let ts = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    dir.join(format!("{}_{}.{}", clean_base, ts, clean_ext))
}

/// 出力先としてディレクトリが指定されたか（既存ディレクトリまたは末尾 `/`・`\`）を判定する。
pub fn is_directory_output_path(path: &Path) -> bool {
    let raw = path.as_os_str().to_string_lossy();
    raw.ends_with('/') || raw.ends_with('\\') || path.is_dir()
}

/// 出力先パス指定を最終ファイルパスへ解決する。
/// - `None` または空パス: `<default_dir>/<base>_001.<ext>` の空き連番
/// - ディレクトリパス: `<dir>/<base>_001.<ext>` の空き連番
/// - 明示ファイルパス: そのまま返す
pub fn resolve_output_path(
    requested: Option<&Path>,
    default_dir: &Path,
    base: &str,
    ext: &str,
) -> PathBuf {
    match requested {
        None => next_numbered_output_path(default_dir, base, ext),
        Some(p) if p.as_os_str().is_empty() => next_numbered_output_path(default_dir, base, ext),
        Some(p) if is_directory_output_path(p) => next_numbered_output_path(p, base, ext),
        Some(p) => p.to_path_buf(),
    }
}

pub fn resolve_output_target(
    target: &crate::cli::OutputTarget,
    default_dir: &Path,
    base: &str,
    ext: &str,
) -> PathBuf {
    resolve_output_path(target.as_explicit_path(), default_dir, base, ext)
}

fn ensure_not_source_file_path(path: &Path) -> Result<(), String> {
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let lower = ext.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "rb" | "mrb" | "spr" | "map" | "sfx" | "res" | "txt"
        ) {
            return Err(format!(
                "Refusing to overwrite source/resource file `{}` with binary preview output",
                path.display()
            ));
        }
    }
    Ok(())
}

pub fn write_wav_file(path: &Path, wav_bytes: &[u8]) -> Result<(), String> {
    ensure_not_source_file_path(path)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Failed to create output directory `{}`: {}",
                parent.display(),
                e
            )
        })?;
    }
    fs::write(path, wav_bytes)
        .map_err(|e| format!("Failed to write WAV `{}`: {}", path.display(), e))?;
    Ok(())
}

pub fn write_rgba_png(path: &Path, rgba: &[u8], width: usize, height: usize) -> Result<(), String> {
    ensure_not_source_file_path(path)?;
    if rgba.len() != width * height * 4 {
        return Err(format!(
            "Invalid RGBA buffer length: expected {}, got {}",
            width * height * 4,
            rgba.len()
        ));
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create output directory `{}`: {}", parent.display(), e))?;
    }

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG write_header error: {:?}", e))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("PNG write_image_data error: {:?}", e))?;
    }

    fs::write(path, out)
        .map_err(|e| format!("Failed to write PNG `{}`: {}", path.display(), e))?;
    Ok(())
}

pub(crate) fn fill_rect_rgba(
    buf: &mut [u8],
    buf_w: usize,
    buf_h: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: [u8; 4],
) {
    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = (x + w).min(buf_w as i32).max(0) as usize;
    let y1 = (y + h).min(buf_h as i32).max(0) as usize;
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for py in y0..y1 {
        for px in x0..x1 {
            let off = (py * buf_w + px) * 4;
            buf[off..off + 4].copy_from_slice(&color);
        }
    }
}

pub(crate) fn draw_rect_outline_rgba(
    buf: &mut [u8],
    buf_w: usize,
    buf_h: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: [u8; 4],
) {
    if w <= 0 || h <= 0 {
        return;
    }
    fill_rect_rgba(buf, buf_w, buf_h, x, y, w, 1, color);
    fill_rect_rgba(buf, buf_w, buf_h, x, y + h - 1, w, 1, color);
    fill_rect_rgba(buf, buf_w, buf_h, x, y, 1, h, color);
    fill_rect_rgba(buf, buf_w, buf_h, x + w - 1, y, 1, h, color);
}

pub(crate) fn draw_text_rgba(
    buf: &mut [u8],
    buf_w: usize,
    buf_h: usize,
    x: i32,
    y: i32,
    text: &str,
    color: [u8; 4],
    scale: usize,
) {
    let s = scale.max(1);
    let mut cx = x;
    for ch in text.chars() {
        let code = ch as u32;
        if (0x20..=0x7E).contains(&code) {
            let glyph = FONT_5X7[(code - 0x20) as usize];
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if (bits & (1 << (4 - col))) != 0 {
                        fill_rect_rgba(
                            buf,
                            buf_w,
                            buf_h,
                            cx + (col * s) as i32,
                            y + (row * s) as i32,
                            s as i32,
                            s as i32,
                            color,
                        );
                    }
                }
            }
        } else if ch != ' ' {
            // 非ASCII文字のフォールバック矩形枠
            draw_rect_outline_rgba(
                buf,
                buf_w,
                buf_h,
                cx,
                y,
                (5 * s) as i32,
                (7 * s) as i32,
                color,
            );
        }
        cx += (6 * s) as i32;
    }
}

fn blend_pixel(dst: &mut [u8], src: [u8; 4]) {
    let a = src[3] as u32;
    if a == 0 {
        return;
    }
    if a == 255 {
        dst.copy_from_slice(&src);
        return;
    }
    let inv = 255 - a;
    dst[0] = ((src[0] as u32 * a + dst[0] as u32 * inv) / 255) as u8;
    dst[1] = ((src[1] as u32 * a + dst[1] as u32 * inv) / 255) as u8;
    dst[2] = ((src[2] as u32 * a + dst[2] as u32 * inv) / 255) as u8;
    dst[3] = 255;
}

// ==========================================
// リソース読み込み共通ヘルパ
// ==========================================

pub fn load_tail_data_from_path(path: &Path) -> Result<String, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read `{}`: {}", path.display(), e))?;
    let is_rb = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("rb"))
        .unwrap_or(false);
    if is_rb {
        let (_, embedded_tail) = split_ruby_source_and_tail(&content);
        let (merged_tail, _) = load_merged_tail_data(path, embedded_tail);
        Ok(merged_tail)
    } else {
        Ok(content)
    }
}

// ==========================================
// `uk preview spr` / `uk spr`
// ==========================================

pub struct SpritePreviewItem {
    pub label: String,
    pub meta: String,
    pub sort_id: i32,
    pub frames: Vec<(i32, SpriteData)>,
}

fn sanitize_filename_part(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.trim().trim_start_matches(':').chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "sprite".to_string()
    } else {
        out
    }
}

pub fn spr_output_base_name(script_path: &Path, target: Option<&str>) -> String {
    let stem = script_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("sprites");
    if let Some(t) = target {
        format!("{}_{}", stem, sanitize_filename_part(t))
    } else {
        format!("{}_sprites", stem)
    }
}

fn resolve_sprite_items(
    sprites: &HashMap<i32, SpriteData>,
    name_table: &HashMap<String, Vec<i32>>,
    target: Option<&str>,
    script_path: &Path,
) -> Result<Vec<SpritePreviewItem>, String> {
    if let Some(t) = target {
        let clean = t.trim().trim_start_matches(':');
        let matched_ids = name_table
            .get(clean)
            .or_else(|| name_table.get(t.trim()))
            .or_else(|| {
                let lower = clean.to_ascii_lowercase();
                name_table
                    .iter()
                    .find(|(k, _)| !k.starts_with(':') && k.to_ascii_lowercase() == lower)
                    .map(|(_, v)| v)
            });

        if let Some(ids) = matched_ids {
            let mut frames = Vec::new();
            for &id in ids {
                if let Some(sp) = sprites.get(&id) {
                    frames.push((id, sp.clone()));
                }
            }
            if !frames.is_empty() {
                let first = &frames[0].1;
                let meta = format!(
                    "{}x{} {}f pal:{}",
                    first.width,
                    first.height,
                    frames.len(),
                    first.palette_id
                );
                return Ok(vec![SpritePreviewItem {
                    label: format!(":{}", clean),
                    meta,
                    sort_id: ids[0],
                    frames,
                }]);
            }
        }

        if let Ok(id) = clean.trim_start_matches('#').parse::<i32>()
            && let Some(sp) = sprites.get(&id)
        {
            let meta = format!("{}x{} pal:{}", sp.width, sp.height, sp.palette_id);
            return Ok(vec![SpritePreviewItem {
                label: format!("#{}", id),
                meta,
                sort_id: id,
                frames: vec![(id, sp.clone())],
            }]);
        }

        let atlas = EmojiAtlas::new();
        if let Some(sp) = atlas.extract_sprite(t.trim()) {
            let meta = format!("{}x{} emoji", sp.width, sp.height);
            return Ok(vec![SpritePreviewItem {
                label: t.trim().to_string(),
                meta,
                sort_id: -1,
                frames: vec![(-1, sp)],
            }]);
        }

        return Err(format!(
            "Sprite `{}` not found in `{}`",
            t,
            script_path.display()
        ));
    }

    // 全スプライト収集（名前付き + 未命名）
    let mut covered_ids: HashSet<i32> = HashSet::new();
    let mut items: Vec<SpritePreviewItem> = Vec::new();

    let mut named_entries: Vec<(&String, &Vec<i32>)> = name_table
        .iter()
        .filter(|(k, _)| !k.starts_with(':'))
        .collect();
    named_entries.sort_by(|a, b| {
        let aid = a.1.first().copied().unwrap_or(i32::MAX);
        let bid = b.1.first().copied().unwrap_or(i32::MAX);
        aid.cmp(&bid).then_with(|| a.0.cmp(b.0))
    });

    for (name, ids) in named_entries {
        let mut frames = Vec::new();
        for &id in ids {
            if let Some(sp) = sprites.get(&id) {
                covered_ids.insert(id);
                frames.push((id, sp.clone()));
            }
        }
        if !frames.is_empty() {
            let first = &frames[0].1;
            let meta = if frames.len() > 1 {
                format!("{}x{} {}f", first.width, first.height, frames.len())
            } else {
                format!("{}x{}", first.width, first.height)
            };
            items.push(SpritePreviewItem {
                label: format!(":{} #{}", name, ids[0]),
                meta,
                sort_id: ids[0],
                frames,
            });
        }
    }

    let mut unnamed_ids: Vec<i32> = sprites
        .keys()
        .copied()
        .filter(|id| !covered_ids.contains(id))
        .collect();
    unnamed_ids.sort();

    for id in unnamed_ids {
        if let Some(sp) = sprites.get(&id) {
            items.push(SpritePreviewItem {
                label: format!("#{}", id),
                meta: format!("{}x{}", sp.width, sp.height),
                sort_id: id,
                frames: vec![(id, sp.clone())],
            });
        }
    }

    items.sort_by_key(|it| it.sort_id);
    if items.is_empty() {
        return Err(format!(
            "No sprites found in `{}`",
            script_path.display()
        ));
    }
    Ok(items)
}

pub fn render_sprites_overview_rgba(
    items: &[SpritePreviewItem],
    header_title: &str,
    scale: usize,
) -> (Vec<u8>, usize, usize) {
    let scale = scale.clamp(1, 32);
    let pad = 10usize;
    let header_h = 22usize;
    let label_h = 18usize;
    let frame_gap = 6usize;
    let card_pad = 6usize;
    let min_card_w = 88usize;
    let max_row_w = 1024usize;

    struct CardLayout {
        item_idx: usize,
        w: usize,
        h: usize,
        frames_w: usize,
        frames_h: usize,
    }

    let mut cards = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let frames_w: usize = item
            .frames
            .iter()
            .map(|(_, sp)| sp.width as usize * scale)
            .sum::<usize>()
            + frame_gap * item.frames.len().saturating_sub(1);
        let frames_h: usize = item
            .frames
            .iter()
            .map(|(_, sp)| sp.height as usize * scale)
            .max()
            .unwrap_or(16 * scale);
        let label_min_w = item.label.chars().count().max(item.meta.chars().count()) * 6 + card_pad * 2;
        let card_w = (frames_w + card_pad * 2).max(min_card_w).max(label_min_w);
        let card_h = label_h + frames_h + card_pad * 2;
        cards.push(CardLayout {
            item_idx: idx,
            w: card_w,
            h: card_h,
            frames_w,
            frames_h,
        });
    }

    // 行折り返しレイアウト計算
    let mut rows: Vec<(Vec<(usize, usize, usize)>, usize, usize)> = Vec::new(); // (vec<(card_idx, x, y)>, row_w, row_h)
    let mut cur_row: Vec<(usize, usize, usize)> = Vec::new();
    let mut cur_x = pad;
    let mut cur_y = header_h + pad;
    let mut row_max_h = 0usize;

    for (ci, card) in cards.iter().enumerate() {
        if !cur_row.is_empty() && cur_x + card.w + pad > max_row_w {
            let row_w = cur_x;
            rows.push((std::mem::take(&mut cur_row), row_w, row_max_h));
            cur_y += row_max_h + pad;
            cur_x = pad;
            row_max_h = 0;
        }
        cur_row.push((ci, cur_x, cur_y));
        cur_x += card.w + pad;
        row_max_h = row_max_h.max(card.h);
    }
    if !cur_row.is_empty() {
        rows.push((cur_row, cur_x, row_max_h));
    }

    let min_header_w = header_title.chars().count() * 6 + pad * 2;
    let canvas_w = rows
        .iter()
        .map(|(_, rw, _)| *rw)
        .max()
        .unwrap_or(320)
        .max(min_header_w)
        .max(240);
    let canvas_h = rows
        .last()
        .map(|(r, _, rh)| r[0].2 + rh + pad)
        .unwrap_or(header_h + pad * 2);

    let mut buf = vec![0u8; canvas_w * canvas_h * 4];
    // 背景
    fill_rect_rgba(
        &mut buf,
        canvas_w,
        canvas_h,
        0,
        0,
        canvas_w as i32,
        canvas_h as i32,
        [24, 26, 32, 255],
    );
    // ヘッダバー
    fill_rect_rgba(
        &mut buf,
        canvas_w,
        canvas_h,
        0,
        0,
        canvas_w as i32,
        header_h as i32,
        [34, 38, 48, 255],
    );
    fill_rect_rgba(
        &mut buf,
        canvas_w,
        canvas_h,
        0,
        header_h as i32 - 1,
        canvas_w as i32,
        1,
        [62, 68, 84, 255],
    );
    draw_text_rgba(
        &mut buf,
        canvas_w,
        canvas_h,
        pad as i32,
        7,
        header_title,
        [235, 240, 250, 255],
        1,
    );

    let checker_sz = scale.max(4);
    let checker_a = [58u8, 63, 75, 255];
    let checker_b = [44u8, 48, 58, 255];

    for (row_cards, _, _) in rows {
        for (ci, cx, cy) in row_cards {
            let card = &cards[ci];
            let item = &items[card.item_idx];

            // カード背景＆枠
            fill_rect_rgba(
                &mut buf,
                canvas_w,
                canvas_h,
                cx as i32,
                cy as i32,
                card.w as i32,
                card.h as i32,
                [30, 33, 42, 255],
            );
            draw_rect_outline_rgba(
                &mut buf,
                canvas_w,
                canvas_h,
                cx as i32,
                cy as i32,
                card.w as i32,
                card.h as i32,
                [66, 72, 88, 255],
            );

            // ラベル & メタ情報
            draw_text_rgba(
                &mut buf,
                canvas_w,
                canvas_h,
                (cx + card_pad) as i32,
                (cy + 4) as i32,
                &item.label,
                [255, 236, 120, 255],
                1,
            );
            draw_text_rgba(
                &mut buf,
                canvas_w,
                canvas_h,
                (cx + card_pad) as i32,
                (cy + 13) as i32,
                &item.meta,
                [160, 172, 194, 255],
                1,
            );

            // フレーム群を中央寄せで描画
            let mut fx = cx + (card.w.saturating_sub(card.frames_w)) / 2;
            let fy_base = cy + card_pad + label_h;

            for (_, sp) in &item.frames {
                let fw = sp.width as usize * scale;
                let fh = sp.height as usize * scale;
                let fy = fy_base + (card.frames_h.saturating_sub(fh)) / 2;

                // 市松背景
                for py in 0..fh {
                    for px in 0..fw {
                        let is_a = ((px / checker_sz) + (py / checker_sz)) % 2 == 0;
                        let bg = if is_a { checker_a } else { checker_b };
                        let off = ((fy + py) * canvas_w + (fx + px)) * 4;
                        buf[off..off + 4].copy_from_slice(&bg);
                    }
                }

                // スプライトピクセル拡大描画
                for sy in 0..sp.height as usize {
                    for sx in 0..sp.width as usize {
                        let src_off = (sy * sp.width as usize + sx) * 4;
                        let src_px = [
                            sp.rgba[src_off],
                            sp.rgba[src_off + 1],
                            sp.rgba[src_off + 2],
                            sp.rgba[src_off + 3],
                        ];
                        if src_px[3] == 0 {
                            continue;
                        }
                        for dy in 0..scale {
                            for dx in 0..scale {
                                let dst_off =
                                    ((fy + sy * scale + dy) * canvas_w + (fx + sx * scale + dx)) * 4;
                                blend_pixel(&mut buf[dst_off..dst_off + 4], src_px);
                            }
                        }
                    }
                }

                // 枠線
                draw_rect_outline_rgba(
                    &mut buf,
                    canvas_w,
                    canvas_h,
                    fx as i32 - 1,
                    fy as i32 - 1,
                    fw as i32 + 2,
                    fh as i32 + 2,
                    [88, 96, 116, 255],
                );

                fx += fw + frame_gap;
            }
        }
    }

    (buf, canvas_w, canvas_h)
}

pub fn cmd_preview_spr(
    script_path: &Path,
    target: Option<&str>,
    output_path: Option<&Path>,
    scale_opt: Option<usize>,
    check_only: bool,
    quiet: bool,
) -> Result<(), String> {
    let tail_data = load_tail_data_from_path(script_path)?;
    let base_dir = script_path.parent();
    let (sprites, _banks, palettes, name_table) = parse_tail_resources_full(&tail_data, base_dir);

    if target.is_none() && check_only && sprites.is_empty() {
        if !quiet {
            println!("[uk spr] SKIP: No sprites found in `{}`", script_path.display());
        }
        return Ok(());
    }

    let items = resolve_sprite_items(&sprites, &name_table, target, script_path)?;
    let total_frames: usize = items.iter().map(|it| it.frames.len()).sum();

    if check_only {
        if !quiet {
            println!(
                "[uk spr] OK: {} ({} sprite(s), {} frame(s))",
                script_path.display(),
                items.len(),
                total_frames
            );
        }
        return Ok(());
    }

    let scale = scale_opt
        .unwrap_or(if target.is_some() { 8 } else { 4 })
        .clamp(1, 32);

    let custom_pal_count = palettes.keys().filter(|&&id| id > 0).count();
    let header_title = format!(
        "{} | {} sprite(s), {} frame(s), {} custom pal | {}x",
        script_path.display(),
        items.len(),
        total_frames,
        custom_pal_count,
        scale
    );

    let (rgba, out_w, out_h) = render_sprites_overview_rgba(&items, &header_title, scale);
    let base = spr_output_base_name(script_path, target);
    let out_path = resolve_output_path(output_path, Path::new("screenshots"), &base, "png");

    write_rgba_png(&out_path, &rgba, out_w, out_h)?;

    if !quiet {
        println!(
            "[uk spr] Saved {} ({}x{}, {} sprite(s), {} frame(s), scale {}x)",
            out_path.display(),
            out_w,
            out_h,
            items.len(),
            total_frames,
            scale
        );
        for item in &items {
            println!("  - {} ({})", item.label, item.meta);
        }
    }

    Ok(())
}

// ==========================================
// `uk preview sfx` / `uk sfx`
// ==========================================

#[derive(Debug, Clone)]
pub struct AudioStats {
    pub sample_count: usize,
    pub duration_sec: f32,
    pub peak: i16,
    pub peak_norm: f32,
    pub rms_norm: f32,
    pub clipped_samples: usize,
    pub is_silent: bool,
}

pub fn analyze_pcm(pcm: &[i16]) -> AudioStats {
    if pcm.is_empty() {
        return AudioStats {
            sample_count: 0,
            duration_sec: 0.0,
            peak: 0,
            peak_norm: 0.0,
            rms_norm: 0.0,
            clipped_samples: 0,
            is_silent: true,
        };
    }

    let mut max_abs: i32 = 0;
    let mut sum_sq: f64 = 0.0;
    let mut clipped: usize = 0;

    for &s in pcm {
        let abs = (s as i32).abs();
        if abs > max_abs {
            max_abs = abs;
        }
        if abs >= 32760 {
            clipped += 1;
        }
        let f = s as f64 / 32767.0;
        sum_sq += f * f;
    }

    let peak = max_abs.min(32767) as i16;
    let peak_norm = (max_abs as f32 / 32767.0).min(1.0);
    let rms_norm = (sum_sq / pcm.len() as f64).sqrt() as f32;

    AudioStats {
        sample_count: pcm.len(),
        duration_sec: pcm.len() as f32 / SAMPLE_RATE as f32,
        peak,
        peak_norm,
        rms_norm,
        clipped_samples: clipped,
        is_silent: max_abs == 0,
    }
}

fn print_audio_stats(label: &str, kind: &str, stats: &AudioStats) {
    let rms_db = if stats.rms_norm > 1e-6 {
        format!("{:.1} dBFS", 20.0 * stats.rms_norm.log10())
    } else {
        "-inf dBFS".to_string()
    };
    println!("[uk sfx] {} ({})", label, kind);
    println!(
        "  Duration : {:.3} s ({} samples @ {} Hz)",
        stats.duration_sec, stats.sample_count, SAMPLE_RATE
    );
    println!(
        "  Peak     : {:.3} ({} / 32767)",
        stats.peak_norm, stats.peak
    );
    println!("  RMS      : {:.3} ({})", stats.rms_norm, rms_db);
    println!(
        "  Clipping : {}",
        if stats.clipped_samples > 0 {
            format!("YES ({} samples)", stats.clipped_samples)
        } else {
            "no (0 samples)".to_string()
        }
    );
    println!(
        "  Silent   : {}",
        if stats.is_silent {
            "YES (0-amplitude)"
        } else {
            "no"
        }
    );
}

pub fn render_waveform_png(
    label: &str,
    kind: &str,
    pcm: &[i16],
    stats: &AudioStats,
    music_spec: Option<&str>,
) -> (Vec<u8>, usize, usize) {
    let w = 640usize;
    let header_h = 26usize;
    let lane_h = if music_spec.is_some() { 96usize } else { 0usize };
    let wave_h = 180usize;
    let footer_h = 22usize;
    let h = header_h + lane_h + wave_h + footer_h;

    let mut buf = vec![0u8; w * h * 4];
    fill_rect_rgba(&mut buf, w, h, 0, 0, w as i32, h as i32, [24, 26, 32, 255]);
    fill_rect_rgba(
        &mut buf,
        w,
        h,
        0,
        0,
        w as i32,
        header_h as i32,
        [34, 38, 48, 255],
    );

    let title = format!(
        "{} ({}) | {:.3}s | Peak:{:.2} | RMS:{:.2}{}{}",
        label,
        kind,
        stats.duration_sec,
        stats.peak_norm,
        stats.rms_norm,
        if stats.clipped_samples > 0 { " | CLIP!" } else { "" },
        if stats.is_silent { " | SILENT" } else { "" }
    );
    draw_text_rgba(&mut buf, w, h, 10, 9, &title, [235, 240, 250, 255], 1);

    let pad_x = 16usize;
    let plot_w = w - pad_x * 2;

    // @MUSIC チャンネル別簡易ピアノロール / アクティビティレーン
    if let Some(spec) = music_spec {
        let mut ch_texts: [Vec<String>; 4] = Default::default();
        for raw in spec.lines() {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let lower = trimmed.to_ascii_lowercase();
            let mut matched = false;
            for (idx, pfx) in ["ch0", "ch1", "ch2", "ch3"].iter().enumerate() {
                if lower.starts_with(pfx) {
                    let rest = trimmed[pfx.len()..].trim().trim_start_matches(':').trim();
                    if !rest.is_empty() {
                        ch_texts[idx].push(rest.to_string());
                    }
                    matched = true;
                    break;
                }
            }
            if !matched && !lower.starts_with("loop") && lower != "end" {
                ch_texts[0].push(trimmed.to_string());
            }
        }

        let ch_colors = [
            [255, 119, 168, 255],
            [41, 173, 255, 255],
            [0, 228, 54, 255],
            [255, 236, 39, 255],
        ];
        let row_h = (lane_h - 8) / 4;
        for ch_idx in 0..4 {
            let ry = header_h + 4 + ch_idx * row_h;
            draw_text_rgba(
                &mut buf,
                w,
                h,
                pad_x as i32,
                (ry + 6) as i32,
                &format!("CH{}", ch_idx),
                ch_colors[ch_idx],
                1,
            );
            let bar_x = pad_x + 28;
            let bar_w = plot_w.saturating_sub(28);
            fill_rect_rgba(
                &mut buf,
                w,
                h,
                bar_x as i32,
                (ry + 2) as i32,
                bar_w as i32,
                (row_h - 4) as i32,
                [30, 34, 44, 255],
            );

            let joined = ch_texts[ch_idx].join(" ");
            let tokens: Vec<&str> = joined.split_whitespace().collect();
            if !tokens.is_empty() {
                let n = tokens.len();
                for (ti, tok) in tokens.iter().enumerate() {
                    let is_rest = matches!(*tok, "r" | "." | "-" | "_");
                    let is_cmd = tok.starts_with("wave")
                        || tok.starts_with("vol")
                        || tok.starts_with('T')
                        || tok.starts_with('t')
                        || tok.starts_with('L')
                        || tok.starts_with('l')
                        || tok.starts_with('O')
                        || tok.starts_with('o')
                        || *tok == "<"
                        || *tok == ">";
                    if is_rest || is_cmd {
                        continue;
                    }
                    let bx0 = bar_x + (ti * bar_w) / n;
                    let bx1 = bar_x + ((ti + 1) * bar_w) / n;
                    let bw = (bx1.saturating_sub(bx0)).max(2);
                    fill_rect_rgba(
                        &mut buf,
                        w,
                        h,
                        bx0 as i32,
                        (ry + 4) as i32,
                        bw.saturating_sub(1).max(1) as i32,
                        (row_h - 8) as i32,
                        ch_colors[ch_idx],
                    );
                }
            }
        }
    }

    // 波形プロット領域
    let wave_top = header_h + lane_h + 8;
    let wave_plot_h = wave_h - 16;
    let mid_y = wave_top + wave_plot_h / 2;
    let half_h = (wave_plot_h / 2) as f32;

    fill_rect_rgba(
        &mut buf,
        w,
        h,
        pad_x as i32,
        wave_top as i32,
        plot_w as i32,
        wave_plot_h as i32,
        [18, 20, 26, 255],
    );
    // +/- 0.5 ガイド線 & ゼロライン
    let q1_y = wave_top + wave_plot_h / 4;
    let q3_y = wave_top + (wave_plot_h * 3) / 4;
    fill_rect_rgba(&mut buf, w, h, pad_x as i32, q1_y as i32, plot_w as i32, 1, [38, 42, 52, 255]);
    fill_rect_rgba(&mut buf, w, h, pad_x as i32, q3_y as i32, plot_w as i32, 1, [38, 42, 52, 255]);
    fill_rect_rgba(&mut buf, w, h, pad_x as i32, mid_y as i32, plot_w as i32, 1, [66, 74, 92, 255]);

    if !pcm.is_empty() {
        for col in 0..plot_w {
            let s0 = (col * pcm.len()) / plot_w;
            let s1 = (((col + 1) * pcm.len()) / plot_w).max(s0 + 1).min(pcm.len());
            let mut min_v = 0i16;
            let mut max_v = 0i16;
            let mut has_clip = false;
            for &sample in &pcm[s0..s1] {
                if sample < min_v {
                    min_v = sample;
                }
                if sample > max_v {
                    max_v = sample;
                }
                if sample.saturating_abs() >= 32760 {
                    has_clip = true;
                }
            }
            let y_top = (mid_y as f32 - (max_v as f32 / 32767.0) * (half_h - 2.0)).round() as i32;
            let y_bot = (mid_y as f32 - (min_v as f32 / 32767.0) * (half_h - 2.0)).round() as i32;
            let bar_y = y_top.min(y_bot);
            let bar_h = (y_bot - y_top).abs().max(1);
            let color = if has_clip {
                [255, 0, 77, 255]
            } else {
                [41, 173, 255, 255]
            };
            fill_rect_rgba(&mut buf, w, h, (pad_x + col) as i32, bar_y, 1, bar_h, color);
        }
    }

    draw_rect_outline_rgba(
        &mut buf,
        w,
        h,
        pad_x as i32,
        wave_top as i32,
        plot_w as i32,
        wave_plot_h as i32,
        [66, 72, 88, 255],
    );

    // フッタ時間軸
    let footer_y = header_h + lane_h + wave_h + 4;
    draw_text_rgba(&mut buf, w, h, pad_x as i32, footer_y as i32, "0.00s", [160, 172, 194, 255], 1);
    let end_label = format!("{:.2}s", stats.duration_sec);
    let end_x = (pad_x + plot_w).saturating_sub(end_label.len() * 6);
    draw_text_rgba(&mut buf, w, h, end_x as i32, footer_y as i32, &end_label, [160, 172, 194, 255], 1);

    (buf, w, h)
}

fn play_wav_bytes_blocking(wav_bytes: &[u8]) -> Result<(), String> {
    let temp_path = std::env::temp_dir().join(format!("uk_preview_sfx_{}.wav", std::process::id()));
    fs::write(&temp_path, wav_bytes)
        .map_err(|e| format!("Failed to write temp WAV `{}`: {}", temp_path.display(), e))?;

    let res = {
        #[cfg(target_os = "windows")]
        {
            let ps_path = temp_path.to_string_lossy().replace('\'', "''");
            let cmd = format!(
                "(New-Object Media.SoundPlayer '{}').PlaySync()",
                ps_path
            );
            std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &cmd])
                .status()
                .map_err(|e| format!("Failed to run PowerShell SoundPlayer: {}", e))
                .and_then(|st| {
                    if st.success() {
                        Ok(())
                    } else {
                        Err(format!("PowerShell SoundPlayer exited with {}", st))
                    }
                })
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("afplay")
                .arg(&temp_path)
                .status()
                .map_err(|e| format!("Failed to run afplay: {}", e))
                .and_then(|st| {
                    if st.success() {
                        Ok(())
                    } else {
                        Err(format!("afplay exited with {}", st))
                    }
                })
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let try_cmd = |bin: &str, args: &[&str]| -> Option<Result<(), String>> {
                match std::process::Command::new(bin).args(args).arg(&temp_path).status() {
                    Ok(st) if st.success() => Some(Ok(())),
                    Ok(_) => None,
                    Err(_) => None,
                }
            };
            try_cmd("aplay", &["-q"])
                .or_else(|| try_cmd("paplay", &[]))
                .or_else(|| try_cmd("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet"]))
                .unwrap_or_else(|| Err("No CLI audio player found (tried aplay, paplay, ffplay)".to_string()))
        }
    };

    let _ = fs::remove_file(&temp_path);
    res
}

enum ResolvedSound<'a> {
    Sfx {
        label: String,
        kind: &'a str,
        pcm: Vec<i16>,
        wav_bytes: Vec<u8>,
    },
    Music {
        label: String,
        data: MusicData,
    },
}

fn resolve_single_sound<'a>(
    sfx_map: &HashMap<SoundKey, SfxData>,
    music_map: &HashMap<SoundKey, MusicData>,
    target: &str,
) -> Result<ResolvedSound<'a>, String> {
    let trimmed = target.trim();
    if let Some(key) = SoundKey::from_tail_token(trimmed) {
        if let Some(sfx) = sfx_map.get(&key) {
            return Ok(ResolvedSound::Sfx {
                label: key.to_string(),
                kind: "@SFX",
                pcm: sfx.pcm.clone(),
                wav_bytes: sfx.wav_bytes.clone(),
            });
        }
        if let Some(music) = music_map.get(&key) {
            return Ok(ResolvedSound::Music {
                label: key.to_string(),
                data: music.clone(),
            });
        }
    }

    let norm = SoundKey::normalize_name(trimmed);
    if is_builtin_preset(&norm)
        && let Some(pcm) = synthesize_preset_pcm(&norm, 1.0, 1.0, 1.0)
    {
        let wav_bytes = crate::sound::pcm_to_wav_bytes(&pcm, SAMPLE_RATE);
        return Ok(ResolvedSound::Sfx {
            label: format!(":{}", norm),
            kind: "preset",
            pcm,
            wav_bytes,
        });
    }

    // シンボル名指定だが未定義・非プリセットの場合はエラー
    if trimmed.starts_with(':') && !trimmed.contains(char::is_whitespace) {
        return Err(format!("Unknown SFX / MUSIC symbol `{}`", trimmed));
    }

    // インラインスペックとして合成
    let sfx = SfxData::from_spec(trimmed);
    if sfx.pcm.is_empty() {
        return Err(format!("Could not synthesize sound from `{}`", trimmed));
    }
    Ok(ResolvedSound::Sfx {
        label: trimmed.to_string(),
        kind: "inline",
        pcm: sfx.pcm,
        wav_bytes: sfx.wav_bytes,
    })
}

fn print_music_channels(label: &str, music: &MusicData, quiet: bool) {
    if !quiet {
        if music.pattern_steps > 0 {
            println!("  Pattern  : {} steps", music.pattern_steps);
        }
        if music.channels.iter().any(|c| c.is_some()) {
            println!("  Channels :");
            for (idx, ch_opt) in music.channels.iter().enumerate() {
                if let Some(ch) = ch_opt {
                    match (ch.beats, ch.tempo_bpm) {
                        (Some(beats), Some(bpm)) => {
                            println!(
                                "    ch{}    : {:.2} beats | {:.3} s ({} samples, T{})",
                                idx,
                                beats,
                                ch.duration_sec,
                                ch.sample_count,
                                bpm.round() as u32
                            );
                        }
                        _ => {
                            println!(
                                "    ch{}    : {:.3} s ({} samples)",
                                idx, ch.duration_sec, ch.sample_count
                            );
                        }
                    }
                }
            }
        }
    }
    if let Some(warn) = music.channel_length_mismatch_warning() {
        eprintln!("[uk sfx] {}: {}", label, warn);
    }
}

fn collect_audio_issues(label: &str, stats: &AudioStats, issues: &mut Vec<String>) {
    if stats.clipped_samples > 0 {
        issues.push(format!(
            "{}: clipping ({} samples)",
            label, stats.clipped_samples
        ));
    }
    if stats.is_silent {
        issues.push(format!("{}: silent (0-amplitude)", label));
    }
}

pub fn sfx_png_output_base_name(
    script_path: Option<&Path>,
    target: Option<&str>,
    is_inline: bool,
) -> String {
    if is_inline && script_path.is_none() {
        return "sfx_inline".to_string();
    }
    let stem = script_path
        .and_then(|p| p.file_stem())
        .and_then(|s| s.to_str())
        .unwrap_or("game");
    if let Some(t) = target {
        if is_inline {
            format!("{}_inline", stem)
        } else {
            format!("{}_{}", stem, sanitize_filename_part(t))
        }
    } else {
        format!("{}_sfx", stem)
    }
}

pub fn sfx_wav_output_base_name(
    script_path: Option<&Path>,
    sound_label: &str,
    is_inline: bool,
) -> String {
    if is_inline {
        return "sfx_inline".to_string();
    }
    let stem = script_path
        .and_then(|p| p.file_stem())
        .and_then(|s| s.to_str())
        .unwrap_or("game");
    format!("{}_{}", stem, sanitize_filename_part(sound_label))
}

fn render_stacked_waveforms_png(
    panels: &[(Vec<u8>, usize, usize)],
) -> Option<(Vec<u8>, usize, usize)> {
    if panels.is_empty() {
        return None;
    }
    if panels.len() == 1 {
        return Some(panels[0].clone());
    }
    let gap = 8usize;
    let width = panels.iter().map(|p| p.1).max().unwrap_or(640);
    let total_h: usize = panels.iter().map(|p| p.2).sum::<usize>() + gap * (panels.len() - 1);
    let mut out = vec![0u8; width * total_h * 4];
    fill_rect_rgba(
        &mut out,
        width,
        total_h,
        0,
        0,
        width as i32,
        total_h as i32,
        [18, 20, 26, 255],
    );
    let mut cur_y = 0usize;
    for (rgba, pw, ph) in panels {
        for py in 0..*ph {
            let src_row = py * *pw * 4;
            let dst_row = (cur_y + py) * width * 4;
            let copy_len = (*pw).min(width) * 4;
            out[dst_row..dst_row + copy_len].copy_from_slice(&rgba[src_row..src_row + copy_len]);
        }
        cur_y += *ph + gap;
    }
    Some((out, width, total_h))
}

#[allow(clippy::too_many_arguments)]
fn run_sfx_once(
    script_path: Option<&Path>,
    target: Option<&str>,
    png_output: Option<&crate::cli::OutputTarget>,
    wav_output: Option<&crate::cli::OutputTarget>,
    should_play: bool,
    check_only: bool,
    quiet: bool,
) -> Result<Vec<PathBuf>, String> {
    let mut written_paths = Vec::new();
    let effective_script_for_stem = if script_path.is_some() {
        script_path
    } else if target.is_some() && Path::new("game.rb").is_file() {
        Some(Path::new("game.rb"))
    } else {
        None
    };

    let (sfx_map, music_map) = if let Some(path) = script_path {
        let tail = load_tail_data_from_path(path)?;
        parse_tail_sounds(&tail)
    } else if target.is_some() && Path::new("game.rb").is_file() {
        let tail = load_tail_data_from_path(Path::new("game.rb"))?;
        parse_tail_sounds(&tail)
    } else {
        (HashMap::new(), HashMap::new())
    };

    if let Some(t) = target {
        let resolved = resolve_single_sound(&sfx_map, &music_map, t)?;
        let mut issues = Vec::new();
        match resolved {
            ResolvedSound::Sfx {
                label,
                kind,
                pcm,
                wav_bytes,
            } => {
                let is_inline = kind == "inline";
                let stats = analyze_pcm(&pcm);
                if !quiet {
                    print_audio_stats(&label, kind, &stats);
                }
                if check_only {
                    collect_audio_issues(&label, &stats, &mut issues);
                } else {
                    if let Some(png_tgt) = png_output {
                        let base = sfx_png_output_base_name(
                            effective_script_for_stem,
                            Some(&label),
                            is_inline,
                        );
                        let out =
                            resolve_output_target(png_tgt, Path::new("screenshots"), &base, "png");
                        let (rgba, w, h) = render_waveform_png(&label, kind, &pcm, &stats, None);
                        write_rgba_png(&out, &rgba, w, h)?;
                        if !quiet {
                            println!("  Waveform : {} ({}x{})", out.display(), w, h);
                        }
                        written_paths.push(out);
                    }
                    if let Some(wav_tgt) = wav_output {
                        let base =
                            sfx_wav_output_base_name(effective_script_for_stem, &label, is_inline);
                        let out =
                            resolve_output_target(wav_tgt, Path::new("screenshots"), &base, "wav");
                        write_wav_file(&out, &wav_bytes)?;
                        if !quiet {
                            println!("  WAV      : {} ({} bytes)", out.display(), wav_bytes.len());
                        }
                        written_paths.push(out);
                    }
                    if should_play && let Err(e) = play_wav_bytes_blocking(&wav_bytes) {
                        eprintln!("  [warn] Audio playback skipped: {}", e);
                    }
                }
            }
            ResolvedSound::Music { label, data } => {
                let stats = analyze_pcm(&data.pcm);
                if !quiet {
                    print_audio_stats(&label, "@MUSIC", &stats);
                }
                print_music_channels(&label, &data, quiet);
                if check_only {
                    collect_audio_issues(&label, &stats, &mut issues);
                } else {
                    if let Some(png_tgt) = png_output {
                        let base = sfx_png_output_base_name(
                            effective_script_for_stem,
                            Some(&label),
                            false,
                        );
                        let out =
                            resolve_output_target(png_tgt, Path::new("screenshots"), &base, "png");
                        let (rgba, w, h) = render_waveform_png(
                            &label,
                            "@MUSIC",
                            &data.pcm,
                            &stats,
                            Some(&data.spec),
                        );
                        write_rgba_png(&out, &rgba, w, h)?;
                        if !quiet {
                            println!("  PianoRoll: {} ({}x{})", out.display(), w, h);
                        }
                        written_paths.push(out);
                    }
                    if let Some(wav_tgt) = wav_output {
                        let base =
                            sfx_wav_output_base_name(effective_script_for_stem, &label, false);
                        let out =
                            resolve_output_target(wav_tgt, Path::new("screenshots"), &base, "wav");
                        write_wav_file(&out, &data.wav_bytes)?;
                        if !quiet {
                            println!(
                                "  WAV      : {} ({} bytes)",
                                out.display(),
                                data.wav_bytes.len()
                            );
                        }
                        written_paths.push(out);
                    }
                    if should_play && let Err(e) = play_wav_bytes_blocking(&data.wav_bytes) {
                        eprintln!("  [warn] Audio playback skipped: {}", e);
                    }
                }
            }
        }
        if !issues.is_empty() {
            return Err(format!("Audio check failed: {}", issues.join("; ")));
        }
        return Ok(written_paths);
    }

    // target 未指定: 定義済み @SFX / @MUSIC の一覧サマリ出力
    let mut sfx_sorted: BTreeMap<String, &SfxData> = BTreeMap::new();
    for (k, v) in &sfx_map {
        sfx_sorted.insert(k.to_string(), v);
    }
    let mut music_sorted: BTreeMap<String, &MusicData> = BTreeMap::new();
    for (k, v) in &music_map {
        music_sorted.insert(k.to_string(), v);
    }

    let source_label = script_path
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "game.rb".to_string());

    if sfx_sorted.is_empty() && music_sorted.is_empty() {
        if check_only {
            if !quiet {
                println!(
                    "[uk sfx] SKIP: No @SFX or @MUSIC definitions found in `{}`",
                    source_label
                );
            }
            return Ok(written_paths);
        }
        return Err(format!(
            "No @SFX or @MUSIC definitions found in `{}`",
            source_label
        ));
    }

    let mut issues = Vec::new();
    for (label, sfx) in &sfx_sorted {
        let stats = analyze_pcm(&sfx.pcm);
        if !quiet {
            print_audio_stats(label, "@SFX", &stats);
        }
        if check_only {
            collect_audio_issues(label, &stats, &mut issues);
        }
    }
    for (label, music) in &music_sorted {
        let stats = analyze_pcm(&music.pcm);
        if !quiet {
            print_audio_stats(label, "@MUSIC", &stats);
        }
        print_music_channels(label, music, quiet);
        if check_only {
            collect_audio_issues(label, &stats, &mut issues);
        }
    }

    if check_only {
        if !issues.is_empty() {
            return Err(format!("Audio check failed: {}", issues.join("; ")));
        }
        if !quiet {
            println!(
                "[uk sfx] OK: {} ({} SFX, {} MUSIC)",
                source_label,
                sfx_sorted.len(),
                music_sorted.len()
            );
        }
        return Ok(written_paths);
    }

    if let Some(png_tgt) = png_output {
        let mut panels = Vec::new();
        for (label, sfx) in &sfx_sorted {
            let stats = analyze_pcm(&sfx.pcm);
            panels.push(render_waveform_png(label, "@SFX", &sfx.pcm, &stats, None));
        }
        for (label, music) in &music_sorted {
            let stats = analyze_pcm(&music.pcm);
            panels.push(render_waveform_png(
                label,
                "@MUSIC",
                &music.pcm,
                &stats,
                Some(&music.spec),
            ));
        }
        if let Some((rgba, w, h)) = render_stacked_waveforms_png(&panels) {
            let base = sfx_png_output_base_name(script_path, None, false);
            let out = resolve_output_target(png_tgt, Path::new("screenshots"), &base, "png");
            write_rgba_png(&out, &rgba, w, h)?;
            if !quiet {
                println!(
                    "[uk sfx] Saved waveform overview PNG ({} sound(s)) -> {} ({}x{})",
                    panels.len(),
                    out.display(),
                    w,
                    h
                );
            }
            written_paths.push(out);
        }
    }

    if let Some(wav_tgt) = wav_output {
        let mut all_wavs: Vec<(&str, &[u8])> = Vec::new();
        for (label, sfx) in &sfx_sorted {
            all_wavs.push((label.as_str(), sfx.wav_bytes.as_slice()));
        }
        for (label, music) in &music_sorted {
            all_wavs.push((label.as_str(), music.wav_bytes.as_slice()));
        }

        match wav_tgt {
            crate::cli::OutputTarget::Auto => {
                for (label, wav_bytes) in all_wavs {
                    let base = sfx_wav_output_base_name(script_path, label, false);
                    let out = next_numbered_output_path(Path::new("screenshots"), &base, "wav");
                    write_wav_file(&out, wav_bytes)?;
                    if !quiet {
                        println!(
                            "[uk sfx] Saved WAV for {} -> {} ({} bytes)",
                            label,
                            out.display(),
                            wav_bytes.len()
                        );
                    }
                    written_paths.push(out);
                }
            }
            crate::cli::OutputTarget::Path(p) if is_directory_output_path(p) => {
                for (label, wav_bytes) in all_wavs {
                    let base = sfx_wav_output_base_name(script_path, label, false);
                    let out = next_numbered_output_path(p, &base, "wav");
                    write_wav_file(&out, wav_bytes)?;
                    if !quiet {
                        println!(
                            "[uk sfx] Saved WAV for {} -> {} ({} bytes)",
                            label,
                            out.display(),
                            wav_bytes.len()
                        );
                    }
                    written_paths.push(out);
                }
            }
            crate::cli::OutputTarget::Path(p) => {
                if all_wavs.len() == 1 {
                    let (label, wav_bytes) = all_wavs[0];
                    write_wav_file(p, wav_bytes)?;
                    if !quiet {
                        println!(
                            "[uk sfx] Saved WAV for {} -> {} ({} bytes)",
                            label,
                            p.display(),
                            wav_bytes.len()
                        );
                    }
                    written_paths.push(p.clone());
                } else {
                    let parent = p.parent().unwrap_or_else(|| Path::new("screenshots"));
                    let stem = p
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("sfx");
                    for (label, wav_bytes) in all_wavs {
                        let out = parent.join(format!(
                            "{}_{}.wav",
                            stem,
                            sanitize_filename_part(label)
                        ));
                        write_wav_file(&out, wav_bytes)?;
                        if !quiet {
                            println!(
                                "[uk sfx] Saved WAV for {} -> {} ({} bytes)",
                                label,
                                out.display(),
                                wav_bytes.len()
                            );
                        }
                        written_paths.push(out);
                    }
                }
            }
        }
    }

    Ok(written_paths)
}

fn collect_sound_watch_mtimes(script_path: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    let mut paths = vec![script_path.to_path_buf()];
    paths.extend(crate::bundle::find_associated_resource_paths(script_path));
    paths
        .into_iter()
        .map(|p| {
            let m = fs::metadata(&p).and_then(|meta| meta.modified()).ok();
            (p, m)
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn cmd_preview_sfx_full(
    script_path: Option<&Path>,
    target: Option<&str>,
    png_output: Option<&crate::cli::OutputTarget>,
    wav_output: Option<&crate::cli::OutputTarget>,
    play: Option<bool>,
    watch: bool,
    check_only: bool,
    quiet: bool,
) -> Result<Vec<PathBuf>, String> {
    let should_play = if check_only {
        false
    } else {
        play.unwrap_or(png_output.is_none() && wav_output.is_none())
    };
    let written = run_sfx_once(
        script_path,
        target,
        png_output,
        wav_output,
        should_play,
        check_only,
        quiet,
    )?;

    if watch {
        let watch_path = script_path.unwrap_or_else(|| Path::new("game.rb"));
        if !watch_path.exists() {
            return Err(format!(
                "Cannot watch `{}`: file not found",
                watch_path.display()
            ));
        }
        if !quiet {
            println!(
                "[uk sfx] Watching `{}` for changes (Ctrl+C to stop)...",
                watch_path.display()
            );
        }
        let mut last_mtimes = collect_sound_watch_mtimes(watch_path);
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let cur_mtimes = collect_sound_watch_mtimes(watch_path);
            if cur_mtimes != last_mtimes {
                last_mtimes = cur_mtimes;
                if !quiet {
                    println!("--- Reloaded ---");
                }
                if let Err(e) = run_sfx_once(
                    Some(watch_path),
                    target,
                    png_output,
                    wav_output,
                    should_play,
                    check_only,
                    quiet,
                ) {
                    eprintln!("[uk sfx] Error: {}", e);
                }
            }
        }
    }

    Ok(written)
}

pub fn cmd_preview_sfx(
    script_path: Option<&Path>,
    target: Option<&str>,
    output_path: Option<&Path>,
    play: Option<bool>,
    watch: bool,
    check_only: bool,
    quiet: bool,
) -> Result<(), String> {
    let png_opt = output_path.map(|p| crate::cli::OutputTarget::Path(p.to_path_buf()));
    cmd_preview_sfx_full(
        script_path,
        target,
        png_opt.as_ref(),
        None,
        play,
        watch,
        check_only,
        quiet,
    )
    .map(|_| ())
}

// ==========================================
// `uk preview map` / `uk map`
// ==========================================

pub struct MapPreviewItem {
    pub name: String,
    pub display_name: String,
    pub tilemap: Tilemap,
    pub width: usize,
    pub height: usize,
    pub tile_w: usize,
    pub tile_h: usize,
    pub placed_cells: usize,
    pub empty_cells: usize,
    pub unique_tiles: usize,
    pub objects: Vec<MapObject>,
    pub missing_by_id: BTreeMap<i32, Vec<(i32, i32)>>,
    pub missing_cells: HashMap<(i32, i32), i32>,
    pub unresolved_tokens: Vec<UnresolvedMapToken>,
    pub unresolved_cells: HashMap<(i32, i32), String>,
}

pub fn map_output_base_name(script_path: &Path, target: Option<&str>) -> String {
    let stem = script_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("map");
    if let Some(t) = target {
        format!("{}_{}", stem, sanitize_filename_part(t))
    } else {
        format!("{}_map", stem)
    }
}

fn bank_tile_has_pixels(bank0: Option<&BankData>, tile_id: i32) -> bool {
    let Some(bank) = bank0 else {
        return false;
    };
    if tile_id < 0 || bank.sheet_width < 16 || bank.sheet_height < 16 {
        return false;
    }
    let cols = (bank.sheet_width / 16).max(1) as i32;
    let ux = (tile_id % cols) * 16;
    let vy = (tile_id / cols) * 16;
    if ux < 0
        || vy < 0
        || (ux + 16) as u16 > bank.sheet_width
        || (vy + 16) as u16 > bank.sheet_height
    {
        return false;
    }
    let bw = bank.width as usize;
    for py in 0..16usize {
        for px in 0..16usize {
            let off = ((vy as usize + py) * bw + (ux as usize + px)) * 4;
            if bank.rgba.get(off + 3).copied().unwrap_or(0) > 0 {
                return true;
            }
        }
    }
    false
}

fn build_map_preview_items(
    tail_data: &str,
    sprites: &HashMap<i32, SpriteData>,
    banks: &HashMap<i32, BankData>,
    name_table: &HashMap<String, Vec<i32>>,
    target: Option<&str>,
    script_path: &Path,
) -> Result<(Vec<MapPreviewItem>, bool), String> {
    let empty_aliases: HashMap<char, i32> = HashMap::new();
    let (store, _aliases) = parse_tail_maps_and_objects(tail_data, &empty_aliases, name_table);

    if store.order.is_empty() {
        if let Some(t) = target {
            let clean = normalize_map_name(t);
            return Err(format!(
                "Map `:{}` not found in `{}` (no @MAP definitions)",
                clean,
                script_path.display()
            ));
        }
        return Ok((Vec::new(), true));
    }

    let selected_names: Vec<String> = if let Some(t) = target {
        let clean = normalize_map_name(t);
        if !store.order.iter().any(|n| n == &clean) {
            return Err(format!(
                "Map `:{}` not found in `{}`",
                clean,
                script_path.display()
            ));
        }
        vec![clean]
    } else {
        store.order.clone()
    };

    let bank0 = banks.get(&0);
    let mut items = Vec::with_capacity(selected_names.len());

    for name in selected_names {
        let tmap = store
            .maps
            .get(&name)
            .map(|rc| rc.borrow().clone())
            .unwrap_or_default();

        let mut max_x = tmap.width.max(0);
        let mut max_y = tmap.height.max(0);
        for &(cx, cy) in tmap.cells.keys() {
            if cx >= 0 && cx + 1 > max_x {
                max_x = cx + 1;
            }
            if cy >= 0 && cy + 1 > max_y {
                max_y = cy + 1;
            }
        }
        let unresolved_for_map: Vec<UnresolvedMapToken> = store
            .unresolved_tokens
            .iter()
            .filter(|u| u.map_name == name)
            .cloned()
            .collect();
        for u in &unresolved_for_map {
            if u.x >= 0 && u.x + 1 > max_x {
                max_x = u.x + 1;
            }
            if u.y >= 0 && u.y + 1 > max_y {
                max_y = u.y + 1;
            }
        }

        let width = max_x.max(1) as usize;
        let height = max_y.max(1) as usize;

        let mut tile_w = 16usize;
        let mut tile_h = 16usize;
        let mut placed_cells = 0usize;
        let mut unique_ids = BTreeSet::new();
        let mut missing_by_id: BTreeMap<i32, Vec<(i32, i32)>> = BTreeMap::new();
        let mut missing_cells: HashMap<(i32, i32), i32> = HashMap::new();

        // タイルサイズをマップ内で最初に解決できたスプライトに合わせる
        let mut sorted_cells: Vec<((i32, i32), i32)> =
            tmap.cells.iter().map(|(&k, &v)| (k, v)).collect();
        sorted_cells.sort_by_key(|&((cx, cy), _)| (cy, cx));

        let mut found_tile_size = false;
        for ((cx, cy), tile_id) in sorted_cells {
            if tile_id < 0 {
                continue;
            }
            placed_cells += 1;
            unique_ids.insert(tile_id);
            if let Some(sp) = sprites.get(&tile_id) {
                if !found_tile_size {
                    tile_w = (sp.width as usize).max(1);
                    tile_h = (sp.height as usize).max(1);
                    found_tile_size = true;
                }
            } else if !bank_tile_has_pixels(bank0, tile_id) {
                missing_by_id.entry(tile_id).or_default().push((cx, cy));
                missing_cells.insert((cx, cy), tile_id);
            }
        }

        let mut unresolved_cells: HashMap<(i32, i32), String> = HashMap::new();
        for u in &unresolved_for_map {
            unresolved_cells.insert((u.x, u.y), u.token.clone());
        }

        let total_cells = width * height;
        let empty_cells = total_cells.saturating_sub(placed_cells);
        let objects = store
            .objects_by_map
            .get(&name)
            .cloned()
            .unwrap_or_default();

        items.push(MapPreviewItem {
            display_name: format!(":{}", name),
            name,
            tilemap: tmap,
            width,
            height,
            tile_w,
            tile_h,
            placed_cells,
            empty_cells,
            unique_tiles: unique_ids.len(),
            objects,
            missing_by_id,
            missing_cells,
            unresolved_tokens: unresolved_for_map,
            unresolved_cells,
        });
    }

    Ok((items, false))
}

fn choose_map_auto_scale(items: &[MapPreviewItem]) -> usize {
    let max_px_w = items
        .iter()
        .map(|it| it.width * it.tile_w)
        .max()
        .unwrap_or(256);
    let sum_px_h: usize = items.iter().map(|it| it.height * it.tile_h).sum();

    if items.len() <= 1 {
        if max_px_w <= 160 && sum_px_h <= 160 {
            4
        } else if max_px_w <= 320 && sum_px_h <= 320 {
            3
        } else if max_px_w <= 640 && sum_px_h <= 640 {
            2
        } else {
            1
        }
    } else if max_px_w <= 256 && sum_px_h <= 384 {
        2
    } else {
        1
    }
}

pub fn render_maps_overview_rgba(
    items: &[MapPreviewItem],
    sprites: &HashMap<i32, SpriteData>,
    banks: &HashMap<i32, BankData>,
    header_title: &str,
    scale: usize,
) -> (Vec<u8>, usize, usize) {
    render_maps_overview_rgba_with_opts(
        items,
        sprites,
        banks,
        header_title,
        scale,
        true,
        true,
        None,
    )
}

pub fn render_maps_overview_rgba_with_opts(
    items: &[MapPreviewItem],
    sprites: &HashMap<i32, SpriteData>,
    banks: &HashMap<i32, BankData>,
    header_title: &str,
    scale: usize,
    show_grid: bool,
    show_objects: bool,
    grid: Option<(usize, usize)>,
) -> (Vec<u8>, usize, usize) {
    let scale = scale.clamp(1, 16);
    let pad = 16usize;
    let top_header_h = 28usize;
    let card_pad = 10usize;
    let card_header_h = 18usize;
    let ruler_left = 26usize;
    let ruler_top = 12usize;
    let card_gap = 14usize;

    let bank0 = banks.get(&0);

    struct PanelLayout {
        w: usize,
        h: usize,
        grid_w: usize,
        grid_h: usize,
    }

    let mut panels = Vec::with_capacity(items.len());
    let header_min_w = header_title.len() * 6 + pad * 2;

    for item in items.iter() {
        let grid_w = item.width * item.tile_w * scale;
        let grid_h = item.height * item.tile_h * scale;
        let warn_cnt = item.missing_cells.len() + item.unresolved_tokens.len();
        let meta_str = if warn_cnt > 0 {
            format!(
                "{}  {}x{} ({}x{}px) | tiles:{}/{} | obj:{} | WARN:{}",
                item.display_name,
                item.width,
                item.height,
                item.width * item.tile_w,
                item.height * item.tile_h,
                item.placed_cells,
                item.width * item.height,
                item.objects.len(),
                warn_cnt
            )
        } else {
            format!(
                "{}  {}x{} ({}x{}px) | tiles:{}/{} | obj:{}",
                item.display_name,
                item.width,
                item.height,
                item.width * item.tile_w,
                item.height * item.tile_h,
                item.placed_cells,
                item.width * item.height,
                item.objects.len()
            )
        };
        let min_header_w = meta_str.len() * 6 + 8;
        let content_w = (ruler_left + grid_w).max(min_header_w);
        let w = card_pad * 2 + content_w;
        let h = card_pad * 2 + card_header_h + ruler_top + grid_h;
        panels.push(PanelLayout {
            w,
            h,
            grid_w,
            grid_h,
        });
    }

    let cols = match grid {
        Some((c, _)) if !items.is_empty() => c.max(1),
        _ => 1,
    };
    let used_rows = if items.is_empty() {
        0
    } else {
        (items.len() + cols - 1) / cols
    };

    let mut col_widths = vec![0usize; cols];
    let mut row_heights = vec![0usize; used_rows];
    for (idx, layout) in panels.iter().enumerate() {
        let c = idx % cols;
        let r = idx / cols;
        col_widths[c] = col_widths[c].max(layout.w);
        row_heights[r] = row_heights[r].max(layout.h);
    }

    let total_panels_w: usize =
        col_widths.iter().sum::<usize>() + cols.saturating_sub(1) * card_gap;
    let total_panels_h: usize =
        row_heights.iter().sum::<usize>() + used_rows.saturating_sub(1) * card_gap;

    let mut col_x = vec![pad; cols];
    for c in 1..cols {
        col_x[c] = col_x[c - 1] + col_widths[c - 1] + card_gap;
    }
    let mut row_y = vec![top_header_h + pad; used_rows];
    for r in 1..used_rows {
        row_y[r] = row_y[r - 1] + row_heights[r - 1] + card_gap;
    }

    let canvas_w = (total_panels_w + pad * 2).max(header_min_w).max(320);
    let canvas_h = top_header_h + pad * 2 + total_panels_h;
    let mut buf = vec![0u8; canvas_w * canvas_h * 4];

    // 背景
    fill_rect_rgba(
        &mut buf,
        canvas_w,
        canvas_h,
        0,
        0,
        canvas_w as i32,
        canvas_h as i32,
        [20, 23, 30, 255],
    );
    // トップヘッダバー
    fill_rect_rgba(
        &mut buf,
        canvas_w,
        canvas_h,
        0,
        0,
        canvas_w as i32,
        top_header_h as i32,
        [28, 32, 42, 255],
    );
    fill_rect_rgba(
        &mut buf,
        canvas_w,
        canvas_h,
        0,
        top_header_h as i32 - 1,
        canvas_w as i32,
        1,
        [56, 62, 80, 255],
    );
    draw_text_rgba(
        &mut buf,
        canvas_w,
        canvas_h,
        pad as i32,
        10,
        header_title,
        [220, 228, 244, 255],
        1,
    );

    let checker_a = [24, 27, 36, 255];
    let checker_b = [30, 34, 44, 255];
    let grid_line_col = [42, 48, 62, 255];

    for (idx, (item, layout)) in items.iter().zip(panels.iter()).enumerate() {
        let c = idx % cols;
        let r = idx / cols;
        let card_x = col_x[c];
        let card_y = row_y[r];

        // カード背景＆枠
        fill_rect_rgba(
            &mut buf,
            canvas_w,
            canvas_h,
            card_x as i32,
            card_y as i32,
            layout.w as i32,
            layout.h as i32,
            [28, 33, 44, 255],
        );
        draw_rect_outline_rgba(
            &mut buf,
            canvas_w,
            canvas_h,
            card_x as i32,
            card_y as i32,
            layout.w as i32,
            layout.h as i32,
            [64, 72, 92, 255],
        );

        let warn_cnt = item.missing_cells.len() + item.unresolved_tokens.len();
        let meta_str = if warn_cnt > 0 {
            format!(
                "{}  {}x{} ({}x{}px) | tiles:{}/{} | obj:{} | WARN:{}",
                item.display_name,
                item.width,
                item.height,
                item.width * item.tile_w,
                item.height * item.tile_h,
                item.placed_cells,
                item.width * item.height,
                item.objects.len(),
                warn_cnt
            )
        } else {
            format!(
                "{}  {}x{} ({}x{}px) | tiles:{}/{} | obj:{}",
                item.display_name,
                item.width,
                item.height,
                item.width * item.tile_w,
                item.height * item.tile_h,
                item.placed_cells,
                item.width * item.height,
                item.objects.len()
            )
        };
        let header_color = if warn_cnt > 0 {
            [255, 160, 190, 255]
        } else {
            [140, 215, 255, 255]
        };
        draw_text_rgba(
            &mut buf,
            canvas_w,
            canvas_h,
            (card_x + card_pad) as i32,
            (card_y + card_pad) as i32,
            &meta_str,
            header_color,
            1,
        );

        let origin_x = card_x + card_pad + ruler_left;
        let origin_y = card_y + card_pad + card_header_h + ruler_top;
        let cell_w_px = item.tile_w * scale;
        let cell_h_px = item.tile_h * scale;

        // 座標ルーラー（上端・左端）
        let x_step = if cell_w_px < 10 { 10 } else { 5 };
        let y_step = if cell_h_px < 10 { 10 } else { 5 };
        for cx in (0..item.width).step_by(x_step) {
            let rx = origin_x + cx * cell_w_px;
            fill_rect_rgba(
                &mut buf,
                canvas_w,
                canvas_h,
                rx as i32,
                origin_y as i32 - 3,
                1,
                3,
                [110, 122, 150, 255],
            );
            draw_text_rgba(
                &mut buf,
                canvas_w,
                canvas_h,
                rx as i32 + 1,
                origin_y as i32 - 11,
                &cx.to_string(),
                [150, 162, 190, 255],
                1,
            );
        }
        for cy in (0..item.height).step_by(y_step) {
            let ry = origin_y + cy * cell_h_px;
            fill_rect_rgba(
                &mut buf,
                canvas_w,
                canvas_h,
                origin_x as i32 - 3,
                ry as i32,
                3,
                1,
                [110, 122, 150, 255],
            );
            let label = cy.to_string();
            let lx = origin_x as i32 - 5 - (label.len() as i32 * 6);
            draw_text_rgba(
                &mut buf,
                canvas_w,
                canvas_h,
                lx.max(card_x as i32 + 2),
                ry as i32 + 1,
                &label,
                [150, 162, 190, 255],
                1,
            );
        }

        // 各セルの描画
        let checker_sz = (4 * scale).max(4);
        for cy in 0..item.height {
            for cx in 0..item.width {
                let dst_x = origin_x + cx * cell_w_px;
                let dst_y = origin_y + cy * cell_h_px;
                let tile_id = item.tilemap.get(cx as i32, cy as i32);

                // 空セル / 透過背景用の控えめな暗色チェッカー
                for py in 0..cell_h_px {
                    for px in 0..cell_w_px {
                        let is_a = ((px / checker_sz) + (py / checker_sz)) % 2 == 0;
                        let bg = if is_a { checker_a } else { checker_b };
                        let off = ((dst_y + py) * canvas_w + (dst_x + px)) * 4;
                        buf[off..off + 4].copy_from_slice(&bg);
                    }
                }

                if let Some(_tok) = item.unresolved_cells.get(&(cx as i32, cy as i32)) {
                    // 未解決トークン警告セル
                    fill_rect_rgba(
                        &mut buf,
                        canvas_w,
                        canvas_h,
                        dst_x as i32,
                        dst_y as i32,
                        cell_w_px as i32,
                        cell_h_px as i32,
                        [95, 20, 58, 255],
                    );
                    draw_rect_outline_rgba(
                        &mut buf,
                        canvas_w,
                        canvas_h,
                        dst_x as i32,
                        dst_y as i32,
                        cell_w_px as i32,
                        cell_h_px as i32,
                        [255, 64, 160, 255],
                    );
                    draw_text_rgba(
                        &mut buf,
                        canvas_w,
                        canvas_h,
                        dst_x as i32 + ((cell_w_px as i32 - 5).max(1) / 2),
                        dst_y as i32 + ((cell_h_px as i32 - 7).max(1) / 2),
                        "?",
                        [255, 225, 240, 255],
                        1,
                    );
                } else if tile_id < 0 {
                    // 空セル境界線（上・左のみ薄く描画して格子を可視化）
                    if show_grid {
                        fill_rect_rgba(
                            &mut buf,
                            canvas_w,
                            canvas_h,
                            dst_x as i32,
                            dst_y as i32,
                            cell_w_px as i32,
                            1,
                            grid_line_col,
                        );
                        fill_rect_rgba(
                            &mut buf,
                            canvas_w,
                            canvas_h,
                            dst_x as i32,
                            dst_y as i32,
                            1,
                            cell_h_px as i32,
                            grid_line_col,
                        );
                    }
                } else if let Some(sp) = sprites.get(&tile_id) {
                    let sw = (sp.width as usize).min(item.tile_w);
                    let sh = (sp.height as usize).min(item.tile_h);
                    for sy in 0..sh {
                        for sx in 0..sw {
                            let src_off = (sy * sp.width as usize + sx) * 4;
                            let src_px = [
                                sp.rgba[src_off],
                                sp.rgba[src_off + 1],
                                sp.rgba[src_off + 2],
                                sp.rgba[src_off + 3],
                            ];
                            if src_px[3] == 0 {
                                continue;
                            }
                            for dy in 0..scale {
                                for dx in 0..scale {
                                    let dst_off = ((dst_y + sy * scale + dy) * canvas_w
                                        + (dst_x + sx * scale + dx))
                                        * 4;
                                    blend_pixel(&mut buf[dst_off..dst_off + 4], src_px);
                                }
                            }
                        }
                    }
                } else if bank_tile_has_pixels(bank0, tile_id)
                    && let Some(bank) = bank0
                {
                    let cols = (bank.sheet_width / 16).max(1) as i32;
                    let ux = ((tile_id % cols) * 16) as usize;
                    let vy = ((tile_id / cols) * 16) as usize;
                    let bw = bank.width as usize;
                    for sy in 0..16usize.min(item.tile_h) {
                        for sx in 0..16usize.min(item.tile_w) {
                            let src_off = ((vy + sy) * bw + (ux + sx)) * 4;
                            let src_px = [
                                bank.rgba[src_off],
                                bank.rgba[src_off + 1],
                                bank.rgba[src_off + 2],
                                bank.rgba[src_off + 3],
                            ];
                            if src_px[3] == 0 {
                                continue;
                            }
                            for dy in 0..scale {
                                for dx in 0..scale {
                                    let dst_off = ((dst_y + sy * scale + dy) * canvas_w
                                        + (dst_x + sx * scale + dx))
                                        * 4;
                                    blend_pixel(&mut buf[dst_off..dst_off + 4], src_px);
                                }
                            }
                        }
                    }
                } else {
                    // 未定義スプライト ID 警告セル
                    fill_rect_rgba(
                        &mut buf,
                        canvas_w,
                        canvas_h,
                        dst_x as i32,
                        dst_y as i32,
                        cell_w_px as i32,
                        cell_h_px as i32,
                        [95, 20, 58, 255],
                    );
                    draw_rect_outline_rgba(
                        &mut buf,
                        canvas_w,
                        canvas_h,
                        dst_x as i32,
                        dst_y as i32,
                        cell_w_px as i32,
                        cell_h_px as i32,
                        [255, 64, 160, 255],
                    );
                    let id_label = if cell_w_px >= 18 {
                        tile_id.to_string()
                    } else {
                        "?".to_string()
                    };
                    let lx = dst_x as i32 + ((cell_w_px as i32 - (id_label.len() as i32 * 6 - 1)).max(1) / 2);
                    let ly = dst_y as i32 + ((cell_h_px as i32 - 7).max(1) / 2);
                    draw_text_rgba(
                        &mut buf,
                        canvas_w,
                        canvas_h,
                        lx,
                        ly,
                        &id_label,
                        [255, 225, 240, 255],
                        1,
                    );
                }
            }
        }

        // マップ外周枠線
        draw_rect_outline_rgba(
            &mut buf,
            canvas_w,
            canvas_h,
            origin_x as i32 - 1,
            origin_y as i32 - 1,
            layout.grid_w as i32 + 2,
            layout.grid_h as i32 + 2,
            [78, 88, 114, 255],
        );

        // @OBJECTS オーバーレイ
        if show_objects {
            for obj in &item.objects {
                let ox = origin_x as i32 + obj.x * scale as i32;
                let oy = origin_y as i32 + obj.y * scale as i32;
                let marker_sz = (8 * scale as i32).clamp(6, 16);

                // 黒縁 + 黄色/シアン枠マーカー
                draw_rect_outline_rgba(
                    &mut buf,
                    canvas_w,
                    canvas_h,
                    ox - 1,
                    oy - 1,
                    marker_sz + 2,
                    marker_sz + 2,
                    [14, 16, 22, 255],
                );
                draw_rect_outline_rgba(
                    &mut buf,
                    canvas_w,
                    canvas_h,
                    ox,
                    oy,
                    marker_sz,
                    marker_sz,
                    [255, 220, 64, 255],
                );

                // type ラベル
                let label = &obj.obj_type;
                if !label.is_empty() {
                    let lw = (label.chars().count() * 6 + 3) as i32;
                    let lx = ox;
                    let ly = if oy >= origin_y as i32 + 10 {
                        oy - 9
                    } else {
                        oy + marker_sz + 2
                    };
                    fill_rect_rgba(
                        &mut buf,
                        canvas_w,
                        canvas_h,
                        lx,
                        ly,
                        lw,
                        9,
                        [16, 20, 30, 235],
                    );
                    draw_text_rgba(
                        &mut buf,
                        canvas_w,
                        canvas_h,
                        lx + 2,
                        ly + 1,
                        label,
                        [255, 235, 110, 255],
                        1,
                    );
                }
            }
        }
    }

    (buf, canvas_w, canvas_h)
}

pub fn cmd_preview_map(
    script_path: &Path,
    target: Option<&str>,
    output_path: Option<&Path>,
    scale_opt: Option<usize>,
    grid: Option<(usize, usize)>,
    check_only: bool,
    quiet: bool,
) -> Result<(), String> {
    let tail_data = load_tail_data_from_path(script_path)?;
    let base_dir = script_path.parent();
    let (sprites, banks, _palettes, name_table) = parse_tail_resources_full(&tail_data, base_dir);
    let empty_aliases: HashMap<char, i32> = HashMap::new();
    let (store, _aliases) = parse_tail_maps_and_objects(&tail_data, &empty_aliases, &name_table);
    let (items, is_empty) =
        build_map_preview_items(&tail_data, &sprites, &banks, &name_table, target, script_path)?;

    for w in &store.warnings {
        eprintln!("{}", w);
    }

    if is_empty {
        if check_only {
            if !quiet {
                println!(
                    "[uk map] SKIP: No @MAP definitions found in `{}`",
                    script_path.display()
                );
            }
            return Ok(());
        }
        return Err(format!(
            "No @MAP definitions found in `{}`",
            script_path.display()
        ));
    }

    let mut total_issues = 0usize;
    let mut total_placed = 0usize;
    let mut total_objects = 0usize;

    for item in &items {
        total_placed += item.placed_cells;
        total_objects += item.objects.len();

        if !quiet {
            println!(
                "  - {} : {}x{} cells ({}x{}px), placed={}, empty={}, types={}, objects={}",
                item.display_name,
                item.width,
                item.height,
                item.width * item.tile_w,
                item.height * item.tile_h,
                item.placed_cells,
                item.empty_cells,
                item.unique_tiles,
                item.objects.len()
            );
        }

        for (tile_id, coords) in &item.missing_by_id {
            total_issues += coords.len();
            let sample = coords[0];
            eprintln!(
                "[WARNING] Map {}: undefined sprite ID {} ({} cell(s), e.g. ({}, {}))",
                item.display_name,
                tile_id,
                coords.len(),
                sample.0,
                sample.1
            );
        }

        let mut unresolved_grouped: BTreeMap<&str, Vec<(i32, i32)>> = BTreeMap::new();
        for u in &item.unresolved_tokens {
            unresolved_grouped
                .entry(u.token.as_str())
                .or_default()
                .push((u.x, u.y));
        }
        for (tok, coords) in unresolved_grouped {
            total_issues += coords.len();
            let sample = coords[0];
            eprintln!(
                "[WARNING] Map {}: unresolved tile token `{}` ({} cell(s), e.g. ({}, {}))",
                item.display_name,
                tok,
                coords.len(),
                sample.0,
                sample.1
            );
        }
    }

    let selected_map_names: BTreeSet<&str> = items.iter().map(|it| it.name.as_str()).collect();
    for ov in store.find_object_tile_overlaps() {
        if selected_map_names.contains(ov.map_name.as_str()) {
            eprintln!(
                "[WARNING] Map :{}: @OBJECTS :{} at ({}, {}) overlaps non-empty tile (id={})",
                ov.map_name, ov.obj_type, ov.x, ov.y, ov.tile_id
            );
        }
    }

    if check_only {
        if total_issues > 0 {
            return Err(format!(
                "Map validation failed: {} undefined/unresolved tile reference(s) in `{}`",
                total_issues,
                script_path.display()
            ));
        }
        if !quiet {
            println!(
                "[uk map] OK: {} ({} map(s), {} placed cell(s), {} object(s))",
                script_path.display(),
                items.len(),
                total_placed,
                total_objects
            );
        }
        return Ok(());
    }

    let scale = scale_opt
        .unwrap_or_else(|| choose_map_auto_scale(&items))
        .clamp(1, 16);

    let header_title = format!(
        "{} | {} map(s), {} placed, {} obj | {}x",
        script_path.display(),
        items.len(),
        total_placed,
        total_objects,
        scale
    );

    let (rgba, out_w, out_h) = render_maps_overview_rgba_with_opts(
        &items,
        &sprites,
        &banks,
        &header_title,
        scale,
        true,
        true,
        grid,
    );
    let base = map_output_base_name(script_path, target);
    let out_path = resolve_output_path(output_path, Path::new("screenshots"), &base, "png");

    write_rgba_png(&out_path, &rgba, out_w, out_h)?;

    if !quiet {
        println!(
            "[uk map] Saved {} ({}x{}, {} map(s), {} placed cell(s), {} object(s), scale {}x)",
            out_path.display(),
            out_w,
            out_h,
            items.len(),
            total_placed,
            total_objects,
            scale
        );
    }

    Ok(())
}


// ==========================================
// ホットリロード付きライブプレビューウィンドウ (`uk preview <spr|sfx|map>`)
// ==========================================

#[derive(Debug, Clone)]
pub struct SoundPreviewEntry {
    pub id_key: String,
    pub label: String,
    pub kind: String,
    pub is_music: bool,
    pub is_inline: bool,
    pub spec: String,
    pub pcm: Vec<i16>,
    pub wav_bytes: Vec<u8>,
    pub stats: AudioStats,
    pub channels: [Option<crate::sound::MusicChannelInfo>; 4],
    pub pattern_steps: usize,
    pub mismatch_warning: Option<String>,
}

/// ホットリロード前後のサウンドエントリ一覧を比較し、
/// `(変更・新規追加された id_key 集合, 自動再生すべき next 内のインデックス)` を返す。
/// 変更が複数ある場合は `@MUSIC` を優先し、なければ先頭の変更 `@SFX` を返す。
pub fn detect_changed_sound_entries(
    prev: &[SoundPreviewEntry],
    next: &[SoundPreviewEntry],
) -> (HashSet<String>, Option<usize>) {
    let mut prev_by_key: HashMap<&str, &SoundPreviewEntry> = HashMap::with_capacity(prev.len());
    for entry in prev {
        prev_by_key.insert(entry.id_key.as_str(), entry);
    }

    let mut changed_keys = HashSet::new();
    let mut first_music_idx: Option<usize> = None;
    let mut first_any_idx: Option<usize> = None;

    for (idx, entry) in next.iter().enumerate() {
        let is_changed = match prev_by_key.get(entry.id_key.as_str()) {
            None => true,
            Some(old) => old.spec != entry.spec || old.pcm != entry.pcm,
        };
        if is_changed {
            changed_keys.insert(entry.id_key.clone());
            if first_any_idx.is_none() {
                first_any_idx = Some(idx);
            }
            if entry.is_music && first_music_idx.is_none() {
                first_music_idx = Some(idx);
            }
        }
    }

    let auto_idx = first_music_idx.or(first_any_idx);
    (changed_keys, auto_idx)
}

pub fn resolve_sound_preview_entries(
    script_path: Option<&Path>,
    target: Option<&str>,
) -> Result<(Vec<SoundPreviewEntry>, Option<String>), String> {
    let mut syntax_warn = None;
    let (sfx_map, music_map) = if let Some(path) = script_path {
        let (tail, warn) = load_tail_data_and_syntax_warning(path)?;
        syntax_warn = warn;
        parse_tail_sounds(&tail)
    } else if target.is_some() && Path::new("game.rb").is_file() {
        let (tail, warn) = load_tail_data_and_syntax_warning(Path::new("game.rb"))?;
        syntax_warn = warn;
        parse_tail_sounds(&tail)
    } else {
        (HashMap::new(), HashMap::new())
    };

    if let Some(t) = target {
        let resolved = resolve_single_sound(&sfx_map, &music_map, t)?;
        match resolved {
            ResolvedSound::Sfx {
                label,
                kind,
                pcm,
                wav_bytes,
            } => {
                let spec = SoundKey::from_tail_token(t.trim())
                    .and_then(|k| sfx_map.get(&k))
                    .map(|s| s.spec.clone())
                    .unwrap_or_else(|| t.trim().to_string());
                let stats = analyze_pcm(&pcm);
                return Ok((
                    vec![SoundPreviewEntry {
                        id_key: format!("sfx::{}", label),
                        label,
                        is_music: false,
                        is_inline: kind == "inline",
                        kind: kind.to_string(),
                        spec,
                        pcm,
                        wav_bytes,
                        stats,
                        channels: [None, None, None, None],
                        pattern_steps: 0,
                        mismatch_warning: None,
                    }],
                    syntax_warn,
                ));
            }
            ResolvedSound::Music { label, data } => {
                let stats = analyze_pcm(&data.pcm);
                let mismatch_warning = data.channel_length_mismatch_warning();
                return Ok((
                    vec![SoundPreviewEntry {
                        id_key: format!("music::{}", label),
                        label,
                        kind: "@MUSIC".to_string(),
                        is_music: true,
                        is_inline: false,
                        spec: data.spec,
                        pcm: data.pcm,
                        wav_bytes: data.wav_bytes,
                        stats,
                        channels: data.channels,
                        pattern_steps: data.pattern_steps,
                        mismatch_warning,
                    }],
                    syntax_warn,
                ));
            }
        }
    }

    let mut sfx_sorted: BTreeMap<String, &SfxData> = BTreeMap::new();
    for (k, v) in &sfx_map {
        sfx_sorted.insert(k.to_string(), v);
    }
    let mut music_sorted: BTreeMap<String, &MusicData> = BTreeMap::new();
    for (k, v) in &music_map {
        music_sorted.insert(k.to_string(), v);
    }

    let source_label = script_path
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "game.rb".to_string());

    if sfx_sorted.is_empty() && music_sorted.is_empty() {
        return Err(format!(
            "No @SFX or @MUSIC definitions found in `{}`",
            source_label
        ));
    }

    let mut entries = Vec::with_capacity(sfx_sorted.len() + music_sorted.len());
    for (label, data) in music_sorted {
        let stats = analyze_pcm(&data.pcm);
        let mismatch_warning = data.channel_length_mismatch_warning();
        entries.push(SoundPreviewEntry {
            id_key: format!("music::{}", label),
            label,
            kind: "@MUSIC".to_string(),
            is_music: true,
            is_inline: false,
            spec: data.spec.clone(),
            pcm: data.pcm.clone(),
            wav_bytes: data.wav_bytes.clone(),
            stats,
            channels: data.channels.clone(),
            pattern_steps: data.pattern_steps,
            mismatch_warning,
        });
    }
    for (label, sfx) in sfx_sorted {
        let stats = analyze_pcm(&sfx.pcm);
        entries.push(SoundPreviewEntry {
            id_key: format!("sfx::{}", label),
            label,
            kind: "@SFX".to_string(),
            is_music: false,
            is_inline: false,
            spec: sfx.spec.clone(),
            pcm: sfx.pcm.clone(),
            wav_bytes: sfx.wav_bytes.clone(),
            stats,
            channels: [None, None, None, None],
            pattern_steps: 0,
            mismatch_warning: None,
        });
    }

    Ok((entries, syntax_warn))
}

fn load_tail_data_and_syntax_warning(path: &Path) -> Result<(String, Option<String>), String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read `{}`: {}", path.display(), e))?;
    let is_rb = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("rb"))
        .unwrap_or(false);
    if is_rb {
        let syntax_warn = crate::cli::compile_ruby_script_str_with_filename(
            &content,
            Some(&path.to_string_lossy()),
        )
        .err()
        .map(|e| {
            let first = e.lines().next().unwrap_or(&e).trim();
            format!("Ruby Syntax Warning: {}", first)
        });
        let (_, embedded_tail) = split_ruby_source_and_tail(&content);
        let (merged_tail, _) = load_merged_tail_data(path, embedded_tail);
        Ok((merged_tail, syntax_warn))
    } else {
        Ok((content, None))
    }
}

fn collect_live_watch_snapshot(primary_path: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    let mut paths = vec![primary_path.to_path_buf()];
    paths.extend(crate::bundle::find_associated_resource_paths(primary_path));
    if let (Some(parent), Some(stem)) = (
        primary_path.parent(),
        primary_path.file_stem().and_then(|s| s.to_str()),
    ) {
        let rb_sibling = parent.join(format!("{}.rb", stem));
        if rb_sibling != primary_path && rb_sibling.exists() && !paths.contains(&rb_sibling) {
            paths.push(rb_sibling);
        }
    }
    paths
        .into_iter()
        .map(|p| {
            let mtime = fs::metadata(&p).and_then(|m| m.modified()).ok();
            (p, mtime)
        })
        .collect()
}

mod live_ui {
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    use macroquad::audio::{
        PlaySoundParams, Sound, load_sound_from_bytes, play_sound, stop_sound,
    };
    use macroquad::color::Color;
    use macroquad::input::{
        KeyCode, MouseButton, is_key_down, is_key_pressed, is_mouse_button_down,
        is_mouse_button_pressed, mouse_position, mouse_wheel,
    };
    use macroquad::math::vec2;
    use macroquad::shapes::{draw_line, draw_rectangle, draw_rectangle_lines};
    use macroquad::texture::{
        DrawTextureParams, FilterMode, Image as MqImage, Texture2D, draw_texture_ex,
    };
    use macroquad::time::{get_frame_time, get_time};
    use macroquad::window::{clear_background, next_frame, screen_height, screen_width};

    use crate::emoji::EmojiAtlas;
    use crate::font::BitmapFont;
    use crate::{BankData, SpriteData, parse_tail_resources_full};

    use super::{
        MapPreviewItem, SoundPreviewEntry, SpritePreviewItem, bank_tile_has_pixels,
        build_map_preview_items, choose_map_auto_scale, collect_live_watch_snapshot,
        detect_changed_sound_entries, load_tail_data_and_syntax_warning, map_output_base_name,
        next_numbered_output_path, render_maps_overview_rgba_with_opts,
        render_sprites_overview_rgba, render_waveform_png, resolve_sound_preview_entries,
        resolve_sprite_items, sfx_png_output_base_name, sfx_wav_output_base_name,
        spr_output_base_name, write_rgba_png, write_wav_file,
    };

    const COL_BG: Color = Color::new(0.086, 0.098, 0.129, 1.0);
    const COL_HEADER: Color = Color::new(0.125, 0.145, 0.192, 1.0);
    const COL_FOOTER: Color = Color::new(0.110, 0.125, 0.165, 1.0);
    const COL_PANEL: Color = Color::new(0.118, 0.133, 0.176, 1.0);
    const COL_BORDER: Color = Color::new(0.255, 0.290, 0.376, 1.0);
    const COL_TEXT: Color = Color::new(0.920, 0.945, 0.985, 1.0);
    const COL_SUBTEXT: Color = Color::new(0.620, 0.675, 0.775, 1.0);
    const COL_ACCENT: Color = Color::new(0.161, 0.678, 1.000, 1.0);
    const COL_YELLOW: Color = Color::new(1.000, 0.925, 0.220, 1.0);
    const COL_GREEN: Color = Color::new(0.000, 0.894, 0.340, 1.0);
    const COL_ERR_BG: Color = Color::new(0.420, 0.090, 0.160, 0.96);
    const COL_ERR_BORDER: Color = Color::new(1.000, 0.300, 0.450, 1.0);
    const COL_WARN_BG: Color = Color::new(0.380, 0.250, 0.060, 0.96);
    const COL_WARN_BORDER: Color = Color::new(1.000, 0.750, 0.200, 1.0);

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum PreviewMode {
        Spr,
        Sfx,
        Map,
    }

    impl PreviewMode {
        pub fn index(self) -> usize {
            match self {
                Self::Spr => 0,
                Self::Sfx => 1,
                Self::Map => 2,
            }
        }

        pub fn next(self) -> Self {
            match self {
                Self::Spr => Self::Sfx,
                Self::Sfx => Self::Map,
                Self::Map => Self::Spr,
            }
        }

        pub fn prev(self) -> Self {
            match self {
                Self::Spr => Self::Map,
                Self::Sfx => Self::Spr,
                Self::Map => Self::Sfx,
            }
        }
    }

    pub struct PreviewTabInfo {
        pub mode: PreviewMode,
        pub label: &'static str,
        pub count: usize,
        pub dirty: bool,
    }

    pub struct UiCtx {
        pub font: BitmapFont,
        pub emoji: RefCell<EmojiAtlas>,
        pub toast: Option<(String, Color, u32)>,
    }

    impl UiCtx {
        pub fn new() -> Self {
            macroquad::miniquad::window::set_ime_enabled(false);
            Self {
                font: BitmapFont::new(true),
                emoji: RefCell::new(EmojiAtlas::new()),
                toast: None,
            }
        }

        pub fn text(&self, s: &str, x: f32, y: f32, size: u32, col: Color) {
            self.font
                .draw_text_crisp_ex(s, x.floor(), y.floor(), col, &self.emoji, size);
        }

        pub fn text_w(&self, s: &str, size: u32) -> f32 {
            self.font.measure_text_width(s, size) as f32
        }

        pub fn show_toast(&mut self, msg: String, col: Color, frames: u32) {
            self.toast = Some((msg, col, frames));
        }

        pub fn tick_and_draw_chrome(
            &mut self,
            active_mode: PreviewMode,
            tabs: &[PreviewTabInfo],
            title_info: &str,
            error_banner: Option<&str>,
            is_hard_error: bool,
            footer_help: &str,
            run_enabled: bool,
        ) -> (f32, f32, Option<PreviewMode>, bool) {
            let sw = screen_width();
            let sh = screen_height();
            let header_h = 30.0f32;
            let footer_h = 24.0f32;

            // Top Header
            draw_rectangle(0.0, 0.0, sw, header_h, COL_HEADER);
            draw_line(0.0, header_h, sw, header_h, 1.0, COL_BORDER);

            let (mx, my) = mouse_position();
            let clicked = is_mouse_button_pressed(MouseButton::Left);
            let mut clicked_mode: Option<PreviewMode> = None;
            let mut run_clicked = false;

            let mut tx = 8.0f32;
            for tab in tabs {
                let lbl = if tab.dirty {
                    format!("{} ({})*", tab.label, tab.count)
                } else {
                    format!("{} ({})", tab.label, tab.count)
                };
                let tab_w = self.text_w(&lbl, 8) + 12.0;
                let hovered = mx >= tx && mx <= tx + tab_w && my >= 6.0 && my <= 24.0;
                if hovered && clicked {
                    clicked_mode = Some(tab.mode);
                }

                let is_active = tab.mode == active_mode;
                if is_active {
                    draw_rectangle(tx, 6.0, tab_w, 18.0, COL_ACCENT);
                    self.text(
                        &lbl,
                        tx + 6.0,
                        11.0,
                        8,
                        Color::new(0.05, 0.07, 0.10, 1.0),
                    );
                } else {
                    draw_rectangle(tx, 6.0, tab_w, 18.0, COL_PANEL);
                    draw_rectangle_lines(
                        tx,
                        6.0,
                        tab_w,
                        18.0,
                        1.0,
                        if hovered { COL_ACCENT } else { COL_BORDER },
                    );
                    let text_col = if tab.dirty {
                        COL_GREEN
                    } else if tab.count == 0 {
                        Color::new(0.42, 0.47, 0.56, 1.0)
                    } else {
                        COL_TEXT
                    };
                    self.text(&lbl, tx + 6.0, 11.0, 8, text_col);
                }
                tx += tab_w + 4.0;
            }

            let mut right_edge = sw - 10.0;
            if run_enabled {
                let run_lbl = "> RUN";
                let run_w = self.text_w(run_lbl, 8) + 14.0;
                let run_x = (right_edge - run_w).max(tx + 8.0);
                let run_hovered =
                    mx >= run_x && mx <= run_x + run_w && my >= 6.0 && my <= 24.0;
                if run_hovered && clicked {
                    run_clicked = true;
                }
                let bg = if run_hovered {
                    COL_GREEN
                } else {
                    Color::new(0.11, 0.24, 0.17, 1.0)
                };
                let fg = if run_hovered {
                    Color::new(0.05, 0.07, 0.10, 1.0)
                } else {
                    COL_GREEN
                };
                draw_rectangle(run_x, 6.0, run_w, 18.0, bg);
                draw_rectangle_lines(run_x, 6.0, run_w, 18.0, 1.0, COL_GREEN);
                self.text(run_lbl, run_x + 7.0, 11.0, 8, fg);
                right_edge = run_x - 10.0;
            }

            let live_tag = "LIVE HOT-RELOAD";
            let lw = self.text_w(live_tag, 8);
            let live_x = (right_edge - lw).max(tx + 8.0);
            if live_x + lw <= right_edge + 1.0 {
                self.text(live_tag, live_x, 11.0, 8, COL_GREEN);
            }

            let title_x = tx + 6.0;
            let avail_title_w = (live_x - title_x - 10.0).max(0.0);
            if avail_title_w >= 18.0 {
                let max_title_chars = (avail_title_w / 6.0).floor() as usize;
                let clipped_title = truncate_chars(title_info, max_title_chars);
                self.text(&clipped_title, title_x, 11.0, 8, COL_TEXT);
            }

            let mut content_top = header_h + 1.0;

            // Error / Syntax Warning Banner (keeps previous valid state underneath)
            if let Some(msg) = error_banner {
                let banner_h = 26.0;
                let (bg, border) = if is_hard_error {
                    (COL_ERR_BG, COL_ERR_BORDER)
                } else {
                    (COL_WARN_BG, COL_WARN_BORDER)
                };
                draw_rectangle(0.0, content_top, sw, banner_h, bg);
                draw_line(
                    0.0,
                    content_top + banner_h,
                    sw,
                    content_top + banner_h,
                    1.0,
                    border,
                );
                let max_chars = ((sw - 24.0) / 6.0).max(20.0) as usize;
                let clipped = truncate_chars(msg, max_chars);
                self.text(&clipped, 10.0, content_top + 9.0, 8, COL_TEXT);
                content_top += banner_h + 1.0;
            }

            // Bottom Footer
            let footer_y = sh - footer_h;
            draw_rectangle(0.0, footer_y, sw, footer_h, COL_FOOTER);
            draw_line(0.0, footer_y, sw, footer_y, 1.0, COL_BORDER);
            let max_footer_chars = ((sw - 20.0) / 6.0).max(20.0) as usize;
            let clipped_help = truncate_chars(footer_help, max_footer_chars);
            self.text(&clipped_help, 10.0, footer_y + 8.0, 8, COL_SUBTEXT);

            // Toast notification (top-right)
            if let Some((msg, col, rem)) = self.toast.clone() {
                let tw = self.text_w(&msg, 8) + 20.0;
                let tx = (sw - tw - 12.0).max(12.0);
                let ty = content_top + 8.0;
                draw_rectangle(tx, ty, tw, 22.0, Color::new(0.08, 0.10, 0.14, 0.95));
                draw_rectangle_lines(tx, ty, tw, 22.0, 1.0, col);
                self.text(&msg, tx + 10.0, ty + 7.0, 8, col);
                if rem <= 1 {
                    self.toast = None;
                } else if let Some(ref mut t) = self.toast {
                    t.2 -= 1;
                }
            }

            (content_top, footer_y, clicked_mode, run_clicked)
        }
    }

    fn truncate_chars(s: &str, max_chars: usize) -> String {
        let count = s.chars().count();
        if count <= max_chars {
            s.to_string()
        } else if max_chars > 3 {
            let head: String = s.chars().take(max_chars - 3).collect();
            format!("{}...", head)
        } else {
            s.chars().take(max_chars).collect()
        }
    }

    fn rgba_to_nearest_texture(rgba: &[u8], w: u16, h: u16) -> Texture2D {
        let img = MqImage {
            bytes: rgba.to_vec(),
            width: w,
            height: h,
        };
        let tex = Texture2D::from_image(&img);
        tex.set_filter(FilterMode::Nearest);
        tex
    }

    fn is_manual_reload_pressed() -> bool {
        let ctrl = is_key_down(KeyCode::LeftControl)
            || is_key_down(KeyCode::RightControl)
            || is_key_down(KeyCode::LeftSuper)
            || is_key_down(KeyCode::RightSuper);
        is_key_pressed(KeyCode::F5) || (ctrl && is_key_pressed(KeyCode::R))
    }

    fn is_save_png_pressed() -> bool {
        let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        is_key_pressed(KeyCode::F12) || (!ctrl && is_key_pressed(KeyCode::S))
    }

    fn draw_sprite_bg_rect(x: f32, y: f32, w: f32, h: f32, bg_mode: u8, cell_px: f32) {
        match bg_mode {
            1 => {
                draw_rectangle(x, y, w, h, Color::new(0.0, 0.0, 0.0, 1.0));
            }
            2 => {
                draw_rectangle(x, y, w, h, Color::new(1.0, 1.0, 1.0, 1.0));
            }
            _ => {
                let step = cell_px.clamp(6.0, 24.0);
                let col_a = Color::new(0.227, 0.247, 0.294, 1.0);
                let col_b = Color::new(0.173, 0.188, 0.227, 1.0);
                draw_rectangle(x, y, w, h, col_a);
                let cols = (w / step).ceil() as i32;
                let rows = (h / step).ceil() as i32;
                for ry in 0..rows {
                    for rx in 0..cols {
                        if (rx + ry) % 2 != 0 {
                            let cx = x + rx as f32 * step;
                            let cy = y + ry as f32 * step;
                            let cw = (x + w - cx).min(step);
                            let ch = (y + h - cy).min(step);
                            if cw > 0.0 && ch > 0.0 {
                                draw_rectangle(cx, cy, cw, ch, col_b);
                            }
                        }
                    }
                }
            }
        }
    }

    // ==========================================
    // ① `uk preview spr` ライブウィンドウ
    // ==========================================
    // ① SPR 状態・更新・描画
    // ==========================================

    struct GpuSpriteItem {
        raw: SpritePreviewItem,
        frame_textures: Vec<Texture2D>,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum SprViewMode {
        Grid,
        Focus,
    }

    fn compute_spr_signature(items: &[GpuSpriteItem]) -> u64 {
        let mut h: u64 = 1469598103934665603;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(1099511628211);
        };
        mix(items.len() as u64);
        for item in items {
            for b in item.raw.label.bytes() {
                mix(b as u64);
            }
            for b in item.raw.meta.bytes() {
                mix(b as u64);
            }
            mix(item.raw.frames.len() as u64);
            for (fid, sp) in &item.raw.frames {
                mix(*fid as u64);
                mix(sp.width as u64);
                mix(sp.height as u64);
                for &byte in &sp.rgba {
                    mix(byte as u64);
                }
            }
        }
        h
    }

    struct SprPreviewState {
        script_path: Option<PathBuf>,
        cli_target: Option<String>,
        items: Vec<GpuSpriteItem>,
        custom_pal_count: usize,
        error_banner: Option<String>,
        is_hard_error: bool,
        view_mode: SprViewMode,
        selected_idx: usize,
        selected_label: Option<String>,
        frame_idx: usize,
        playing: bool,
        anim_fps: u32,
        anim_accum: f32,
        bg_mode: u8,
        show_pixel_grid: bool,
        zoom_scale: usize,
        zoom_user_adjusted: bool,
        grid_scroll_y: f32,
        signature: u64,
    }

    impl SprPreviewState {
        fn new(
            script_path: Option<PathBuf>,
            cli_target: Option<String>,
            initial_scale: Option<usize>,
        ) -> Self {
            let view_mode = if cli_target.is_some() {
                SprViewMode::Focus
            } else {
                SprViewMode::Grid
            };
            Self {
                script_path,
                cli_target,
                items: Vec::new(),
                custom_pal_count: 0,
                error_banner: None,
                is_hard_error: false,
                view_mode,
                selected_idx: 0,
                selected_label: None,
                frame_idx: 0,
                playing: true,
                anim_fps: 8,
                anim_accum: 0.0,
                bg_mode: 0,
                show_pixel_grid: false,
                zoom_scale: initial_scale.unwrap_or(10).clamp(1, 32),
                zoom_user_adjusted: initial_scale.is_some(),
                grid_scroll_y: 0.0,
                signature: 0,
            }
        }

        fn reload_from_tail(
            &mut self,
            tail_res: Result<(&str, Option<&str>), &str>,
            parsed: Option<(
                &HashMap<i32, SpriteData>,
                &HashMap<i32, crate::PaletteRgba>,
                &HashMap<String, Vec<i32>>,
            )>,
            is_hot: bool,
        ) -> (bool, bool) {
            let Some(ref path) = self.script_path else {
                self.items.clear();
                self.custom_pal_count = 0;
                self.error_banner = None;
                self.is_hard_error = false;
                return (true, false);
            };

            match tail_res {
                Ok((_, syntax_warn)) => {
                    let Some((sprites, palettes, name_table)) = parsed else {
                        return (false, false);
                    };

                    if self.cli_target.is_none() && sprites.is_empty() {
                        let changed = is_hot && !self.items.is_empty();
                        self.items.clear();
                        self.custom_pal_count = palettes.keys().filter(|&&id| id > 0).count();
                        self.error_banner = syntax_warn.map(|s| s.to_string());
                        self.is_hard_error = false;
                        self.signature = 0;
                        return (true, changed);
                    }

                    match resolve_sprite_items(
                        sprites,
                        name_table,
                        self.cli_target.as_deref(),
                        path,
                    ) {
                        Ok(resolved) => {
                            let mut gpu_items = Vec::with_capacity(resolved.len());
                            for item in resolved {
                                let mut texs = Vec::with_capacity(item.frames.len());
                                for (_, sp) in &item.frames {
                                    texs.push(rgba_to_nearest_texture(
                                        &sp.rgba,
                                        sp.width.max(1),
                                        sp.height.max(1),
                                    ));
                                }
                                gpu_items.push(GpuSpriteItem {
                                    raw: item,
                                    frame_textures: texs,
                                });
                            }

                            if let Some(prev_lbl) = self.selected_label.as_deref()
                                && let Some(pos) =
                                    gpu_items.iter().position(|it| it.raw.label == prev_lbl)
                            {
                                self.selected_idx = pos;
                            } else if self.selected_idx >= gpu_items.len() {
                                self.selected_idx = gpu_items.len().saturating_sub(1);
                            }
                            if let Some(cur) = gpu_items.get(self.selected_idx) {
                                self.selected_label = Some(cur.raw.label.clone());
                                if self.frame_idx >= cur.frame_textures.len() {
                                    self.frame_idx = 0;
                                }
                                if !self.zoom_user_adjusted
                                    && self.cli_target.is_some()
                                    && let Some((_, sp)) = cur.raw.frames.first()
                                {
                                    let max_dim = sp.width.max(sp.height).max(1) as usize;
                                    self.zoom_scale = (256 / max_dim).clamp(4, 16);
                                }
                            }

                            let new_sig = compute_spr_signature(&gpu_items);
                            let changed = is_hot && new_sig != self.signature;
                            self.signature = new_sig;
                            self.custom_pal_count = palettes.keys().filter(|&&id| id > 0).count();
                            self.items = gpu_items;
                            self.error_banner = syntax_warn.map(|s| s.to_string());
                            self.is_hard_error = false;
                            (true, changed)
                        }
                        Err(e) => {
                            self.error_banner =
                                Some(format!("{} (showing last valid sprites)", e));
                            self.is_hard_error = true;
                            (false, false)
                        }
                    }
                }
                Err(e) => {
                    self.error_banner = Some(format!("{} (showing last valid sprites)", e));
                    self.is_hard_error = true;
                    (false, false)
                }
            }
        }

        fn title_info(&self) -> String {
            let src = self
                .script_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "(none)".to_string());
            let bg_name = match self.bg_mode {
                1 => "Black",
                2 => "White",
                _ => "Checker",
            };
            format!(
                "{}  |  {} sprite(s)  |  FPS:{} ({})  |  BG:{}",
                src,
                self.items.len(),
                self.anim_fps,
                if self.playing { "PLAY" } else { "PAUSE" },
                bg_name
            )
        }

        fn footer_help(&self) -> &'static str {
            match self.view_mode {
                SprViewMode::Focus => {
                    if self.cli_target.is_none() {
                        "Space:Play/Pause  Left/Right:Step  Up/Down:FPS  Wheel:Zoom  B:BG  G:Grid  S/F12:Save PNG  Esc:All  Ctrl+Tab:Mode"
                    } else {
                        "Space:Play/Pause  Left/Right:Step  Up/Down:FPS  Wheel:Zoom  B:BG  G:Grid  S/F12:Save PNG  F5:Reload  Ctrl+Tab:Mode"
                    }
                }
                SprViewMode::Grid => {
                    "Click/Enter:Focus  Arrows:Select  Wheel:Scroll  Space:Play/Pause  [/]:FPS  B:BG  S/F12:Save PNG  Ctrl+Tab:Mode"
                }
            }
        }

        fn tick(&mut self, dt: f32, ui: &mut UiCtx) {
            if is_key_pressed(KeyCode::B) {
                self.bg_mode = (self.bg_mode + 1) % 3;
            }
            if is_key_pressed(KeyCode::G) {
                self.show_pixel_grid = !self.show_pixel_grid;
            }
            if is_key_pressed(KeyCode::Space) {
                self.playing = !self.playing;
            }

            if self.playing && self.anim_fps > 0 {
                self.anim_accum += dt * self.anim_fps as f32;
                if self.anim_accum >= 1.0 {
                    let steps = self.anim_accum.floor() as usize;
                    self.anim_accum -= steps as f32;
                    if let Some(cur) = self.items.get(self.selected_idx)
                        && !cur.frame_textures.is_empty()
                    {
                        self.frame_idx = (self.frame_idx + steps) % cur.frame_textures.len();
                    }
                }
            }

            if is_save_png_pressed()
                && !self.items.is_empty()
                && let Some(ref script_path) = self.script_path
            {
                let (export_items, tgt_opt, scale_used): (
                    Vec<SpritePreviewItem>,
                    Option<String>,
                    usize,
                ) = match self.view_mode {
                    SprViewMode::Focus => {
                        if let Some(cur) = self.items.get(self.selected_idx) {
                            let clean_lbl = cur
                                .raw
                                .label
                                .split_whitespace()
                                .next()
                                .unwrap_or(&cur.raw.label)
                                .to_string();
                            (
                                vec![SpritePreviewItem {
                                    label: cur.raw.label.clone(),
                                    meta: cur.raw.meta.clone(),
                                    sort_id: cur.raw.sort_id,
                                    frames: cur.raw.frames.clone(),
                                }],
                                Some(clean_lbl),
                                self.zoom_scale.clamp(4, 16),
                            )
                        } else {
                            (Vec::new(), None, 8)
                        }
                    }
                    SprViewMode::Grid => (
                        self.items
                            .iter()
                            .map(|g| SpritePreviewItem {
                                label: g.raw.label.clone(),
                                meta: g.raw.meta.clone(),
                                sort_id: g.raw.sort_id,
                                frames: g.raw.frames.clone(),
                            })
                            .collect(),
                        None,
                        4,
                    ),
                };

                if !export_items.is_empty() {
                    let total_f: usize = export_items.iter().map(|i| i.frames.len()).sum();
                    let header_title = format!(
                        "{} | {} sprite(s), {} frame(s), {} custom pal | {}x",
                        script_path.display(),
                        export_items.len(),
                        total_f,
                        self.custom_pal_count,
                        scale_used
                    );
                    let (rgba, w, h) =
                        render_sprites_overview_rgba(&export_items, &header_title, scale_used);
                    let base = spr_output_base_name(script_path, tgt_opt.as_deref());
                    let out_path =
                        next_numbered_output_path(Path::new("screenshots"), &base, "png");
                    match write_rgba_png(&out_path, &rgba, w, h) {
                        Ok(()) => {
                            println!("[uk spr] Saved {}", out_path.display());
                            ui.show_toast(
                                format!("SAVED PNG: {}", out_path.display()),
                                COL_YELLOW,
                                150,
                            );
                        }
                        Err(e) => {
                            ui.show_toast(format!("SAVE ERROR: {}", e), COL_ERR_BORDER, 180);
                        }
                    }
                }
            }

            if self.items.is_empty() {
                return;
            }

            match self.view_mode {
                SprViewMode::Focus => {
                    if self.cli_target.is_none() && is_key_pressed(KeyCode::Escape) {
                        self.view_mode = SprViewMode::Grid;
                        return;
                    }
                    if is_key_pressed(KeyCode::Up) {
                        self.anim_fps = (self.anim_fps + 2).min(30);
                    }
                    if is_key_pressed(KeyCode::Down) {
                        self.anim_fps = self.anim_fps.saturating_sub(2).max(2);
                    }
                    let (_, wheel_y) = mouse_wheel();
                    if wheel_y > 0.0 || is_key_pressed(KeyCode::Equal) {
                        self.zoom_scale = (self.zoom_scale + 1).min(32);
                        self.zoom_user_adjusted = true;
                    } else if wheel_y < 0.0 || is_key_pressed(KeyCode::Minus) {
                        self.zoom_scale = self.zoom_scale.saturating_sub(1).max(1);
                        self.zoom_user_adjusted = true;
                    }
                    if let Some(cur) = self.items.get(self.selected_idx) {
                        let n_frames = cur.frame_textures.len().max(1);
                        if is_key_pressed(KeyCode::Left) {
                            self.playing = false;
                            self.frame_idx = (self.frame_idx + n_frames - 1) % n_frames;
                        }
                        if is_key_pressed(KeyCode::Right) {
                            self.playing = false;
                            self.frame_idx = (self.frame_idx + 1) % n_frames;
                        }
                    }
                }
                SprViewMode::Grid => {
                    if is_key_pressed(KeyCode::LeftBracket) {
                        self.anim_fps = self.anim_fps.saturating_sub(2).max(2);
                    }
                    if is_key_pressed(KeyCode::RightBracket) {
                        self.anim_fps = (self.anim_fps + 2).min(30);
                    }
                    if is_key_pressed(KeyCode::Enter) {
                        self.frame_idx = 0;
                        if !self.zoom_user_adjusted
                            && let Some(cur) = self.items.get(self.selected_idx)
                            && let Some((_, sp)) = cur.raw.frames.first()
                        {
                            let max_dim = sp.width.max(sp.height).max(1) as usize;
                            self.zoom_scale = (256 / max_dim).clamp(4, 16);
                        }
                        self.view_mode = SprViewMode::Focus;
                    }
                }
            }
        }

        fn draw(&mut self, content_top: f32, content_bottom: f32, now: f64, ui: &UiCtx) {
            let sw = screen_width();
            let area_h = (content_bottom - content_top).max(40.0);

            if self.items.is_empty() {
                let msg = match &self.script_path {
                    Some(p) => format!("No @SPRITE definitions found in `{}`", p.display()),
                    None => "No @SPRITE definitions found (no script file)".to_string(),
                };
                ui.text(&msg, 24.0, content_top + 28.0, 16, COL_SUBTEXT);
                return;
            }

            match self.view_mode {
                SprViewMode::Focus => {
                    if let Some(cur) = self.items.get(self.selected_idx) {
                        let n_frames = cur.frame_textures.len().max(1);
                        let f_idx = self.frame_idx.min(n_frames - 1);
                        let (frame_id, ref sp) = cur.raw.frames[f_idx];
                        let tex = &cur.frame_textures[f_idx];

                        let strip_h = 96.0f32;
                        let main_h = (area_h - strip_h).max(80.0);

                        let info_line = format!(
                            "{}   [{}]   frame {}/{} (#{})   zoom:{}x   grid:{}",
                            cur.raw.label,
                            cur.raw.meta,
                            f_idx + 1,
                            n_frames,
                            frame_id,
                            self.zoom_scale,
                            if self.show_pixel_grid { "ON" } else { "OFF" }
                        );
                        ui.text(&info_line, 16.0, content_top + 10.0, 8, COL_YELLOW);

                        let draw_w = sp.width as f32 * self.zoom_scale as f32;
                        let draw_h = sp.height as f32 * self.zoom_scale as f32;
                        let cx = ((sw - draw_w) * 0.5).floor();
                        let cy = (content_top + 26.0 + (main_h - 26.0 - draw_h) * 0.5)
                            .max(content_top + 26.0)
                            .floor();

                        draw_sprite_bg_rect(
                            cx,
                            cy,
                            draw_w,
                            draw_h,
                            self.bg_mode,
                            (self.zoom_scale as f32).max(8.0),
                        );
                        draw_texture_ex(
                            tex,
                            cx,
                            cy,
                            Color::new(1.0, 1.0, 1.0, 1.0),
                            DrawTextureParams {
                                dest_size: Some(vec2(draw_w, draw_h)),
                                ..Default::default()
                            },
                        );

                        if self.show_pixel_grid && self.zoom_scale >= 4 {
                            let grid_col = if self.bg_mode == 2 {
                                Color::new(0.0, 0.0, 0.0, 0.28)
                            } else {
                                Color::new(1.0, 1.0, 1.0, 0.22)
                            };
                            for gx in 1..sp.width as usize {
                                let lx = cx + (gx * self.zoom_scale) as f32;
                                draw_line(lx, cy, lx, cy + draw_h, 1.0, grid_col);
                            }
                            for gy in 1..sp.height as usize {
                                let ly = cy + (gy * self.zoom_scale) as f32;
                                draw_line(cx, ly, cx + draw_w, ly, 1.0, grid_col);
                            }
                        }
                        draw_rectangle_lines(
                            cx - 1.0,
                            cy - 1.0,
                            draw_w + 2.0,
                            draw_h + 2.0,
                            1.0,
                            COL_ACCENT,
                        );

                        // Bottom frame strip
                        let strip_y = content_bottom - strip_h;
                        draw_rectangle(0.0, strip_y, sw, strip_h, COL_PANEL);
                        draw_line(0.0, strip_y, sw, strip_y, 1.0, COL_BORDER);
                        ui.text(
                            &format!("FRAMES ({}):", n_frames),
                            14.0,
                            strip_y + 8.0,
                            8,
                            COL_SUBTEXT,
                        );

                        let thumb_max_h = 48.0f32;
                        let gap = 14.0f32;
                        let mut total_strip_w = 0.0f32;
                        let mut thumb_scales = Vec::with_capacity(n_frames);
                        for (_, fsp) in &cur.raw.frames {
                            let sc = ((thumb_max_h / fsp.height.max(1) as f32).floor() as usize)
                                .clamp(1, 6);
                            let tw = (fsp.width as usize * sc).max(24) as f32 + 12.0;
                            thumb_scales.push((sc, tw));
                            total_strip_w += tw + gap;
                        }
                        total_strip_w = (total_strip_w - gap).max(0.0);

                        let (mx, my) = mouse_position();
                        let clicked = is_mouse_button_pressed(MouseButton::Left);
                        let mut tx = ((sw - total_strip_w) * 0.5).max(16.0).floor();
                        let ty = strip_y + 22.0;

                        for (idx, ((fid, fsp), ftex)) in
                            cur.raw.frames.iter().zip(cur.frame_textures.iter()).enumerate()
                        {
                            let (sc, box_w) = thumb_scales[idx];
                            let box_h = thumb_max_h + 20.0;
                            let fw = (fsp.width as usize * sc) as f32;
                            let fh = (fsp.height as usize * sc) as f32;

                            let hovered =
                                mx >= tx && mx <= tx + box_w && my >= ty && my <= ty + box_h;
                            if hovered && clicked {
                                self.playing = false;
                                self.frame_idx = idx;
                            }

                            draw_rectangle(
                                tx,
                                ty,
                                box_w,
                                box_h,
                                Color::new(0.09, 0.10, 0.14, 1.0),
                            );
                            let sx = (tx + (box_w - fw) * 0.5).floor();
                            let sy = (ty + 4.0 + (thumb_max_h - fh) * 0.5).floor();
                            draw_sprite_bg_rect(sx, sy, fw, fh, self.bg_mode, 6.0);
                            draw_texture_ex(
                                ftex,
                                sx,
                                sy,
                                Color::new(1.0, 1.0, 1.0, 1.0),
                                DrawTextureParams {
                                    dest_size: Some(vec2(fw, fh)),
                                    ..Default::default()
                                },
                            );

                            let lbl = format!("f{} #{}", idx, fid);
                            let lw = ui.text_w(&lbl, 8);
                            ui.text(
                                &lbl,
                                tx + ((box_w - lw) * 0.5).max(2.0),
                                ty + box_h - 11.0,
                                8,
                                if idx == f_idx { COL_YELLOW } else { COL_SUBTEXT },
                            );

                            if idx == f_idx {
                                draw_rectangle_lines(tx, ty, box_w, box_h, 2.0, COL_YELLOW);
                            } else {
                                draw_rectangle_lines(
                                    tx,
                                    ty,
                                    box_w,
                                    box_h,
                                    1.0,
                                    if hovered { COL_ACCENT } else { COL_BORDER },
                                );
                            }

                            tx += box_w + gap;
                        }
                    }
                }
                SprViewMode::Grid => {
                    let pad = 14.0f32;
                    let card_w = 136.0f32;
                    let card_h = 116.0f32;
                    let cols = (((sw - pad) / (card_w + pad)).floor() as usize).max(1);
                    let rows = (self.items.len() + cols - 1) / cols;
                    let total_grid_h = pad + rows as f32 * (card_h + pad);
                    let max_scroll = (total_grid_h - area_h).max(0.0);

                    let (_, wheel_y) = mouse_wheel();
                    if wheel_y != 0.0 {
                        self.grid_scroll_y =
                            (self.grid_scroll_y - wheel_y * 42.0).clamp(0.0, max_scroll);
                    }

                    let mut nav_changed = false;
                    if is_key_pressed(KeyCode::Right) && self.selected_idx + 1 < self.items.len() {
                        self.selected_idx += 1;
                        nav_changed = true;
                    }
                    if is_key_pressed(KeyCode::Left) && self.selected_idx > 0 {
                        self.selected_idx -= 1;
                        nav_changed = true;
                    }
                    if is_key_pressed(KeyCode::Down) && self.selected_idx + cols < self.items.len()
                    {
                        self.selected_idx += cols;
                        nav_changed = true;
                    }
                    if is_key_pressed(KeyCode::Up) && self.selected_idx >= cols {
                        self.selected_idx -= cols;
                        nav_changed = true;
                    }
                    if nav_changed {
                        self.selected_label =
                            self.items.get(self.selected_idx).map(|i| i.raw.label.clone());
                        let sel_row = self.selected_idx / cols;
                        let row_top = pad + sel_row as f32 * (card_h + pad);
                        let row_bot = row_top + card_h + pad;
                        if row_top < self.grid_scroll_y {
                            self.grid_scroll_y = row_top;
                        } else if row_bot > self.grid_scroll_y + area_h {
                            self.grid_scroll_y = (row_bot - area_h).clamp(0.0, max_scroll);
                        }
                    }

                    let global_anim_step = if self.playing && self.anim_fps > 0 {
                        (now * self.anim_fps as f64).floor() as usize
                    } else {
                        0
                    };

                    let (mx, my) = mouse_position();
                    let clicked = is_mouse_button_pressed(MouseButton::Left);

                    for (idx, item) in self.items.iter().enumerate() {
                        let col = idx % cols;
                        let row = idx / cols;
                        let cx = pad + col as f32 * (card_w + pad);
                        let cy =
                            content_top + pad + row as f32 * (card_h + pad) - self.grid_scroll_y;
                        if cy + card_h < content_top || cy > content_bottom {
                            continue;
                        }

                        let in_bounds = mx >= cx
                            && mx <= cx + card_w
                            && my >= cy.max(content_top)
                            && my <= (cy + card_h).min(content_bottom);

                        if in_bounds && clicked {
                            self.selected_idx = idx;
                            self.selected_label = Some(item.raw.label.clone());
                            self.frame_idx = 0;
                            if !self.zoom_user_adjusted
                                && let Some((_, sp)) = item.raw.frames.first()
                            {
                                let max_dim = sp.width.max(sp.height).max(1) as usize;
                                self.zoom_scale = (256 / max_dim).clamp(4, 16);
                            }
                            self.view_mode = SprViewMode::Focus;
                            break;
                        }

                        draw_rectangle(cx, cy, card_w, card_h, COL_PANEL);
                        let is_sel = idx == self.selected_idx;
                        draw_rectangle_lines(
                            cx,
                            cy,
                            card_w,
                            card_h,
                            if is_sel { 2.0 } else { 1.0 },
                            if is_sel {
                                COL_YELLOW
                            } else if in_bounds {
                                COL_ACCENT
                            } else {
                                COL_BORDER
                            },
                        );

                        let lbl = truncate_chars(&item.raw.label, 20);
                        ui.text(&lbl, cx + 6.0, cy + 6.0, 8, COL_YELLOW);
                        ui.text(&item.raw.meta, cx + 6.0, cy + 16.0, 8, COL_SUBTEXT);

                        if !item.frame_textures.is_empty() {
                            let fi = global_anim_step % item.frame_textures.len();
                            let (_, ref sp) = item.raw.frames[fi];
                            let tex = &item.frame_textures[fi];
                            let preview_box_h = 76.0f32;
                            let preview_box_w = card_w - 16.0;
                            let sc = (preview_box_w / sp.width.max(1) as f32)
                                .min(preview_box_h / sp.height.max(1) as f32)
                                .floor()
                                .clamp(1.0, 6.0);
                            let dw = sp.width as f32 * sc;
                            let dh = sp.height as f32 * sc;
                            let sx = (cx + (card_w - dw) * 0.5).floor();
                            let sy = (cy + 28.0 + (preview_box_h - dh) * 0.5).floor();

                            draw_sprite_bg_rect(sx, sy, dw, dh, self.bg_mode, 6.0);
                            draw_texture_ex(
                                tex,
                                sx,
                                sy,
                                Color::new(1.0, 1.0, 1.0, 1.0),
                                DrawTextureParams {
                                    dest_size: Some(vec2(dw, dh)),
                                    ..Default::default()
                                },
                            );
                            draw_rectangle_lines(
                                sx - 1.0,
                                sy - 1.0,
                                dw + 2.0,
                                dh + 2.0,
                                1.0,
                                COL_BORDER,
                            );
                        }
                    }
                }
            }
        }
    }

    // ==========================================
    // ② SFX 状態・更新・描画
    // ==========================================

    struct GpuSoundItem {
        entry: SoundPreviewEntry,
        wave_tex: Texture2D,
        wave_w: usize,
        wave_h: usize,
    }

    fn build_gpu_sound_items(entries: Vec<SoundPreviewEntry>) -> Vec<GpuSoundItem> {
        entries
            .into_iter()
            .map(|entry| {
                let (rgba, w, h) = render_waveform_png(
                    &entry.label,
                    &entry.kind,
                    &entry.pcm,
                    &entry.stats,
                    if entry.is_music {
                        Some(entry.spec.as_str())
                    } else {
                        None
                    },
                );
                let wave_tex = rgba_to_nearest_texture(&rgba, w as u16, h as u16);
                GpuSoundItem {
                    entry,
                    wave_tex,
                    wave_w: w,
                    wave_h: h,
                }
            })
            .collect()
    }

    async fn start_entry_playback(
        entry: &SoundPreviewEntry,
        looped: bool,
        active_sound: &mut Option<Sound>,
        active_id_key: &mut Option<String>,
        active_started_at: &mut f64,
        active_duration: &mut f32,
        active_looped: &mut bool,
        is_playing_flag: &mut bool,
    ) {
        if let Some(prev) = active_sound.take() {
            stop_sound(&prev);
        }
        if entry.wav_bytes.is_empty() {
            *is_playing_flag = false;
            return;
        }
        if let Ok(snd) = load_sound_from_bytes(&entry.wav_bytes).await {
            play_sound(
                &snd,
                PlaySoundParams {
                    looped,
                    volume: 1.0,
                },
            );
            *active_sound = Some(snd);
            *active_id_key = Some(entry.id_key.clone());
            *active_started_at = get_time();
            *active_duration = entry.stats.duration_sec.max(0.01);
            *active_looped = looped;
            *is_playing_flag = true;
        }
    }

    struct SfxPreviewState {
        script_path: Option<PathBuf>,
        watch_path: Option<PathBuf>,
        cli_target: Option<String>,
        items: Vec<GpuSoundItem>,
        changed_badges: HashSet<String>,
        error_banner: Option<String>,
        is_hard_error: bool,
        selected_idx: usize,
        selected_key: Option<String>,
        list_scroll_y: f32,
        active_sound: Option<Sound>,
        active_id_key: Option<String>,
        active_started_at: f64,
        active_duration: f32,
        active_looped: bool,
        is_playing_flag: bool,
        sfx_loop_enabled: bool,
    }

    impl SfxPreviewState {
        fn new(
            script_path: Option<PathBuf>,
            watch_path: Option<PathBuf>,
            cli_target: Option<String>,
        ) -> Self {
            Self {
                script_path,
                watch_path,
                cli_target,
                items: Vec::new(),
                changed_badges: HashSet::new(),
                error_banner: None,
                is_hard_error: false,
                selected_idx: 0,
                selected_key: None,
                list_scroll_y: 0.0,
                active_sound: None,
                active_id_key: None,
                active_started_at: 0.0,
                active_duration: 0.0,
                active_looped: false,
                is_playing_flag: false,
                sfx_loop_enabled: false,
            }
        }

        fn stop_playback(&mut self) {
            if let Some(prev) = self.active_sound.take() {
                stop_sound(&prev);
            }
            self.is_playing_flag = false;
        }

        async fn reload(
            &mut self,
            tail_res: Option<Result<(&str, Option<&str>), &str>>,
            is_hot: bool,
            is_active_tab: bool,
            ui: &mut UiCtx,
        ) -> (bool, bool) {
            if self.cli_target.is_none() {
                match tail_res {
                    None => {
                        self.items.clear();
                        self.changed_badges.clear();
                        self.error_banner = None;
                        self.is_hard_error = false;
                        return (true, false);
                    }
                    Some(Err(e)) => {
                        self.error_banner =
                            Some(format!("{} (keeping last valid sound definitions)", e));
                        self.is_hard_error = true;
                        return (false, false);
                    }
                    Some(Ok((tail, syntax_warn))) => {
                        let (sfx_map, music_map) = crate::sound::parse_tail_sounds(tail);
                        if sfx_map.is_empty() && music_map.is_empty() {
                            let changed = is_hot && !self.items.is_empty();
                            self.items.clear();
                            self.changed_badges.clear();
                            self.error_banner = syntax_warn.map(|s| s.to_string());
                            self.is_hard_error = false;
                            return (true, changed);
                        }
                    }
                }
            }

            let prev_entries: Vec<SoundPreviewEntry> =
                self.items.iter().map(|i| i.entry.clone()).collect();
            let eff_path = self.script_path.as_deref().or(self.watch_path.as_deref());
            let resolve_path = if self.cli_target.is_some() {
                self.script_path.as_deref()
            } else {
                eff_path
            };

            match resolve_sound_preview_entries(resolve_path, self.cli_target.as_deref()) {
                Ok((new_entries, warn)) => {
                    let (changed_set, auto_play_idx) = if is_hot {
                        detect_changed_sound_entries(&prev_entries, &new_entries)
                    } else {
                        (HashSet::new(), None)
                    };
                    let any_changed = is_hot
                        && (!changed_set.is_empty() || prev_entries.len() != new_entries.len());

                    self.items = build_gpu_sound_items(new_entries);
                    self.error_banner = warn;
                    self.is_hard_error = false;
                    self.changed_badges = changed_set;

                    if !is_hot {
                        if let Some(first) = self.items.first() {
                            self.selected_key = Some(first.entry.id_key.clone());
                            if self.cli_target.is_some() && is_active_tab {
                                let looped = first.entry.is_music || self.sfx_loop_enabled;
                                start_entry_playback(
                                    &first.entry,
                                    looped,
                                    &mut self.active_sound,
                                    &mut self.active_id_key,
                                    &mut self.active_started_at,
                                    &mut self.active_duration,
                                    &mut self.active_looped,
                                    &mut self.is_playing_flag,
                                )
                                .await;
                            }
                        }
                    } else if self.cli_target.is_some() {
                        self.selected_idx = 0;
                        if let Some(cur) = self.items.first() {
                            self.selected_key = Some(cur.entry.id_key.clone());
                            if is_active_tab && (prev_entries.is_empty() || auto_play_idx.is_some())
                            {
                                let looped = cur.entry.is_music || self.sfx_loop_enabled;
                                start_entry_playback(
                                    &cur.entry,
                                    looped,
                                    &mut self.active_sound,
                                    &mut self.active_id_key,
                                    &mut self.active_started_at,
                                    &mut self.active_duration,
                                    &mut self.active_looped,
                                    &mut self.is_playing_flag,
                                )
                                .await;
                                ui.show_toast(
                                    format!("RELOADED & PLAYING {}", cur.entry.label),
                                    COL_GREEN,
                                    110,
                                );
                            }
                        }
                    } else if let Some(idx) = auto_play_idx {
                        self.selected_idx = idx.min(self.items.len().saturating_sub(1));
                        if let Some(cur) = self.items.get(self.selected_idx) {
                            self.selected_key = Some(cur.entry.id_key.clone());
                            if is_active_tab {
                                let looped = cur.entry.is_music || self.sfx_loop_enabled;
                                start_entry_playback(
                                    &cur.entry,
                                    looped,
                                    &mut self.active_sound,
                                    &mut self.active_id_key,
                                    &mut self.active_started_at,
                                    &mut self.active_duration,
                                    &mut self.active_looped,
                                    &mut self.is_playing_flag,
                                )
                                .await;
                                ui.show_toast(
                                    format!("AUTO-PLAY CHANGED: {}", cur.entry.label),
                                    COL_GREEN,
                                    120,
                                );
                            }
                        }
                    } else if let Some(ref k) = self.selected_key
                        && let Some(pos) = self.items.iter().position(|i| &i.entry.id_key == k)
                    {
                        self.selected_idx = pos;
                    } else if self.selected_idx >= self.items.len() {
                        self.selected_idx = self.items.len().saturating_sub(1);
                    }

                    (true, any_changed)
                }
                Err(e) => {
                    self.error_banner =
                        Some(format!("{} (keeping last valid sound definitions)", e));
                    self.is_hard_error = true;
                    (false, false)
                }
            }
        }

        fn title_info(&self) -> String {
            let src_disp = self
                .script_path
                .as_deref()
                .or(self.watch_path.as_deref())
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "(inline/preset)".to_string());
            format!(
                "{}  |  {} sound(s)  |  SFX Loop:{}",
                src_disp,
                self.items.len(),
                if self.sfx_loop_enabled { "ON" } else { "OFF" }
            )
        }

        fn footer_help(&self) -> &'static str {
            if self.cli_target.is_none() {
                "Up/Down/Click:Select & Play  Space:Play/Stop  L:Loop  W:Save WAV  S/F12:Save PNG  Ctrl+Tab:Mode"
            } else {
                "Space/Click:Play/Stop  L:Loop  W:Save WAV  S/F12:Save PNG  F5:Reload  Ctrl+Tab:Mode"
            }
        }

        fn tick_playback_finish(&mut self, now: f64) {
            if self.is_playing_flag
                && !self.active_looped
                && (now - self.active_started_at) as f32 > self.active_duration
            {
                self.is_playing_flag = false;
            }
        }

        async fn tick(&mut self, ui: &mut UiCtx) {
            if is_key_pressed(KeyCode::L) {
                self.sfx_loop_enabled = !self.sfx_loop_enabled;
                if let Some(cur) = self.items.get(self.selected_idx) {
                    let looped = if cur.entry.is_music {
                        !self.active_looped
                    } else {
                        self.sfx_loop_enabled
                    };
                    if self.is_playing_flag {
                        start_entry_playback(
                            &cur.entry,
                            looped,
                            &mut self.active_sound,
                            &mut self.active_id_key,
                            &mut self.active_started_at,
                            &mut self.active_duration,
                            &mut self.active_looped,
                            &mut self.is_playing_flag,
                        )
                        .await;
                    }
                }
            }

            if is_key_pressed(KeyCode::Space)
                && let Some(cur) = self.items.get(self.selected_idx)
            {
                if self.is_playing_flag
                    && self.active_looped
                    && self.active_id_key.as_deref() == Some(cur.entry.id_key.as_str())
                {
                    self.stop_playback();
                } else {
                    let looped = cur.entry.is_music || self.sfx_loop_enabled;
                    start_entry_playback(
                        &cur.entry,
                        looped,
                        &mut self.active_sound,
                        &mut self.active_id_key,
                        &mut self.active_started_at,
                        &mut self.active_duration,
                        &mut self.active_looped,
                        &mut self.is_playing_flag,
                    )
                    .await;
                }
            }

            if is_save_png_pressed()
                && let Some(cur) = self.items.get(self.selected_idx)
            {
                let e = &cur.entry;
                let (rgba, w, h) = render_waveform_png(
                    &e.label,
                    &e.kind,
                    &e.pcm,
                    &e.stats,
                    if e.is_music {
                        Some(e.spec.as_str())
                    } else {
                        None
                    },
                );
                let eff_path = self.script_path.as_deref().or(self.watch_path.as_deref());
                let base = sfx_png_output_base_name(eff_path, Some(&e.label), e.is_inline);
                let out_path = next_numbered_output_path(Path::new("screenshots"), &base, "png");
                match write_rgba_png(&out_path, &rgba, w, h) {
                    Ok(()) => {
                        println!("[uk sfx] Saved PNG {}", out_path.display());
                        ui.show_toast(
                            format!("SAVED PNG: {}", out_path.display()),
                            COL_YELLOW,
                            150,
                        );
                    }
                    Err(err) => {
                        ui.show_toast(format!("PNG ERROR: {}", err), COL_ERR_BORDER, 180);
                    }
                }
            }

            if is_key_pressed(KeyCode::W)
                && let Some(cur) = self.items.get(self.selected_idx)
            {
                let e = &cur.entry;
                let eff_path = self.script_path.as_deref().or(self.watch_path.as_deref());
                let base = sfx_wav_output_base_name(eff_path, &e.label, e.is_inline);
                let out_path = next_numbered_output_path(Path::new("screenshots"), &base, "wav");
                match write_wav_file(&out_path, &e.wav_bytes) {
                    Ok(()) => {
                        println!("[uk sfx] Saved WAV {}", out_path.display());
                        ui.show_toast(
                            format!("SAVED WAV: {}", out_path.display()),
                            COL_YELLOW,
                            150,
                        );
                    }
                    Err(err) => {
                        ui.show_toast(format!("WAV ERROR: {}", err), COL_ERR_BORDER, 180);
                    }
                }
            }
        }

        async fn draw(&mut self, content_top: f32, content_bottom: f32, now: f64, ui: &UiCtx) {
            let sw = screen_width();
            let area_h = (content_bottom - content_top).max(60.0);

            if self.items.is_empty() {
                let src_disp = self
                    .script_path
                    .as_deref()
                    .or(self.watch_path.as_deref())
                    .map(|p| format!("`{}`", p.display()))
                    .unwrap_or_else(|| "current script".to_string());
                ui.text(
                    &format!("No @SFX or @MUSIC definitions found in {}", src_disp),
                    24.0,
                    content_top + 28.0,
                    16,
                    COL_SUBTEXT,
                );
                return;
            }

            let (mx, my) = mouse_position();
            let clicked = is_mouse_button_pressed(MouseButton::Left);

            let detail_x = if self.cli_target.is_none() {
                let sidebar_w = 236.0f32.min(sw * 0.34);
                draw_rectangle(0.0, content_top, sidebar_w, area_h, COL_PANEL);
                draw_line(
                    sidebar_w,
                    content_top,
                    sidebar_w,
                    content_bottom,
                    1.0,
                    COL_BORDER,
                );

                let row_h = 28.0f32;
                let total_list_h = self.items.len() as f32 * row_h + 8.0;
                let max_scroll = (total_list_h - area_h).max(0.0);

                if mx <= sidebar_w {
                    let (_, wy) = mouse_wheel();
                    if wy != 0.0 {
                        self.list_scroll_y =
                            (self.list_scroll_y - wy * 28.0).clamp(0.0, max_scroll);
                    }
                }

                if is_key_pressed(KeyCode::Up) && self.selected_idx > 0 {
                    self.selected_idx -= 1;
                    self.selected_key =
                        self.items.get(self.selected_idx).map(|i| i.entry.id_key.clone());
                    let top_y = self.selected_idx as f32 * row_h;
                    if top_y < self.list_scroll_y {
                        self.list_scroll_y = top_y;
                    }
                }
                if is_key_pressed(KeyCode::Down) && self.selected_idx + 1 < self.items.len() {
                    self.selected_idx += 1;
                    self.selected_key =
                        self.items.get(self.selected_idx).map(|i| i.entry.id_key.clone());
                    let bot_y = (self.selected_idx + 1) as f32 * row_h;
                    if bot_y > self.list_scroll_y + area_h {
                        self.list_scroll_y = (bot_y - area_h).clamp(0.0, max_scroll);
                    }
                }

                let mut clicked_play_idx: Option<usize> = None;
                for (idx, item) in self.items.iter().enumerate() {
                    let ry = content_top + 4.0 + idx as f32 * row_h - self.list_scroll_y;
                    if ry + row_h < content_top || ry > content_bottom {
                        continue;
                    }
                    let hovered = mx >= 0.0
                        && mx < sidebar_w
                        && my >= ry.max(content_top)
                        && my <= (ry + row_h).min(content_bottom);
                    if hovered && clicked {
                        self.selected_idx = idx;
                        self.selected_key = Some(item.entry.id_key.clone());
                        clicked_play_idx = Some(idx);
                    }

                    let is_sel = idx == self.selected_idx;
                    let is_playing_this = self.is_playing_flag
                        && self.active_id_key.as_deref() == Some(item.entry.id_key.as_str());
                    if is_sel {
                        draw_rectangle(
                            4.0,
                            ry,
                            sidebar_w - 8.0,
                            row_h - 2.0,
                            Color::new(0.18, 0.24, 0.34, 1.0),
                        );
                        draw_rectangle_lines(
                            4.0,
                            ry,
                            sidebar_w - 8.0,
                            row_h - 2.0,
                            1.0,
                            COL_ACCENT,
                        );
                    } else if hovered {
                        draw_rectangle(
                            4.0,
                            ry,
                            sidebar_w - 8.0,
                            row_h - 2.0,
                            Color::new(0.14, 0.17, 0.23, 1.0),
                        );
                    }

                    let tag = if item.entry.is_music { "BGM" } else { "SFX" };
                    let tag_col = if item.entry.is_music {
                        Color::new(1.0, 0.47, 0.66, 1.0)
                    } else {
                        COL_ACCENT
                    };
                    ui.text(tag, 10.0, ry + 10.0, 8, tag_col);

                    let name_disp = truncate_chars(
                        &format!(
                            "{}{}",
                            if is_playing_this { "> " } else { "" },
                            item.entry.label
                        ),
                        16,
                    );
                    ui.text(
                        &name_disp,
                        36.0,
                        ry + 10.0,
                        8,
                        if is_sel { COL_YELLOW } else { COL_TEXT },
                    );

                    let dur_str = format!("{:.2}s", item.entry.stats.duration_sec);
                    ui.text(&dur_str, sidebar_w - 44.0, ry + 10.0, 8, COL_SUBTEXT);

                    if self.changed_badges.contains(&item.entry.id_key) {
                        draw_rectangle(sidebar_w - 74.0, ry + 7.0, 24.0, 13.0, COL_GREEN);
                        ui.text(
                            "MOD",
                            sidebar_w - 71.0,
                            ry + 10.0,
                            8,
                            Color::new(0.04, 0.08, 0.05, 1.0),
                        );
                    } else if item.entry.mismatch_warning.is_some()
                        || item.entry.stats.clipped_samples > 0
                        || item.entry.stats.is_silent
                    {
                        ui.text("!", sidebar_w - 54.0, ry + 10.0, 8, COL_ERR_BORDER);
                    }
                }

                if let Some(pidx) = clicked_play_idx
                    && let Some(cur) = self.items.get(pidx)
                {
                    let looped = cur.entry.is_music || self.sfx_loop_enabled;
                    start_entry_playback(
                        &cur.entry,
                        looped,
                        &mut self.active_sound,
                        &mut self.active_id_key,
                        &mut self.active_started_at,
                        &mut self.active_duration,
                        &mut self.active_looped,
                        &mut self.is_playing_flag,
                    )
                    .await;
                }

                sidebar_w + 16.0
            } else {
                16.0
            };

            if let Some(cur) = self.items.get(self.selected_idx) {
                let avail_w = (sw - detail_x - 16.0).max(200.0);
                let mut cur_y = content_top + 12.0;

                let is_playing_cur = self.is_playing_flag
                    && self.active_id_key.as_deref() == Some(cur.entry.id_key.as_str());
                let play_btn_label = if is_playing_cur && self.active_looped {
                    "[ STOP (Space) ]"
                } else {
                    "[ PLAY (Space) ]"
                };
                let btn_w = ui.text_w(play_btn_label, 8) + 16.0;
                let btn_h = 22.0f32;
                let btn_hover =
                    mx >= detail_x && mx <= detail_x + btn_w && my >= cur_y && my <= cur_y + btn_h;
                draw_rectangle(
                    detail_x,
                    cur_y,
                    btn_w,
                    btn_h,
                    if btn_hover {
                        COL_ACCENT
                    } else {
                        Color::new(0.16, 0.22, 0.32, 1.0)
                    },
                );
                draw_rectangle_lines(detail_x, cur_y, btn_w, btn_h, 1.0, COL_ACCENT);
                ui.text(
                    play_btn_label,
                    detail_x + 8.0,
                    cur_y + 7.0,
                    8,
                    if btn_hover {
                        Color::new(0.05, 0.07, 0.10, 1.0)
                    } else {
                        COL_TEXT
                    },
                );

                if btn_hover && clicked {
                    if is_playing_cur && self.active_looped {
                        if let Some(prev) = self.active_sound.take() {
                            stop_sound(&prev);
                        }
                        self.is_playing_flag = false;
                    } else {
                        let looped = cur.entry.is_music || self.sfx_loop_enabled;
                        start_entry_playback(
                            &cur.entry,
                            looped,
                            &mut self.active_sound,
                            &mut self.active_id_key,
                            &mut self.active_started_at,
                            &mut self.active_duration,
                            &mut self.active_looped,
                            &mut self.is_playing_flag,
                        )
                        .await;
                    }
                }

                let rms_db = if cur.entry.stats.rms_norm > 1e-6 {
                    format!("{:.1} dBFS", 20.0 * cur.entry.stats.rms_norm.log10())
                } else {
                    "-inf dBFS".to_string()
                };
                let stats_text = format!(
                    "{} ({})  |  {:.3}s  |  Peak:{:.3}  |  RMS:{}",
                    cur.entry.label,
                    cur.entry.kind,
                    cur.entry.stats.duration_sec,
                    cur.entry.stats.peak_norm,
                    rms_db
                );
                ui.text(
                    &stats_text,
                    detail_x + btn_w + 14.0,
                    cur_y + 7.0,
                    8,
                    COL_YELLOW,
                );
                cur_y += btn_h + 10.0;

                let scale_x = (avail_w / cur.wave_w as f32).clamp(0.5, 2.0);
                let draw_w = (cur.wave_w as f32 * scale_x).floor();
                let draw_h = (cur.wave_h as f32 * scale_x).floor();

                let wave_hover = mx >= detail_x
                    && mx <= detail_x + draw_w
                    && my >= cur_y
                    && my <= cur_y + draw_h;
                if wave_hover && clicked {
                    let looped = cur.entry.is_music || self.sfx_loop_enabled;
                    start_entry_playback(
                        &cur.entry,
                        looped,
                        &mut self.active_sound,
                        &mut self.active_id_key,
                        &mut self.active_started_at,
                        &mut self.active_duration,
                        &mut self.active_looped,
                        &mut self.is_playing_flag,
                    )
                    .await;
                }

                draw_texture_ex(
                    &cur.wave_tex,
                    detail_x,
                    cur_y,
                    Color::new(1.0, 1.0, 1.0, 1.0),
                    DrawTextureParams {
                        dest_size: Some(vec2(draw_w, draw_h)),
                        ..Default::default()
                    },
                );
                draw_rectangle_lines(detail_x, cur_y, draw_w, draw_h, 1.0, COL_BORDER);

                if is_playing_cur && self.active_duration > 0.0 {
                    let elapsed = (now - self.active_started_at).max(0.0) as f32;
                    let progress = if self.active_looped {
                        (elapsed % self.active_duration) / self.active_duration
                    } else {
                        (elapsed / self.active_duration).clamp(0.0, 1.0)
                    };
                    let plot_left = detail_x + 16.0 * scale_x;
                    let plot_w = (cur.wave_w.saturating_sub(32)) as f32 * scale_x;
                    let head_x = plot_left + progress * plot_w;
                    draw_line(
                        head_x,
                        cur_y + 26.0 * scale_x,
                        head_x,
                        cur_y + draw_h - 18.0 * scale_x,
                        2.0,
                        COL_YELLOW,
                    );
                }

                cur_y += draw_h + 10.0;

                if cur.entry.is_music {
                    if let Some(ref warn) = cur.entry.mismatch_warning {
                        let wb_h = 22.0;
                        draw_rectangle(detail_x, cur_y, avail_w, wb_h, COL_WARN_BG);
                        draw_rectangle_lines(
                            detail_x,
                            cur_y,
                            avail_w,
                            wb_h,
                            1.0,
                            COL_WARN_BORDER,
                        );
                        let max_c = ((avail_w - 16.0) / 6.0).max(20.0) as usize;
                        ui.text(
                            &truncate_chars(warn, max_c),
                            detail_x + 8.0,
                            cur_y + 7.0,
                            8,
                            COL_YELLOW,
                        );
                        cur_y += wb_h + 8.0;
                    }

                    for (ch_i, ch_opt) in cur.entry.channels.iter().enumerate() {
                        if let Some(ch) = ch_opt
                            && cur_y + 12.0 < content_bottom
                        {
                            let ch_line = match (ch.beats, ch.tempo_bpm) {
                                (Some(beats), Some(bpm)) => format!(
                                    "ch{} : {:.2} beats | {:.3}s ({} samples, T{})",
                                    ch_i,
                                    beats,
                                    ch.duration_sec,
                                    ch.sample_count,
                                    bpm.round() as u32
                                ),
                                _ => format!(
                                    "ch{} : {:.3}s ({} samples)",
                                    ch_i, ch.duration_sec, ch.sample_count
                                ),
                            };
                            ui.text(&ch_line, detail_x + 4.0, cur_y, 8, COL_SUBTEXT);
                            cur_y += 12.0;
                        }
                    }
                } else if cur_y + 14.0 < content_bottom {
                    let spec_one_line = cur.entry.spec.lines().collect::<Vec<_>>().join("  ");
                    let max_c = ((avail_w - 12.0) / 6.0).max(20.0) as usize;
                    ui.text(
                        &format!("Spec: {}", truncate_chars(&spec_one_line, max_c)),
                        detail_x + 4.0,
                        cur_y,
                        8,
                        COL_SUBTEXT,
                    );
                }
            }
        }
    }

    // ==========================================
    // ③ MAP 状態・更新・描画
    // ==========================================

    struct GpuMapItem {
        raw: MapPreviewItem,
        tile_tex: Texture2D,
        px_w: usize,
        px_h: usize,
        signature: u64,
    }

    #[derive(Clone, Copy)]
    struct MapCameraState {
        zoom: f32,
        pan_x: f32,
        pan_y: f32,
    }

    fn compute_map_signature(item: &MapPreviewItem) -> u64 {
        let mut h: u64 = 1469598103934665603;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(1099511628211);
        };
        mix(item.width as u64);
        mix(item.height as u64);
        let mut cells: Vec<((i32, i32), i32)> =
            item.tilemap.cells.iter().map(|(&k, &v)| (k, v)).collect();
        cells.sort_by_key(|&(c, _)| (c.1, c.0));
        for ((cx, cy), tid) in cells {
            mix(cx as u64);
            mix(cy as u64);
            mix(tid as u64);
        }
        for obj in &item.objects {
            for b in obj.obj_type.bytes() {
                mix(b as u64);
            }
            mix(obj.x as u64);
            mix(obj.y as u64);
        }
        h
    }

    fn build_gpu_map_item(
        item: MapPreviewItem,
        sprites: &HashMap<i32, SpriteData>,
        banks: &HashMap<i32, BankData>,
    ) -> GpuMapItem {
        let px_w = (item.width * item.tile_w).max(1);
        let px_h = (item.height * item.tile_h).max(1);
        let mut rgba = vec![0u8; px_w * px_h * 4];
        let checker_a = [24u8, 27, 36, 255];
        let checker_b = [30u8, 34, 44, 255];
        let checker_sz = 4usize;
        let bank0 = banks.get(&0);

        for cy in 0..item.height {
            for cx in 0..item.width {
                let dst_x = cx * item.tile_w;
                let dst_y = cy * item.tile_h;
                for py in 0..item.tile_h {
                    for px in 0..item.tile_w {
                        let is_a = ((px / checker_sz) + (py / checker_sz)) % 2 == 0;
                        let bg = if is_a { checker_a } else { checker_b };
                        let off = ((dst_y + py) * px_w + (dst_x + px)) * 4;
                        rgba[off..off + 4].copy_from_slice(&bg);
                    }
                }

                let tile_id = item.tilemap.get(cx as i32, cy as i32);
                if item.unresolved_cells.contains_key(&(cx as i32, cy as i32)) {
                    super::fill_rect_rgba(
                        &mut rgba,
                        px_w,
                        px_h,
                        dst_x as i32,
                        dst_y as i32,
                        item.tile_w as i32,
                        item.tile_h as i32,
                        [95, 20, 58, 255],
                    );
                } else if tile_id >= 0 {
                    if let Some(sp) = sprites.get(&tile_id) {
                        let sw = (sp.width as usize).min(item.tile_w);
                        let sh = (sp.height as usize).min(item.tile_h);
                        for sy in 0..sh {
                            for sx in 0..sw {
                                let src_off = (sy * sp.width as usize + sx) * 4;
                                let src_px = [
                                    sp.rgba[src_off],
                                    sp.rgba[src_off + 1],
                                    sp.rgba[src_off + 2],
                                    sp.rgba[src_off + 3],
                                ];
                                if src_px[3] > 0 {
                                    let dst_off = ((dst_y + sy) * px_w + (dst_x + sx)) * 4;
                                    super::blend_pixel(&mut rgba[dst_off..dst_off + 4], src_px);
                                }
                            }
                        }
                    } else if bank_tile_has_pixels(bank0, tile_id)
                        && let Some(bank) = bank0
                    {
                        let cols = (bank.sheet_width / 16).max(1) as i32;
                        let ux = ((tile_id % cols) * 16) as usize;
                        let vy = ((tile_id / cols) * 16) as usize;
                        let bw = bank.width as usize;
                        for sy in 0..16usize.min(item.tile_h) {
                            for sx in 0..16usize.min(item.tile_w) {
                                let src_off = ((vy + sy) * bw + (ux + sx)) * 4;
                                let src_px = [
                                    bank.rgba[src_off],
                                    bank.rgba[src_off + 1],
                                    bank.rgba[src_off + 2],
                                    bank.rgba[src_off + 3],
                                ];
                                if src_px[3] > 0 {
                                    let dst_off = ((dst_y + sy) * px_w + (dst_x + sx)) * 4;
                                    super::blend_pixel(&mut rgba[dst_off..dst_off + 4], src_px);
                                }
                            }
                        }
                    } else {
                        super::fill_rect_rgba(
                            &mut rgba,
                            px_w,
                            px_h,
                            dst_x as i32,
                            dst_y as i32,
                            item.tile_w as i32,
                            item.tile_h as i32,
                            [95, 20, 58, 255],
                        );
                    }
                }
            }
        }

        let signature = compute_map_signature(&item);
        let tile_tex = rgba_to_nearest_texture(&rgba, px_w as u16, px_h as u16);
        GpuMapItem {
            raw: item,
            tile_tex,
            px_w,
            px_h,
            signature,
        }
    }

    struct MapPreviewState {
        script_path: Option<PathBuf>,
        cli_target: Option<String>,
        initial_scale: Option<usize>,
        maps: Vec<GpuMapItem>,
        cached_sprites: HashMap<i32, SpriteData>,
        cached_banks: HashMap<i32, BankData>,
        error_banner: Option<String>,
        is_hard_error: bool,
        active_idx: usize,
        active_map_name: Option<String>,
        modified_tabs: HashSet<String>,
        cameras: HashMap<String, MapCameraState>,
        show_grid: bool,
        show_objects: bool,
        drag_prev_mouse: Option<(f32, f32)>,
    }

    impl MapPreviewState {
        fn new(
            script_path: Option<PathBuf>,
            cli_target: Option<String>,
            initial_scale: Option<usize>,
        ) -> Self {
            Self {
                script_path,
                cli_target,
                initial_scale,
                maps: Vec::new(),
                cached_sprites: HashMap::new(),
                cached_banks: HashMap::new(),
                error_banner: None,
                is_hard_error: false,
                active_idx: 0,
                active_map_name: None,
                modified_tabs: HashSet::new(),
                cameras: HashMap::new(),
                show_grid: true,
                show_objects: true,
                drag_prev_mouse: None,
            }
        }

        fn default_cam_for(&self, m: &GpuMapItem, vw: f32, vh: f32) -> MapCameraState {
            let z = if let Some(sc) = self.initial_scale {
                sc as f32
            } else {
                let zx = ((vw - 80.0) / m.px_w as f32).max(0.5);
                let zy = ((vh - 80.0) / m.px_h as f32).max(0.5);
                zx.min(zy).clamp(1.0, 6.0).floor().max(1.0)
            };
            let px = ((vw - m.px_w as f32 * z) * 0.5).max(40.0);
            let py = ((vh - m.px_h as f32 * z) * 0.5).max(32.0);
            MapCameraState {
                zoom: z,
                pan_x: px,
                pan_y: py,
            }
        }

        fn reload_from_tail(
            &mut self,
            tail_res: Result<(&str, Option<&str>), &str>,
            parsed: Option<(
                &HashMap<i32, SpriteData>,
                &HashMap<i32, BankData>,
                &HashMap<String, Vec<i32>>,
            )>,
            is_hot: bool,
        ) -> (bool, bool) {
            let Some(ref path) = self.script_path else {
                self.maps.clear();
                self.modified_tabs.clear();
                self.error_banner = None;
                self.is_hard_error = false;
                return (true, false);
            };

            match tail_res {
                Ok((tail, syntax_warn)) => {
                    let Some((sprites, banks, name_table)) = parsed else {
                        return (false, false);
                    };

                    match build_map_preview_items(
                        tail,
                        sprites,
                        banks,
                        name_table,
                        self.cli_target.as_deref(),
                        path,
                    ) {
                        Ok((built, is_empty)) => {
                            if is_empty {
                                let changed = is_hot && !self.maps.is_empty();
                                self.maps.clear();
                                self.modified_tabs.clear();
                                self.error_banner = syntax_warn.map(|s| s.to_string());
                                self.is_hard_error = false;
                                return (true, changed);
                            }

                            let mut prev_sigs = HashMap::new();
                            for m in self.maps.iter() {
                                prev_sigs.insert(m.raw.name.clone(), m.signature);
                            }

                            let new_gpu: Vec<GpuMapItem> = built
                                .into_iter()
                                .map(|it| build_gpu_map_item(it, sprites, banks))
                                .collect();

                            let mut changed_names = HashSet::new();
                            let mut first_changed_idx = None;
                            if is_hot {
                                for (i, m) in new_gpu.iter().enumerate() {
                                    if prev_sigs.get(&m.raw.name) != Some(&m.signature) {
                                        changed_names.insert(m.raw.name.clone());
                                        if first_changed_idx.is_none() {
                                            first_changed_idx = Some(i);
                                        }
                                    }
                                }
                            }
                            let any_changed = is_hot
                                && (!changed_names.is_empty()
                                    || prev_sigs.len() != new_gpu.len());

                            if let Some(ref cur_n) = self.active_map_name
                                && let Some(pos) = new_gpu.iter().position(|m| &m.raw.name == cur_n)
                            {
                                if is_hot
                                    && self.cli_target.is_none()
                                    && !changed_names.contains(cur_n)
                                    && let Some(cidx) = first_changed_idx
                                {
                                    self.active_idx = cidx;
                                } else {
                                    self.active_idx = pos;
                                }
                            } else if self.active_idx >= new_gpu.len() {
                                self.active_idx = new_gpu.len().saturating_sub(1);
                            }

                            self.active_map_name =
                                new_gpu.get(self.active_idx).map(|m| m.raw.name.clone());
                            self.modified_tabs = changed_names;
                            self.cached_sprites = sprites.clone();
                            self.cached_banks = banks.clone();
                            self.maps = new_gpu;
                            self.error_banner = syntax_warn.map(|s| s.to_string());
                            self.is_hard_error = false;
                            (true, any_changed)
                        }
                        Err(e) => {
                            self.error_banner = Some(format!("{} (showing last valid map)", e));
                            self.is_hard_error = true;
                            (false, false)
                        }
                    }
                }
                Err(e) => {
                    self.error_banner = Some(format!("{} (showing last valid map)", e));
                    self.is_hard_error = true;
                    (false, false)
                }
            }
        }

        fn title_info(&self) -> String {
            let src = self
                .script_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "(none)".to_string());
            if let Some(cur) = self.maps.get(self.active_idx) {
                format!(
                    "{}  |  {} ({}x{} cells, obj:{})  |  Grid:{}  Obj:{}",
                    src,
                    cur.raw.display_name,
                    cur.raw.width,
                    cur.raw.height,
                    cur.raw.objects.len(),
                    if self.show_grid { "ON" } else { "OFF" },
                    if self.show_objects { "ON" } else { "OFF" }
                )
            } else {
                format!("{}  |  0 map(s)", src)
            }
        }

        fn footer_help(&self) -> &'static str {
            if self.cli_target.is_none() && self.maps.len() > 1 {
                "Wheel:Zoom  Drag/Arrows:Pan  G:Grid  O:Obj  Tab/1-9:Map  0:Reset  S/F12:PNG  Ctrl+Tab:Mode"
            } else {
                "Wheel:Zoom  Drag/Arrows:Pan  G:Grid  O:Obj  0:Reset View  S/F12:Save PNG  F5:Reload  Ctrl+Tab:Mode"
            }
        }

        fn tick(&mut self, ui: &mut UiCtx) {
            if is_key_pressed(KeyCode::G) {
                self.show_grid = !self.show_grid;
            }
            if is_key_pressed(KeyCode::O) {
                self.show_objects = !self.show_objects;
            }

            let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
            if self.cli_target.is_none() && self.maps.len() > 1 {
                if !ctrl && is_key_pressed(KeyCode::Tab) {
                    let shift =
                        is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
                    self.active_idx = if shift {
                        (self.active_idx + self.maps.len() - 1) % self.maps.len()
                    } else {
                        (self.active_idx + 1) % self.maps.len()
                    };
                    self.active_map_name =
                        self.maps.get(self.active_idx).map(|m| m.raw.name.clone());
                }
                let num_keys = [
                    KeyCode::Key1,
                    KeyCode::Key2,
                    KeyCode::Key3,
                    KeyCode::Key4,
                    KeyCode::Key5,
                    KeyCode::Key6,
                    KeyCode::Key7,
                    KeyCode::Key8,
                    KeyCode::Key9,
                ];
                for (ni, &kc) in num_keys.iter().enumerate() {
                    if is_key_pressed(kc) && ni < self.maps.len() {
                        self.active_idx = ni;
                        self.active_map_name =
                            self.maps.get(self.active_idx).map(|m| m.raw.name.clone());
                    }
                }
            }

            if is_save_png_pressed()
                && let Some(cur) = self.maps.get(self.active_idx)
                && let Some(ref script_path) = self.script_path
            {
                let single_slice = std::slice::from_ref(&cur.raw);
                let scale_used = self
                    .initial_scale
                    .unwrap_or_else(|| choose_map_auto_scale(single_slice))
                    .clamp(1, 16);
                let header_title = format!(
                    "{} | {} | {}x{} ({} placed, {} obj) | {}x",
                    script_path.display(),
                    cur.raw.display_name,
                    cur.raw.width,
                    cur.raw.height,
                    cur.raw.placed_cells,
                    cur.raw.objects.len(),
                    scale_used
                );
                let (rgba, w, h) = render_maps_overview_rgba_with_opts(
                    single_slice,
                    &self.cached_sprites,
                    &self.cached_banks,
                    &header_title,
                    scale_used,
                    self.show_grid,
                    self.show_objects,
                    None,
                );
                let tgt_for_name = if self.cli_target.is_some() || self.maps.len() > 1 {
                    Some(cur.raw.display_name.as_str())
                } else {
                    None
                };
                let base = map_output_base_name(script_path, tgt_for_name);
                let out_path = next_numbered_output_path(Path::new("screenshots"), &base, "png");
                match write_rgba_png(&out_path, &rgba, w, h) {
                    Ok(()) => {
                        println!("[uk map] Saved {}", out_path.display());
                        ui.show_toast(
                            format!("SAVED PNG: {}", out_path.display()),
                            COL_YELLOW,
                            150,
                        );
                    }
                    Err(err) => {
                        ui.show_toast(format!("SAVE ERROR: {}", err), COL_ERR_BORDER, 180);
                    }
                }
            }
        }

        fn draw(&mut self, mut content_top: f32, content_bottom: f32, dt: f32, ui: &UiCtx) {
            let sw = screen_width();

            if self.maps.is_empty() {
                let msg = match &self.script_path {
                    Some(p) => format!("No @MAP definitions found in `{}`", p.display()),
                    None => "No @MAP definitions found (no script file)".to_string(),
                };
                ui.text(&msg, 24.0, content_top + 28.0, 16, COL_SUBTEXT);
                return;
            }

            let (mx, my) = mouse_position();
            let clicked = is_mouse_button_pressed(MouseButton::Left);

            if self.cli_target.is_none() && self.maps.len() > 1 {
                let tab_h = 24.0f32;
                draw_rectangle(0.0, content_top, sw, tab_h, COL_PANEL);
                draw_line(
                    0.0,
                    content_top + tab_h,
                    sw,
                    content_top + tab_h,
                    1.0,
                    COL_BORDER,
                );

                let mut tx = 10.0f32;
                for (i, m) in self.maps.iter().enumerate() {
                    let is_mod = self.modified_tabs.contains(&m.raw.name);
                    let lbl = format!(
                        "{}: {}{}",
                        i + 1,
                        m.raw.display_name,
                        if is_mod { " *" } else { "" }
                    );
                    let tw = ui.text_w(&lbl, 8) + 16.0;
                    let hovered = mx >= tx
                        && mx <= tx + tw
                        && my >= content_top
                        && my <= content_top + tab_h;
                    if hovered && clicked {
                        self.active_idx = i;
                        self.active_map_name = Some(m.raw.name.clone());
                    }
                    let is_act = i == self.active_idx;
                    draw_rectangle(
                        tx,
                        content_top + 3.0,
                        tw,
                        tab_h - 3.0,
                        if is_act {
                            COL_BG
                        } else if hovered {
                            Color::new(0.16, 0.19, 0.25, 1.0)
                        } else {
                            COL_PANEL
                        },
                    );
                    draw_rectangle_lines(
                        tx,
                        content_top + 3.0,
                        tw,
                        tab_h - 3.0,
                        1.0,
                        if is_act { COL_ACCENT } else { COL_BORDER },
                    );
                    ui.text(
                        &lbl,
                        tx + 8.0,
                        content_top + 9.0,
                        8,
                        if is_act {
                            COL_YELLOW
                        } else if is_mod {
                            COL_GREEN
                        } else {
                            COL_SUBTEXT
                        },
                    );
                    tx += tw + 6.0;
                }
                content_top += tab_h + 1.0;
            }

            if let Some(cur) = self.maps.get(self.active_idx) {
                let warn_count = cur.raw.missing_cells.len() + cur.raw.unresolved_tokens.len();
                if warn_count > 0 {
                    let wh = 20.0;
                    draw_rectangle(0.0, content_top, sw, wh, COL_WARN_BG);
                    draw_line(
                        0.0,
                        content_top + wh,
                        sw,
                        content_top + wh,
                        1.0,
                        COL_WARN_BORDER,
                    );
                    ui.text(
                        &format!(
                            "[WARNING] {} undefined/unresolved tile cell(s) highlighted in magenta",
                            warn_count
                        ),
                        10.0,
                        content_top + 6.0,
                        8,
                        COL_YELLOW,
                    );
                    content_top += wh + 1.0;
                }

                let view_h = (content_bottom - content_top).max(40.0);
                let default_cam = self.default_cam_for(cur, sw, view_h);
                let cam = self
                    .cameras
                    .entry(cur.raw.name.clone())
                    .or_insert(default_cam);

                if is_key_pressed(KeyCode::Key0) || is_key_pressed(KeyCode::Home) {
                    *cam = default_cam;
                }

                let pan_speed = 320.0 * dt;
                if is_key_down(KeyCode::Left) {
                    cam.pan_x += pan_speed;
                }
                if is_key_down(KeyCode::Right) {
                    cam.pan_x -= pan_speed;
                }
                if is_key_down(KeyCode::Up) {
                    cam.pan_y += pan_speed;
                }
                if is_key_down(KeyCode::Down) {
                    cam.pan_y -= pan_speed;
                }

                let in_viewport = my >= content_top && my <= content_bottom;
                let dragging = is_mouse_button_down(MouseButton::Left)
                    || is_mouse_button_down(MouseButton::Middle)
                    || is_mouse_button_down(MouseButton::Right);
                if dragging && (in_viewport || self.drag_prev_mouse.is_some()) {
                    if let Some((px, py)) = self.drag_prev_mouse {
                        cam.pan_x += mx - px;
                        cam.pan_y += my - py;
                    }
                    self.drag_prev_mouse = Some((mx, my));
                } else {
                    self.drag_prev_mouse = None;
                }

                let (_, wheel_y) = mouse_wheel();
                let zoom_factor = if (in_viewport && wheel_y > 0.0)
                    || is_key_pressed(KeyCode::Equal)
                {
                    Some(1.25f32)
                } else if (in_viewport && wheel_y < 0.0) || is_key_pressed(KeyCode::Minus) {
                    Some(0.8f32)
                } else {
                    None
                };
                if let Some(factor) = zoom_factor {
                    let old_z = cam.zoom;
                    let new_z = (old_z * factor).clamp(0.5, 16.0);
                    let anchor_x = if in_viewport { mx } else { sw * 0.5 };
                    let anchor_y = if in_viewport {
                        my - content_top
                    } else {
                        view_h * 0.5
                    };
                    let world_x = (anchor_x - cam.pan_x) / old_z;
                    let world_y = (anchor_y - cam.pan_y) / old_z;
                    cam.zoom = new_z;
                    cam.pan_x = anchor_x - world_x * new_z;
                    cam.pan_y = anchor_y - world_y * new_z;
                }

                let ox = cam.pan_x.floor();
                let oy = (content_top + cam.pan_y).floor();
                let dw = cur.px_w as f32 * cam.zoom;
                let dh = cur.px_h as f32 * cam.zoom;

                draw_texture_ex(
                    &cur.tile_tex,
                    ox,
                    oy,
                    Color::new(1.0, 1.0, 1.0, 1.0),
                    DrawTextureParams {
                        dest_size: Some(vec2(dw, dh)),
                        ..Default::default()
                    },
                );

                let cell_w_scr = cur.raw.tile_w as f32 * cam.zoom;
                let cell_h_scr = cur.raw.tile_h as f32 * cam.zoom;

                if self.show_grid && cell_w_scr >= 4.0 && cell_h_scr >= 4.0 {
                    let gcol = Color::new(0.65, 0.72, 0.90, 0.20);
                    for cx in 1..cur.raw.width {
                        let lx = ox + cx as f32 * cell_w_scr;
                        if lx >= 0.0 && lx <= sw {
                            draw_line(
                                lx,
                                oy.max(content_top),
                                lx,
                                (oy + dh).min(content_bottom),
                                1.0,
                                gcol,
                            );
                        }
                    }
                    for cy in 1..cur.raw.height {
                        let ly = oy + cy as f32 * cell_h_scr;
                        if ly >= content_top && ly <= content_bottom {
                            draw_line(
                                ox.max(0.0),
                                ly,
                                (ox + dw).min(sw),
                                ly,
                                1.0,
                                gcol,
                            );
                        }
                    }
                }

                let warn_col = Color::new(1.0, 0.25, 0.63, 1.0);
                for (&(cx, cy), &tid) in &cur.raw.missing_cells {
                    let rx = ox + cx as f32 * cell_w_scr;
                    let ry = oy + cy as f32 * cell_h_scr;
                    draw_rectangle_lines(rx, ry, cell_w_scr, cell_h_scr, 1.0, warn_col);
                    if cell_w_scr >= 14.0 && cell_h_scr >= 10.0 {
                        ui.text(&tid.to_string(), rx + 2.0, ry + 2.0, 8, COL_TEXT);
                    }
                }
                for &(cx, cy) in cur.raw.unresolved_cells.keys() {
                    let rx = ox + cx as f32 * cell_w_scr;
                    let ry = oy + cy as f32 * cell_h_scr;
                    draw_rectangle_lines(rx, ry, cell_w_scr, cell_h_scr, 1.0, warn_col);
                    if cell_w_scr >= 10.0 && cell_h_scr >= 10.0 {
                        ui.text("?", rx + 3.0, ry + 2.0, 8, COL_TEXT);
                    }
                }

                let x_step = if cell_w_scr < 12.0 { 10 } else { 5 };
                let y_step = if cell_h_scr < 12.0 { 10 } else { 5 };
                if oy - 12.0 >= content_top {
                    for cx in (0..cur.raw.width).step_by(x_step) {
                        let rx = ox + cx as f32 * cell_w_scr;
                        if rx >= 0.0 && rx <= sw - 12.0 {
                            ui.text(&cx.to_string(), rx + 1.0, oy - 10.0, 8, COL_SUBTEXT);
                        }
                    }
                }
                for cy in (0..cur.raw.height).step_by(y_step) {
                    let ry = oy + cy as f32 * cell_h_scr;
                    if ry >= content_top && ry <= content_bottom - 10.0 {
                        let lbl = cy.to_string();
                        let lx = (ox - ui.text_w(&lbl, 8) - 4.0).max(2.0);
                        ui.text(&lbl, lx, ry + 1.0, 8, COL_SUBTEXT);
                    }
                }

                draw_rectangle_lines(ox - 1.0, oy - 1.0, dw + 2.0, dh + 2.0, 1.0, COL_ACCENT);

                if self.show_objects {
                    for obj in &cur.raw.objects {
                        let px = ox + obj.x as f32 * cam.zoom;
                        let py = oy + obj.y as f32 * cam.zoom;
                        let msz = (8.0 * cam.zoom).clamp(6.0, 20.0);
                        draw_rectangle_lines(
                            px - 1.0,
                            py - 1.0,
                            msz + 2.0,
                            msz + 2.0,
                            1.0,
                            Color::new(0.05, 0.06, 0.09, 1.0),
                        );
                        draw_rectangle_lines(px, py, msz, msz, 2.0, COL_YELLOW);
                        if !obj.obj_type.is_empty() {
                            let lw = ui.text_w(&obj.obj_type, 8) + 6.0;
                            let ly = (py - 11.0).max(content_top + 2.0);
                            draw_rectangle(
                                px,
                                ly,
                                lw,
                                10.0,
                                Color::new(0.06, 0.08, 0.12, 0.92),
                            );
                            ui.text(&obj.obj_type, px + 3.0, ly + 1.0, 8, COL_YELLOW);
                        }
                    }
                }

                if in_viewport && mx >= ox && mx < ox + dw && my >= oy && my < oy + dh {
                    let cx = ((mx - ox) / cell_w_scr).floor() as i32;
                    let cy = ((my - oy) / cell_h_scr).floor() as i32;
                    let tid = cur.raw.tilemap.get(cx, cy);
                    let cell_desc = if let Some(tok) = cur.raw.unresolved_cells.get(&(cx, cy)) {
                        format!("({}, {})  unresolved `{}`", cx, cy, tok)
                    } else if tid < 0 {
                        format!("({}, {})  empty  |  zoom:{:.2}x", cx, cy, cam.zoom)
                    } else {
                        format!("({}, {})  tile #{}  |  zoom:{:.2}x", cx, cy, tid, cam.zoom)
                    };
                    let bw = ui.text_w(&cell_desc, 8) + 14.0;
                    let bx = (sw - bw - 10.0).max(10.0);
                    let by = content_bottom - 22.0;
                    draw_rectangle(bx, by, bw, 18.0, Color::new(0.07, 0.09, 0.13, 0.92));
                    draw_rectangle_lines(bx, by, bw, 18.0, 1.0, COL_BORDER);
                    ui.text(&cell_desc, bx + 7.0, by + 5.0, 8, COL_TEXT);
                }
            }
        }
    }

    // ==========================================
    // ④ 統合ライブプレビュー・メインループ
    // ==========================================

    pub async fn run_live_preview(
        initial_mode: PreviewMode,
        script_path: Option<PathBuf>,
        cli_target: Option<String>,
        initial_scale: Option<usize>,
    ) {
        let mut ui = UiCtx::new();
        let watch_path: Option<PathBuf> = script_path.clone().or_else(|| {
            let default_rb = PathBuf::from("game.rb");
            if default_rb.exists() {
                Some(default_rb)
            } else {
                None
            }
        });

        let spr_target = if initial_mode == PreviewMode::Spr {
            cli_target.clone()
        } else {
            None
        };
        let sfx_target = if initial_mode == PreviewMode::Sfx {
            cli_target.clone()
        } else {
            None
        };
        let map_target = if initial_mode == PreviewMode::Map {
            cli_target.clone()
        } else {
            None
        };

        let mut active_mode = initial_mode;
        let mut dirty_tabs = [false; 3];

        let mut spr_state = SprPreviewState::new(watch_path.clone(), spr_target, initial_scale);
        let mut sfx_state = SfxPreviewState::new(script_path.clone(), watch_path.clone(), sfx_target);
        let mut map_state = MapPreviewState::new(watch_path.clone(), map_target, initial_scale);

        async fn reload_all(
            watch_path: &Option<PathBuf>,
            active_mode: PreviewMode,
            dirty_tabs: &mut [bool; 3],
            spr_state: &mut SprPreviewState,
            sfx_state: &mut SfxPreviewState,
            map_state: &mut MapPreviewState,
            is_hot: bool,
            ui: &mut UiCtx,
        ) -> bool {
            let tail_loaded = watch_path
                .as_deref()
                .map(load_tail_data_and_syntax_warning);

            let (tail_res, parsed_res) = match &tail_loaded {
                Some(Ok((tail, warn))) => {
                    let base_dir = watch_path.as_deref().and_then(|p| p.parent());
                    let parsed = parse_tail_resources_full(tail, base_dir);
                    (
                        Some(Ok((tail.as_str(), warn.as_deref()))),
                        Some(parsed),
                    )
                }
                Some(Err(e)) => (Some(Err(e.as_str())), None),
                None => (None, None),
            };

            let (spr_ok, spr_changed) = match (&tail_res, &parsed_res) {
                (Some(Ok((t, w))), Some((sprites, _banks, palettes, name_table))) => spr_state
                    .reload_from_tail(
                        Ok((*t, *w)),
                        Some((sprites, palettes, name_table)),
                        is_hot,
                    ),
                (Some(Err(e)), _) => spr_state.reload_from_tail(Err(e), None, is_hot),
                _ => spr_state.reload_from_tail(Ok(("", None)), None, is_hot),
            };

            let (map_ok, map_changed) = match (&tail_res, &parsed_res) {
                (Some(Ok((t, w))), Some((sprites, banks, _palettes, name_table))) => map_state
                    .reload_from_tail(
                        Ok((*t, *w)),
                        Some((sprites, banks, name_table)),
                        is_hot,
                    ),
                (Some(Err(e)), _) => map_state.reload_from_tail(Err(e), None, is_hot),
                _ => map_state.reload_from_tail(Ok(("", None)), None, is_hot),
            };

            let (sfx_ok, sfx_changed) = sfx_state
                .reload(
                    tail_res,
                    is_hot,
                    active_mode == PreviewMode::Sfx,
                    ui,
                )
                .await;

            if is_hot {
                if spr_changed && active_mode != PreviewMode::Spr {
                    dirty_tabs[PreviewMode::Spr.index()] = true;
                }
                if sfx_changed && active_mode != PreviewMode::Sfx {
                    dirty_tabs[PreviewMode::Sfx.index()] = true;
                }
                if map_changed && active_mode != PreviewMode::Map {
                    dirty_tabs[PreviewMode::Map.index()] = true;
                }
            }

            match active_mode {
                PreviewMode::Spr => spr_ok,
                PreviewMode::Sfx => sfx_ok,
                PreviewMode::Map => map_ok,
            }
        }

        reload_all(
            &watch_path,
            active_mode,
            &mut dirty_tabs,
            &mut spr_state,
            &mut sfx_state,
            &mut map_state,
            false,
            &mut ui,
        )
        .await;

        let mut last_snapshot: Vec<(PathBuf, Option<SystemTime>)> = watch_path
            .as_deref()
            .map(collect_live_watch_snapshot)
            .unwrap_or_default();
        let mut last_poll_time = get_time();

        loop {
            let now = get_time();
            let dt = get_frame_time().min(0.1);

            sfx_state.tick_playback_finish(now);

            // Hot-reload polling
            if let Some(ref wp) = watch_path
                && (is_manual_reload_pressed() || (now - last_poll_time) >= 0.2)
            {
                last_poll_time = now;
                let snap = collect_live_watch_snapshot(wp);
                if snap != last_snapshot || is_manual_reload_pressed() {
                    last_snapshot = snap;
                    let ok = reload_all(
                        &watch_path,
                        active_mode,
                        &mut dirty_tabs,
                        &mut spr_state,
                        &mut sfx_state,
                        &mut map_state,
                        true,
                        &mut ui,
                    )
                    .await;
                    if ok && ui.toast.is_none() {
                        ui.show_toast("HOT RELOADED".to_string(), COL_GREEN, 90);
                    }
                }
            }

            // Keyboard mode switch: Ctrl+Tab / Ctrl+Shift+Tab
            let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
            let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
            if ctrl && is_key_pressed(KeyCode::Tab) {
                let next_mode = if shift {
                    active_mode.prev()
                } else {
                    active_mode.next()
                };
                if next_mode != active_mode {
                    if active_mode == PreviewMode::Sfx {
                        sfx_state.stop_playback();
                    }
                    active_mode = next_mode;
                    dirty_tabs[active_mode.index()] = false;
                }
            }

            // Active mode input tick
            match active_mode {
                PreviewMode::Spr => spr_state.tick(dt, &mut ui),
                PreviewMode::Sfx => sfx_state.tick(&mut ui).await,
                PreviewMode::Map => map_state.tick(&mut ui),
            }

            clear_background(COL_BG);

            let tabs = [
                PreviewTabInfo {
                    mode: PreviewMode::Spr,
                    label: "SPR",
                    count: spr_state.items.len(),
                    dirty: dirty_tabs[PreviewMode::Spr.index()],
                },
                PreviewTabInfo {
                    mode: PreviewMode::Sfx,
                    label: "SFX",
                    count: sfx_state.items.len(),
                    dirty: dirty_tabs[PreviewMode::Sfx.index()],
                },
                PreviewTabInfo {
                    mode: PreviewMode::Map,
                    label: "MAP",
                    count: map_state.maps.len(),
                    dirty: dirty_tabs[PreviewMode::Map.index()],
                },
            ];

            let (title_info, error_banner, is_hard_error, footer_help) = match active_mode {
                PreviewMode::Spr => (
                    spr_state.title_info(),
                    spr_state.error_banner.as_deref(),
                    spr_state.is_hard_error,
                    spr_state.footer_help(),
                ),
                PreviewMode::Sfx => (
                    sfx_state.title_info(),
                    sfx_state.error_banner.as_deref(),
                    sfx_state.is_hard_error,
                    sfx_state.footer_help(),
                ),
                PreviewMode::Map => (
                    map_state.title_info(),
                    map_state.error_banner.as_deref(),
                    map_state.is_hard_error,
                    map_state.footer_help(),
                ),
            };

            let runnable_rb = super::resolve_runnable_rb_path(script_path.as_deref());

            let (content_top, content_bottom, clicked_mode, run_clicked) = ui.tick_and_draw_chrome(
                active_mode,
                &tabs,
                &title_info,
                error_banner,
                is_hard_error,
                footer_help,
                runnable_rb.is_some(),
            );

            match active_mode {
                PreviewMode::Spr => spr_state.draw(content_top, content_bottom, now, &ui),
                PreviewMode::Sfx => sfx_state.draw(content_top, content_bottom, now, &ui).await,
                PreviewMode::Map => map_state.draw(content_top, content_bottom, dt, &ui),
            }

            if run_clicked
                && let Some(ref target_rb) = runnable_rb
            {
                let target_str = target_rb.to_string_lossy().to_string();
                let label = target_rb
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| target_str.clone());
                match std::env::current_exe().and_then(|exe| {
                    std::process::Command::new(exe)
                        .args(["run", &target_str])
                        .spawn()
                }) {
                    Ok(_) => {
                        ui.show_toast(format!("LAUNCHED: {}", label), COL_GREEN, 120);
                    }
                    Err(err) => {
                        ui.show_toast(format!("RUN ERROR: {}", err), COL_ERR_BORDER, 180);
                    }
                }
            }

            if let Some(new_mode) = clicked_mode
                && new_mode != active_mode
            {
                if active_mode == PreviewMode::Sfx {
                    sfx_state.stop_playback();
                }
                active_mode = new_mode;
                dirty_tabs[active_mode.index()] = false;
            }

            next_frame().await;
        }
    }
}

pub(crate) fn resolve_runnable_rb_path(script_path: Option<&Path>) -> Option<PathBuf> {
    let p = script_path?;
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    if ext.as_deref() == Some("rb") {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
        return None;
    }
    let candidate = p.with_extension("rb");
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

pub async fn run_live_preview_spr(
    script_path: PathBuf,
    target: Option<String>,
    scale: Option<usize>,
) {
    live_ui::run_live_preview(
        live_ui::PreviewMode::Spr,
        Some(script_path),
        target,
        scale,
    )
    .await;
}

pub async fn run_live_preview_sfx(script_path: Option<PathBuf>, target: Option<String>) {
    live_ui::run_live_preview(live_ui::PreviewMode::Sfx, script_path, target, None).await;
}

pub async fn run_live_preview_map(
    script_path: PathBuf,
    target: Option<String>,
    scale: Option<usize>,
) {
    live_ui::run_live_preview(
        live_ui::PreviewMode::Map,
        Some(script_path),
        target,
        scale,
    )
    .await;
}
