use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::bundle::{pack_bundle, read_bundle_from_current_exe, strip_bundle_from_exe_bytes};

const WEB_INDEX_HTML: &str = include_str!("../web/index.html");
const WEB_MQ_JS_BUNDLE: &str = include_str!("../web/mq_js_bundle.js");

pub const EMBEDDED_SPRITE_EDITOR: &str = include_str!("builtin/sprite_editor.rb");
pub const EMBEDDED_API_MD: &str = include_str!("../docs/api.md");
pub const EMBEDDED_MRUBYEDGE_API_MD: &str = include_str!("../docs/mrubyedge_api.md");
/// `.agents/skills/PROJECT_SKILLS` に記載されたスキルのみを同梱したアーカイブ
pub const EMBEDDED_SKILLS_ARCHIVE: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/skills_archive.bin"));
pub const EMBEDDED_PROJECT_SKILLS_MANIFEST: &str =
    include_str!("../.agents/skills/PROJECT_SKILLS");
/// `examples/PROJECT_EXAMPLES` に記載されたサンプルのみを同梱したアーカイブ
pub const EMBEDDED_EXAMPLES_ARCHIVE: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/examples_archive.bin"));
pub const EMBEDDED_PROJECT_EXAMPLES_MANIFEST: &str =
    include_str!("../examples/PROJECT_EXAMPLES");
/// Release ビルド時に `UK_EMBED_WASM_PATH` で圧縮同梱された `uk.wasm`（通常開発時は空バイト列）
const EMBEDDED_WASM_ZLIB: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/embedded_wasm.bin"));
const WASM_MAGIC: [u8; 4] = [0x00, 0x61, 0x73, 0x6D];

/// 配布物（`uk export web` / `uk build`）へ同梱するランタイム帰属表記ファイル名
pub const RUNTIME_NOTICES_FILENAME: &str = "THIRD_PARTY_NOTICES.txt";

/// Usakame ランタイム（ネイティブ単一バイナリ / uk.wasm）同梱配布時の必須ライセンス・帰属表記
pub const EMBEDDED_RUNTIME_NOTICES: &str = "\
===============================================================================
THIRD-PARTY LICENSES AND ATTRIBUTIONS (Usakame Runtime)
===============================================================================

This software includes the Usakame (uk) game engine runtime and its bundled
fonts, emoji atlas, and open-source libraries. Keep this file alongside the
distributed game binary or web export to satisfy MIT and CC-BY 4.0 attribution
requirements (for both commercial and non-commercial distribution).

-------------------------------------------------------------------------------
1. Usakame Game Engine (uk)
-------------------------------------------------------------------------------
Copyright (c) 2026 ongaeshi
https://github.com/ongaeshi/usakame
License: MIT License

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

-------------------------------------------------------------------------------
2. Twemoji (Built-in 16x16 Emoji Sprite Atlas)
-------------------------------------------------------------------------------
Copyright 2020 Twitter, Inc and other contributors
Source: https://github.com/twitter/twemoji (via https://github.com/mozilla/twemoji-colr)
License: Creative Commons Attribution 4.0 International (CC-BY 4.0)
https://creativecommons.org/licenses/by/4.0/

Modifications:
Original vector color emoji glyphs (COLR/CPAL) were rasterized into a 16x16
pixel-art sprite atlas and quantized to 15-bit RGB555 colors with 1-bit
transparency for use in the Usakame game engine.

-------------------------------------------------------------------------------
3. Misaki Font (美咲ゴシック第2 / Built-in 8x8 Japanese Bitmap Font)
-------------------------------------------------------------------------------
Copyright (C) 2002-2021 Num Kadoma (門真 なむ / Little Limit)
https://littlelimit.net/misaki.htm
License: M+ FONTS License (Free Software)

These fonts are free softwares.
Unlimited permission is granted to use, copy, and distribute them, with or
without modification, either commercially or noncommercially.
THESE FONTS ARE PROVIDED \"AS IS\" WITHOUT WARRANTY.

-------------------------------------------------------------------------------
4. Shinonome Font (東雲フォント / Built-in 16x16 & 8x16 Japanese Font)
-------------------------------------------------------------------------------
Author: Yasuyuki Furukawa (古川泰人) / /efont/ -- Efont Open Laboratory (2001)
License: Public Domain

-------------------------------------------------------------------------------
5. Embedded Open-Source Runtime Libraries
-------------------------------------------------------------------------------
- mrubyedge: MIT License (https://github.com/mrubyedge/mrubyedge)
- mruby-compiler2-sys: Copyright (c) Uchio Kondo 2025 -, MIT License
- mruby-compiler2: Copyright (c) HASUMI Hitoshi 2024, MIT License
- prism: Ruby Core Team / Shopify and contributors, MIT License
- macroquad / miniquad / mq_js_bundle.js: MIT OR Apache-2.0
  (https://github.com/not-fl3/macroquad)
- png, gif, image, flate2, gilrs: MIT OR Apache-2.0

The MIT License text above applies to the MIT-licensed libraries listed here
with their respective copyright holders.
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProjectOptions {
    pub project_dir: PathBuf,
    pub minimal: bool,
    pub split: bool,
    pub with_refs: bool,
    pub template: String,
    pub prompt: Option<String>,
    pub model: Option<String>,
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputTarget {
    /// ファイル名省略による自動連番保存（`screenshots/<base>_001.<ext>`）
    Auto,
    /// 明示指定されたファイルパスまたは出力先ディレクトリパス
    Path(PathBuf),
}

impl OutputTarget {
    pub fn as_explicit_path(&self) -> Option<&Path> {
        match self {
            Self::Auto => None,
            Self::Path(p) => Some(p.as_path()),
        }
    }
}

/// サムネイル生成モード（`uk export web` 用）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThumbMode {
    Auto,
    Manual,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    /// `uk new <dir> [--minimal] [--split] [--with-refs] [-t <template>] [-p <prompt>]` (新規プロジェクト作成)
    New(NewProjectOptions),
    /// `uk generate <prompt> [-o <script.rb>] [--model <model>] [--api-key <key>]` (LLMによるスクリプト生成)
    Generate {
        prompt: String,
        output_path: Option<PathBuf>,
        model: Option<String>,
        api_key: Option<String>,
    },
    /// `uk examples [dest_dir]` (同梱サンプルコード群の展開)
    Examples { dest_dir: PathBuf },
    /// `uk update-docs [dir]` (AGENTS.md および docs/ の最新化)
    UpdateDocs { dir: PathBuf },
    /// `uk edit [spr] [script.rb]` (内蔵スプライトエディタ起動)
    Edit { target_path: PathBuf },
    /// `uk run <script.rb> [args...]` (ホットリロード付きネイティブ実行)
    Run {
        script_path: PathBuf,
        script_args: Vec<String>,
        named_args: BTreeMap<String, String>,
        screenshot_output: Option<OutputTarget>,
        screenshot_gif: bool,
        screenshot_strip: bool,
        screenshot_frames: u32,
        start_frame: u32,
        strip_step: u32,
        gacha: bool,
        inputs_path: Option<PathBuf>,
        record_output: Option<OutputTarget>,
        seed: Option<u64>,
        trace_output: Option<PathBuf>,
        trace_vars: Vec<String>,
        capture_on: Vec<String>,
        capture_pad: u32,
    },
    /// 単一バイナリ（末尾にバンドル埋め込み済み）の直接起動、または埋め込みデモ起動
    RunEmbedded {
        tail_data: String,
        mrb_bytes: Vec<u8>,
        title: String,
    },
    /// `uk build <script.rb> [-o <output>]` (シングルバイナリ生成)
    Build {
        script_path: PathBuf,
        output_path: Option<PathBuf>,
    },
    /// `uk browser <script.rb> [-p <port>] [--host <addr>] [--pad] [--no-open]` (ブラウザ実行)
    Browser {
        script_path: PathBuf,
        port: Option<u16>,
        host: Option<String>,
        pad: bool,
        open_browser: bool,
    },
    /// `uk export web <out_dir> [scripts...] [--thumb auto|manual|none] [--thumb-frame <N>] [--title <text>] [--base-url <url>] [--description <text>] [--pad] [--release] [--portal-script <path>] [--portal-css <path>]`
    ExportWeb {
        output_dir: PathBuf,
        scripts: Vec<PathBuf>,
        thumb_mode: ThumbMode,
        thumb_frame: u32,
        title: Option<String>,
        base_url: Option<String>,
        description: Option<String>,
        pad: bool,
        release_wasm: bool,
        portal_scripts: Vec<PathBuf>,
        portal_css: Vec<PathBuf>,
    },
    /// `uk encode <image.png> [--id <start_id>] [--tile <WxH>]` (PNGをBase64スプライト記法に変換)
    Encode {
        image_path: PathBuf,
        start_id: i32,
        tile_size: Option<(u16, u16)>,
    },
    /// `uk pack [script.rb] [-o <output>] [--resize-bg] [--max-bg-size <WxH>]` (外部リソースを __END__ に集約して単一 .rb に結合)
    Pack {
        script_path: PathBuf,
        output_path: Option<PathBuf>,
        resize_bg: bool,
        max_bg_size: Option<(u32, u32)>,
    },
    /// `uk unpack [script.rb]` (`__END__` から外部リソース .spr, .map, .sfx を抽出)
    Unpack { script_path: PathBuf },
    /// `uk save-init [script.rb] [--id <id>] [--rotate] [--print]` (セーブデータ設定の初期化・更新)
    SaveInit {
        script_path: Option<PathBuf>,
        save_id: Option<String>,
        rotate: bool,
        print_only: bool,
    },
    /// `uk check [script.rb] [--frames <N>] [--gacha] [--strict] [--stats] [--seeds <spec>] [--jobs <N|auto>] [--no-draw] [--stop-on-event <ev1,ev2,...>] [-q|--quiet] [-a key=val]` (ヘッドレス構文・実行検証)
    Check {
        script_path: PathBuf,
        script_args: Vec<String>,
        named_args: BTreeMap<String, String>,
        frames: u32,
        gacha: bool,
        strict: bool,
        stats: bool,
        no_draw: bool,
        quiet: bool,
        inputs_path: Option<PathBuf>,
        seed: Option<u64>,
        seeds: Option<Vec<u64>>,
        jobs: Option<usize>,
        trace_output: Option<PathBuf>,
        trace_vars: Vec<String>,
        stop_on_event: Vec<String>,
    },
    /// `uk preview spr [script.rb] [target] [-s [out.png]] [--scale N] [--check-only] [-q|--quiet]` / `uk spr ...`
    PreviewSpr {
        script_path: PathBuf,
        target: Option<String>,
        output: Option<OutputTarget>,
        scale: Option<usize>,
        check_only: bool,
        quiet: bool,
    },
    /// `uk preview sfx [script.rb] [target] [-s [out.png]] [--wav [out.wav]] [--no-play] [--watch] [--check-only] [-q|--quiet]` / `uk sfx ...`
    PreviewSfx {
        script_path: Option<PathBuf>,
        target: Option<String>,
        output: Option<OutputTarget>,
        wav_output: Option<OutputTarget>,
        play: Option<bool>,
        watch: bool,
        check_only: bool,
        quiet: bool,
    },
    /// `uk preview map [script.rb] [target] [-s [out.png]] [--scale N] [--grid CxR] [--check-only] [-q|--quiet]` / `uk map ...`
    PreviewMap {
        script_path: PathBuf,
        target: Option<String>,
        output: Option<OutputTarget>,
        scale: Option<usize>,
        grid: Option<(usize, usize)>,
        check_only: bool,
        quiet: bool,
    },
    /// `uk licenses [-o <path>]` (配布用サードパーティライセンス表記の出力)
    Licenses { output_path: Option<PathBuf> },
    /// ヘルプ表示
    Help,
    /// バージョン表示
    Version,
}

impl CliAction {
    /// `uk preview <spr|sfx|map>` / `uk <spr|sfx|map>` がホットリロード付きライブウィンドウモードで起動すべきかを判定する。
    pub fn is_live_preview(&self) -> bool {
        match self {
            Self::PreviewSpr {
                output, check_only, ..
            } => output.is_none() && !*check_only,
            Self::PreviewMap {
                output, check_only, ..
            } => output.is_none() && !*check_only,
            Self::PreviewSfx {
                output,
                wav_output,
                play,
                watch,
                check_only,
                ..
            } => {
                output.is_none()
                    && wav_output.is_none()
                    && !*check_only
                    && *play != Some(false)
                    && !*watch
            }
            _ => false,
        }
    }
}

pub fn print_help() {
    println!(
        "\
uk - Usakame Retro Game Engine CLI

USAGE:
    uk new <dir> [options]              Create a new Usakame game project
        --minimal                       Generate minimal files only (skip AGENTS.md & docs/)
        --split                         Separate resources into game.spr, game.map, game.sfx
        --with-refs                     Extract sample games into refs/examples/ for AI/reference
        -t, --template <name>           Template: default, minimal, split, or examples/<name>
        -p, --prompt <text>             Generate initial game.rb from prompt via LLM API (with auto self-check)
        -m, --model <name>              LLM model name (default: gemini-3.8-flash)
        --api-key <key>                 LLM API key (or set GEMINI_API_KEY / OPENAI_API_KEY / ANTHROPIC_API_KEY)
    uk init [dir] [options]             Initialize Usakame project in current or specified directory
    uk generate <prompt> [-o <file>]    Generate or overwrite script from prompt via LLM API
    uk run [script.rb] [options] [k=v]  Run script natively with live hot-reload (default: game.rb)
        -a, --arg <key[=val]>           Pass runtime argument for arg() / ARGS (val defaults to \"1\")
        -s, --screenshot [out.png|.gif] Auto-save screenshot (PNG) or GIF and exit (auto-numbered if omitted)
        --gif [out.gif]                 Auto-save GIF animation and exit (default: 180 frames = 3s)
        --strip [out.png]               Auto-save labeled filmstrip contact-sheet PNG and exit
        -f, --frames <start..end | N>   Frame count or range for capture (default: 10 PNG, 180 GIF, 120 strip)
        --start-frame <N>               Frame number to start GIF/strip recording from (default: 1)
        --step <N>                      Frame interval for --strip capture (default: 15)
        -g, --gacha, --mash             Enable random button mashing during auto-capture
        --inputs <play.json>            Replay deterministic input sequence from JSON file
        --record [play.json]            Record human gameplay inputs to --inputs-compatible JSON
        --seed <N>                      Fix random seed for deterministic execution
        --trace <trace.json>            Record per-frame inputs, states, and events to JSON
        --trace-vars <v1,v2,...>        Auto-sample global or scene @ivar variables each frame into trace JSON
        --capture-on <ev1,ev2,...>      Auto-save PNG (or --strip) when trace_event(:name) fires (default: 600F max)
        --capture-pad <N>               Pre/post frames around each --capture-on --strip event (default: 2)
    uk preview [kind] [script] [opts]   Live hot-reload asset viewer or headless dump (spr [default], sfx, map)
    uk spr [script.rb] [target] [opts]  Live sprite/anim viewer, or PNG dump with -s (alias: preview spr)
        -s, -o, --output [out.png]      Save labeled PNG and exit (default: screenshots/<stem>_sprites_001.png)
        --scale <N>                     Integer pixel scale (default: 4 overview, 8 single)
        --check-only, --check           Validate sprites without opening window or writing PNG
        -q, --quiet                     Suppress normal summary output (errors/warnings only)
    uk sfx [script.rb] [target] [opts]  Live SFX/MUSIC audition viewer, or PNG/WAV dump (alias: preview sfx)
        -s, -o, --output [out.png]      Save waveform / piano-roll PNG and exit (auto-numbered if omitted)
        --wav [out.wav]                 Export synthesized WAV file(s) and exit (auto-numbered if omitted)
        --no-play                       Headless summary mode without opening window or playing audio
        --play                          Force CLI audio playback even with -s / --wav
        -w, --watch                     Watch file in CLI mode and re-run on changes
        --check-only, --check           Validate audio headlessly (fail on clip/silent, exit 0 if none)
        -q, --quiet                     Suppress normal summary output (errors/warnings only)
    uk map [script.rb] [target] [opts]  Live tilemap/@OBJECTS viewer, or PNG dump with -s (alias: preview map)
        -s, -o, --output [out.png]      Save labeled map PNG and exit (default: screenshots/<stem>_map_001.png)
        --scale <N>                     Integer pixel scale 1..16 (default: auto)
        --grid <CxR>                    Arrange multiple maps in a CxR grid (e.g. 3x2)
        --check-only, --check           Validate maps without opening window or writing PNG
        -q, --quiet                     Suppress normal summary output (errors/warnings only)
    uk edit [script.rb]                 Launch built-in Sprite Editor (default: game.rb; `uk edit spr` also accepted)
    uk examples [dest_dir]              Extract bundled example scripts (default: ./examples)
    uk update-docs [dir]                Update AGENTS.md and docs/ in current or specified directory
    uk check [script.rb] [options] [k=v] Headless syntax and runtime verification (default: game.rb)
        -a, --arg <key[=val]>           Pass runtime argument for arg() / ARGS (val defaults to \"1\")
        -f, --frames <N>                Simulated frame count to verify (default: 60)
        -g, --gacha, --mash             Enable random button mashing (d-pad & action keys)
        --strict                        Treat [WARNING] diagnostics as failure (exit 1)
        --stats                         Print gameplay metrics, activity stats, and hook results
        --inputs <play.json>            Replay deterministic input sequence from JSON file
        --seed <N>                      Fix random seed for deterministic verification
        --seeds <spec>                  Run batch simulation across multiple seeds (e.g. 1..20, 1..=20, 1,2,5)
        -j, --jobs <N|auto>             Number of parallel worker threads for --seeds (default: 1)
        --no-draw                       Skip draw() calls in headless loop for fast logic simulation
        --trace <trace.json>            Record per-frame inputs, states, and events to JSON
        --trace-vars <v1,v2,...>        Auto-sample global or scene @ivar variables each frame into trace JSON
        --stop-on-event <ev1,ev2,...>   Stop current run/seed early when trace_event(:name) fires
        -q, --quiet                     Suppress per-seed progress lines on stderr during --seeds
        --capture-on <ev1,ev2,...>      Auto-save PNG (or --strip) when trace_event(:name) fires (default: 600F max)
    uk build [script.rb] [-o <output>]  Build a standalone single binary from script
    uk browser [script.rb|dir] [options] Run script or exported static dir in browser
        -p, --port <port>               Port to bind HTTP server (default: 8080..8099)
        --host <addr>                   Bind address (e.g. 0.0.0.0 for LAN mobile testing)
        --pad                           Enable on-screen virtual gamepad (?pad=1)
        --no-open                       Do not automatically open the browser
    uk export web <dir> [scripts...]    Export standalone static HTML/WASM site (single or portal)
        --thumb <auto|manual|none>      Thumbnail mode (default: auto; prefers <name>.png if present)
        --thumb-frame <N>               Frame to capture for auto thumbnails (default: 60)
        --title <text>                  Portal page title for multi-game export (default: Usakame Games)
        --base-url <url>                Public site base URL for absolute OGP/canonical URLs (env: UK_EXPORT_BASE_URL)
        --description <text>            Site/game description for OGP and meta tags
        --pad                           Enable on-screen virtual gamepad by default
        --release                       Prefer/build release uk.wasm for smaller download size
        --portal-script <path>          Copy JS file and inject <script> into multi-game portal (repeatable)
        --portal-css <path>             Copy CSS file and inject <link> into multi-game portal (repeatable)
    uk pack [script.rb] [options]       Pack external resources into single standalone script
        -o, --output <out.rb>           Write packed script to specified output path
        --resize-bg                     Resize external @BG images to fit virtual resolution before Base64 inline
        --max-bg-size <WxH>             Max dimensions for resized @BG images (e.g. 256x256, implies --resize-bg)
    uk unpack [script.rb]               Unpack resources from script into .spr, .map, .sfx files
    uk save-init [script.rb] [options]  Initialize or rotate save_id / save_salt in config(...)
        --id <save_id>                  Specify custom save_id
        --rotate, --reset-salt          Generate a new random save_salt even if already set
        --print                         Print config(save_id:, save_salt:) snippet without modifying files
    uk encode <file> [--id <id>]        Encode PNG image/sheet or WAV/OGG audio into Base64 for script
    uk licenses [-o <path>]             Print or write runtime THIRD_PARTY_NOTICES.txt for distribution
    uk --help, -h                       Show this help message
    uk --version, -V                    Show version information"
    );
}

pub fn version_string() -> String {
    let version = env!("CARGO_PKG_VERSION");
    let hash = option_env!("UK_COMMIT_HASH");
    let date = option_env!("UK_COMMIT_DATE");

    match (hash, date) {
        (Some(h), Some(d)) if !h.is_empty() && !d.is_empty() => {
            format!("uk {} ({} {})", version, h, d)
        }
        (Some(h), _) if !h.is_empty() => {
            format!("uk {} ({})", version, h)
        }
        _ => {
            format!("uk {}", version)
        }
    }
}

pub fn print_version() {
    println!("{}", version_string());
}

/// コマンドライン引数および自身のバイナリ末尾バンドル状態から実行アクションを決定する。
pub fn parse_cli_args<I>(args: I) -> Result<CliAction, String>
where
    I: IntoIterator<Item = String>,
{
    let args_vec: Vec<String> = args.into_iter().collect();
    let rest = if args_vec.len() > 1 {
        &args_vec[1..]
    } else {
        &[]
    };

    // 引数なしで起動された場合、まず自身にバンドルが結合されているか（`uk build` 生成バイナリか）を確認
    if rest.is_empty() {
        if let Some((tail_data, mrb_bytes)) = read_bundle_from_current_exe() {
            let exe_title = std::env::current_exe()
                .ok()
                .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "Usakame Game".to_string());
            return Ok(CliAction::RunEmbedded {
                tail_data,
                mrb_bytes,
                title: exe_title,
            });
        }

        let default_script = PathBuf::from("game.rb");
        if default_script.exists() {
            return Ok(CliAction::Run {
                script_path: default_script,
                script_args: Vec::new(),
                named_args: BTreeMap::new(),
                screenshot_output: None,
                screenshot_gif: false,
                screenshot_strip: false,
                screenshot_frames: 10,
                start_frame: 1,
                strip_step: 15,
                gacha: false,
                inputs_path: None,
                record_output: None,
                seed: None,
                trace_output: None,
                trace_vars: Vec::new(),
                capture_on: Vec::new(),
                capture_pad: 2,
            });
        }

        return Ok(CliAction::Help);
    }

    match rest[0].as_str() {
        "help" | "--help" | "-h" => Ok(CliAction::Help),
        "version" | "--version" | "-V" => Ok(CliAction::Version),
        "new" => parse_new_args(&rest[1..], false),
        "init" => parse_new_args(&rest[1..], true),
        "generate" | "gen" => parse_generate_args(&rest[1..]),
        "examples" | "copy_examples" => {
            let dest_dir = rest
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("examples"));
            Ok(CliAction::Examples { dest_dir })
        }
        "update-docs" | "update_docs" => {
            let dir = rest
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            Ok(CliAction::UpdateDocs { dir })
        }
        "save-init" | "save_init" => parse_save_init_args(&rest[1..]),
        "edit" => parse_edit_args(&rest[1..]),
        "preview" => parse_preview_args(&rest[1..]),
        "spr" => parse_preview_spr_args(&rest[1..]),
        "sfx" => parse_preview_sfx_args(&rest[1..]),
        "map" => parse_preview_map_args(&rest[1..]),
        "run" => parse_run_args(&rest[1..]),
        "check" => parse_check_args(&rest[1..]),
        "build" => {
            let mut script_path: Option<PathBuf> = None;
            let mut output_path: Option<PathBuf> = None;
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "-o" | "--output" => {
                        i += 1;
                        let out = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for -o / --output".to_string())?;
                        output_path = Some(PathBuf::from(out));
                    }
                    arg if arg.starts_with('-') => {
                        return Err(format!("Unknown option for `uk build`: {}", arg));
                    }
                    arg => {
                        if script_path.is_none() {
                            script_path = Some(PathBuf::from(arg));
                        } else {
                            return Err(format!("Unexpected extra argument: {}", arg));
                        }
                    }
                }
                i += 1;
            }
            Ok(CliAction::Build {
                script_path: script_path.unwrap_or_else(|| PathBuf::from("game.rb")),
                output_path,
            })
        }
        "browser" => {
            let mut script_path: Option<PathBuf> = None;
            let mut port: Option<u16> = None;
            let mut host: Option<String> = None;
            let mut pad = false;
            let mut open_browser = true;
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "-p" | "--port" => {
                        i += 1;
                        let p_str = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for -p / --port".to_string())?;
                        let p = p_str
                            .parse::<u16>()
                            .map_err(|_| format!("Invalid port number: {}", p_str))?;
                        port = Some(p);
                    }
                    "--host" => {
                        i += 1;
                        let h_str = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for --host".to_string())?;
                        if h_str.trim().is_empty() {
                            return Err("Host address cannot be empty".to_string());
                        }
                        host = Some(h_str.clone());
                    }
                    "--pad" => {
                        pad = true;
                    }
                    "--no-open" => {
                        open_browser = false;
                    }
                    arg if arg.starts_with('-') => {
                        return Err(format!("Unknown option for `uk browser`: {}", arg));
                    }
                    arg => {
                        if script_path.is_none() {
                            script_path = Some(PathBuf::from(arg));
                        } else {
                            return Err(format!("Unexpected extra argument: {}", arg));
                        }
                    }
                }
                i += 1;
            }
            Ok(CliAction::Browser {
                script_path: script_path.unwrap_or_else(|| PathBuf::from("game.rb")),
                port,
                host,
                pad,
                open_browser,
            })
        }
        "export" => {
            let target = rest.get(1).map(|s| s.as_str()).unwrap_or("");
            if target != "web" {
                return Err(
                    "Usage: uk export web <out_dir> [script1.rb ...] [--thumb auto|manual|none] [--thumb-frame <N>] [--title <text>] [--base-url <url>] [--description <text>] [--pad] [--release] [--portal-script <path>] [--portal-css <path>]"
                        .to_string(),
                );
            }
            let mut output_dir: Option<PathBuf> = None;
            let mut scripts: Vec<PathBuf> = Vec::new();
            let mut thumb_mode = ThumbMode::Auto;
            let mut thumb_frame: u32 = 60;
            let mut title: Option<String> = None;
            let mut base_url: Option<String> = None;
            let mut description: Option<String> = None;
            let mut pad = false;
            let mut release_wasm = false;
            let mut portal_scripts: Vec<PathBuf> = Vec::new();
            let mut portal_css: Vec<PathBuf> = Vec::new();
            let mut i = 2;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--thumb" => {
                        i += 1;
                        let val = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for --thumb".to_string())?;
                        thumb_mode = match val.to_ascii_lowercase().as_str() {
                            "auto" => ThumbMode::Auto,
                            "manual" => ThumbMode::Manual,
                            "none" => ThumbMode::None,
                            _ => {
                                return Err(format!(
                                    "Invalid --thumb mode `{}` (expected auto, manual, or none)",
                                    val
                                ));
                            }
                        };
                    }
                    "--thumb-frame" => {
                        i += 1;
                        let f_str = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for --thumb-frame".to_string())?;
                        thumb_frame = f_str
                            .parse::<u32>()
                            .map_err(|_| format!("Invalid --thumb-frame value: {}", f_str))?;
                    }
                    "--title" => {
                        i += 1;
                        let t_str = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for --title".to_string())?;
                        title = Some(t_str.clone());
                    }
                    "--base-url" => {
                        i += 1;
                        let u_str = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for --base-url".to_string())?;
                        base_url = Some(u_str.clone());
                    }
                    "--description" => {
                        i += 1;
                        let d_str = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for --description".to_string())?;
                        description = Some(d_str.clone());
                    }
                    "--pad" => {
                        pad = true;
                    }
                    "--release" => {
                        release_wasm = true;
                    }
                    "--portal-script" => {
                        i += 1;
                        let p_str = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for --portal-script".to_string())?;
                        portal_scripts.push(PathBuf::from(p_str));
                    }
                    "--portal-css" => {
                        i += 1;
                        let p_str = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for --portal-css".to_string())?;
                        portal_css.push(PathBuf::from(p_str));
                    }
                    arg if arg.starts_with('-') => {
                        return Err(format!("Unknown option for `uk export web`: {}", arg));
                    }
                    arg => {
                        if output_dir.is_none() {
                            output_dir = Some(PathBuf::from(arg));
                        } else {
                            scripts.push(PathBuf::from(arg));
                        }
                    }
                }
                i += 1;
            }
            let out_dir = output_dir.ok_or_else(|| {
                "Missing output directory for `uk export web <out_dir> [scripts...]`".to_string()
            })?;
            Ok(CliAction::ExportWeb {
                output_dir: out_dir,
                scripts,
                thumb_mode,
                thumb_frame,
                title,
                base_url,
                description,
                pad,
                release_wasm,
                portal_scripts,
                portal_css,
            })
        }
        "encode" | "import" => {
            let mut image_path: Option<PathBuf> = None;
            let mut start_id: i32 = 0;
            let mut tile_size: Option<(u16, u16)> = None;
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--id" | "-i" => {
                        i += 1;
                        let id_str = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for --id".to_string())?;
                        start_id = id_str
                            .parse::<i32>()
                            .map_err(|_| format!("Invalid sprite ID: {}", id_str))?;
                    }
                    "--tile" | "-t" => {
                        i += 1;
                        let t_str = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for --tile".to_string())?;
                        let lower = t_str.to_ascii_lowercase();
                        let (w_s, h_s) = lower
                            .split_once('x')
                            .ok_or_else(|| format!("Invalid tile size `{}` (expected WxH, e.g. 16x16)", t_str))?;
                        let tw = w_s
                            .parse::<u16>()
                            .map_err(|_| format!("Invalid tile width in `{}`", t_str))?;
                        let th = h_s
                            .parse::<u16>()
                            .map_err(|_| format!("Invalid tile height in `{}`", t_str))?;
                        tile_size = Some((tw, th));
                    }
                    arg if arg.starts_with('-') => {
                        return Err(format!("Unknown option for `uk encode`: {}", arg));
                    }
                    arg => {
                        if image_path.is_none() {
                            image_path = Some(PathBuf::from(arg));
                        } else {
                            return Err(format!("Unexpected extra argument: {}", arg));
                        }
                    }
                }
                i += 1;
            }
            let image_path = image_path
                .ok_or_else(|| "Missing PNG file path. Usage: `uk encode <image.png> [--id 0]`".to_string())?;
            Ok(CliAction::Encode {
                image_path,
                start_id,
                tile_size,
            })
        }
        "pack" => {
            let mut script_path: Option<PathBuf> = None;
            let mut output_path: Option<PathBuf> = None;
            let mut resize_bg = false;
            let mut max_bg_size: Option<(u32, u32)> = None;
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "-o" | "--output" => {
                        i += 1;
                        let out = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for -o / --output".to_string())?;
                        output_path = Some(PathBuf::from(out));
                    }
                    "--resize-bg" => {
                        resize_bg = true;
                    }
                    "--max-bg-size" => {
                        i += 1;
                        let spec = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for --max-bg-size".to_string())?;
                        max_bg_size = Some(parse_pack_bg_size(spec)?);
                        resize_bg = true;
                    }
                    arg if arg.starts_with("--max-bg-size=") => {
                        let spec = &arg["--max-bg-size=".len()..];
                        max_bg_size = Some(parse_pack_bg_size(spec)?);
                        resize_bg = true;
                    }
                    arg if arg.starts_with('-') => {
                        return Err(format!("Unknown option for `uk pack`: {}", arg));
                    }
                    arg => {
                        if script_path.is_none() {
                            script_path = Some(PathBuf::from(arg));
                        } else {
                            return Err(format!("Unexpected extra argument: {}", arg));
                        }
                    }
                }
                i += 1;
            }
            Ok(CliAction::Pack {
                script_path: script_path.unwrap_or_else(|| PathBuf::from("game.rb")),
                output_path,
                resize_bg,
                max_bg_size,
            })
        }
        "unpack" => {
            let script_path = rest
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("game.rb"));
            Ok(CliAction::Unpack { script_path })
        }
        "licenses" => {
            let mut output_path: Option<PathBuf> = None;
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "-o" | "--output" => {
                        i += 1;
                        let out = rest
                            .get(i)
                            .ok_or_else(|| "Missing argument for -o / --output".to_string())?;
                        output_path = Some(PathBuf::from(out));
                    }
                    arg if arg.starts_with('-') => {
                        return Err(format!("Unknown option for `uk licenses`: {}", arg));
                    }
                    arg => {
                        if output_path.is_none() {
                            output_path = Some(PathBuf::from(arg));
                        } else {
                            return Err(format!("Unexpected extra argument: {}", arg));
                        }
                    }
                }
                i += 1;
            }
            Ok(CliAction::Licenses { output_path })
        }
        other => {
            // `uk game.rb` のように直接 .rb ファイルが渡された場合も `uk run` として扱う
            let candidate = PathBuf::from(other);
            if other.ends_with(".rb") || candidate.exists() {
                parse_run_args(rest)
            } else {
                Err(format!(
                    "Unknown command `{}`. Run `uk --help` for usage.",
                    other
                ))
            }
        }
    }
}

fn parse_new_args(args: &[String], is_init: bool) -> Result<CliAction, String> {
    let mut project_dir: Option<PathBuf> = None;
    let mut minimal = false;
    let mut split = false;
    let mut with_refs = false;
    let mut template = "default".to_string();
    let mut prompt: Option<String> = None;
    let mut model: Option<String> = None;
    let mut api_key: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--minimal" | "--no-ai" => {
                minimal = true;
            }
            "--split" => {
                split = true;
            }
            "--with-refs" | "--refs" => {
                with_refs = true;
            }
            "-t" | "--template" => {
                i += 1;
                let t = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for -t / --template".to_string())?;
                template = t.to_string();
                if template == "split" {
                    split = true;
                }
            }
            "-p" | "--prompt" => {
                i += 1;
                let p = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for -p / --prompt".to_string())?;
                prompt = Some(p.to_string());
            }
            "-m" | "--model" => {
                i += 1;
                let m = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for -m / --model".to_string())?;
                model = Some(m.to_string());
            }
            "--api-key" => {
                i += 1;
                let k = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for --api-key".to_string())?;
                api_key = Some(k.to_string());
            }
            arg if arg.starts_with('-') => {
                return Err(format!("Unknown option for `uk new`: {}", arg));
            }
            arg => {
                if project_dir.is_none() {
                    project_dir = Some(PathBuf::from(arg));
                } else {
                    return Err(format!("Unexpected extra argument for `uk new`: {}", arg));
                }
            }
        }
        i += 1;
    }

    let project_dir = match project_dir {
        Some(d) => d,
        None if is_init => PathBuf::from("."),
        None => {
            return Err(
                "Missing project directory. Usage: `uk new <project_dir> [--minimal] [--split] [--with-refs] [-p <prompt>]`"
                    .to_string(),
            );
        }
    };

    Ok(CliAction::New(NewProjectOptions {
        project_dir,
        minimal,
        split,
        with_refs,
        template,
        prompt,
        model,
        api_key,
    }))
}

fn parse_generate_args(args: &[String]) -> Result<CliAction, String> {
    let mut prompt: Option<String> = None;
    let mut output_path: Option<PathBuf> = None;
    let mut model: Option<String> = None;
    let mut api_key: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                i += 1;
                let out = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for -o / --output".to_string())?;
                output_path = Some(PathBuf::from(out));
            }
            "-p" | "--prompt" => {
                i += 1;
                let p = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for -p / --prompt".to_string())?;
                prompt = Some(p.to_string());
            }
            "-m" | "--model" => {
                i += 1;
                let m = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for -m / --model".to_string())?;
                model = Some(m.to_string());
            }
            "--api-key" => {
                i += 1;
                let k = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for --api-key".to_string())?;
                api_key = Some(k.to_string());
            }
            arg if arg.starts_with('-') => {
                return Err(format!("Unknown option for `uk generate`: {}", arg));
            }
            arg => {
                if prompt.is_none() {
                    prompt = Some(arg.to_string());
                } else {
                    return Err(format!("Unexpected extra argument for `uk generate`: {}", arg));
                }
            }
        }
        i += 1;
    }

    let prompt = prompt.ok_or_else(|| {
        "Missing prompt. Usage: `uk generate \"<prompt>\" [-o <script.rb>] [--model <model>]`".to_string()
    })?;

    Ok(CliAction::Generate {
        prompt,
        output_path,
        model,
        api_key,
    })
}

fn parse_edit_args(args: &[String]) -> Result<CliAction, String> {
    let mut kind_specified = false;
    let mut target_path: Option<PathBuf> = None;

    for arg in args {
        match arg.as_str() {
            "--spr" | "--sprite" => {
                kind_specified = true;
            }
            "--map" | "--tilemap" | "--all" | "-a" => {
                return Err(
                    "Built-in Tilemap Editor was removed in v1.0. Use `uk preview map <script.rb>` (or `uk map <script.rb>`) for live tilemap preview, and `uk edit <script.rb>` for the Sprite Editor."
                        .to_string(),
                );
            }
            s if s.starts_with('-') => {
                return Err(format!("Unknown option for `uk edit`: {}", s));
            }
            s => {
                let lower = s.to_ascii_lowercase();
                if !kind_specified && target_path.is_none() {
                    match lower.as_str() {
                        "spr" | "sprite" | "sprites" => {
                            kind_specified = true;
                            continue;
                        }
                        "map" | "tilemap" | "all" | "both" => {
                            return Err(
                                "Built-in Tilemap Editor was removed in v1.0. Use `uk preview map <script.rb>` (or `uk map <script.rb>`) for live tilemap preview, and `uk edit <script.rb>` for the Sprite Editor."
                                    .to_string(),
                            );
                        }
                        _ => {}
                    }
                }
                if target_path.is_none() {
                    target_path = Some(PathBuf::from(s));
                } else {
                    return Err(format!("Unexpected extra argument for `uk edit`: {}", s));
                }
            }
        }
    }

    Ok(CliAction::Edit {
        target_path: target_path.unwrap_or_else(|| PathBuf::from("game.rb")),
    })
}

fn has_source_or_resource_extension(tok: &str) -> bool {
    let lower = tok.trim().to_ascii_lowercase();
    lower.ends_with(".rb")
        || lower.ends_with(".mrb")
        || lower.ends_with(".spr")
        || lower.ends_with(".map")
        || lower.ends_with(".sfx")
        || lower.ends_with(".res")
        || lower.ends_with(".txt")
}

/// `-s` / `-o` / `--output` / `--wav` / `--gif` の直後トークンが
/// 出力ファイルパスではなくオプション・シンボル・ソースファイル・ターゲット指定であるか判定する。
fn should_treat_output_arg_as_omitted(
    tok: &str,
    is_preview_target_context: bool,
    is_sfx_context: bool,
) -> bool {
    let trimmed = tok.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.starts_with('-') {
        return true;
    }
    if trimmed.starts_with(':') {
        return true;
    }
    if has_source_or_resource_extension(trimmed) {
        return true;
    }
    let lower_trimmed = trimmed.to_ascii_lowercase();
    let has_media_ext = lower_trimmed.ends_with(".png")
        || lower_trimmed.ends_with(".gif")
        || lower_trimmed.ends_with(".wav")
        || lower_trimmed.ends_with(".json");
    if !has_media_ext
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && crate::try_parse_positional_kv(trimmed).is_some()
    {
        return true;
    }
    if is_preview_target_context {
        if trimmed.starts_with('#') || trimmed.parse::<i32>().is_ok() {
            return true;
        }
        if !trimmed.is_ascii()
            && !trimmed.contains('/')
            && !trimmed.contains('\\')
            && !trimmed.contains('.')
        {
            return true;
        }
    }
    if is_sfx_context {
        let lower = trimmed.to_ascii_lowercase();
        let is_explicit_media_or_dir = lower.ends_with(".png")
            || lower.ends_with(".wav")
            || trimmed.ends_with('/')
            || trimmed.ends_with('\\')
            || Path::new(trimmed).is_dir();
        if !is_explicit_media_or_dir
            && (lower.contains("wave:")
                || lower.contains("wave=")
                || lower.contains("freq:")
                || lower.contains("dur:")
                || lower.starts_with("ch0")
                || crate::sound::is_builtin_preset(&crate::sound::SoundKey::normalize_name(
                    trimmed,
                )))
        {
            return true;
        }
    }
    false
}

#[derive(Default)]
struct ReplayTraceCliOpts {
    inputs_path: Option<PathBuf>,
    seed: Option<u64>,
    trace_output: Option<PathBuf>,
    trace_vars: Vec<String>,
}

fn parse_trace_vars_spec(spec: &str, out: &mut Vec<String>) -> Result<(), String> {
    let mut added = 0usize;
    for raw in spec.split(',') {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let normalized = if trimmed.starts_with('$') || trimmed.starts_with('@') {
            trimmed.to_string()
        } else {
            format!("${}", trimmed)
        };
        if !out.contains(&normalized) {
            out.push(normalized);
        }
        added += 1;
    }
    if added == 0 {
        return Err("Missing variable names for --trace-vars".to_string());
    }
    Ok(())
}

fn try_parse_replay_trace_opt(
    args: &[String],
    i: &mut usize,
    opts: &mut ReplayTraceCliOpts,
) -> Result<bool, String> {
    let arg = args[*i].as_str();
    if arg == "--inputs" {
        *i += 1;
        let p = args
            .get(*i)
            .ok_or_else(|| "Missing path for --inputs".to_string())?;
        opts.inputs_path = Some(PathBuf::from(p));
        return Ok(true);
    }
    if let Some(p) = arg.strip_prefix("--inputs=") {
        if p.is_empty() {
            return Err("Missing path for --inputs=".to_string());
        }
        opts.inputs_path = Some(PathBuf::from(p));
        return Ok(true);
    }
    if arg == "--seed" {
        *i += 1;
        let s = args
            .get(*i)
            .ok_or_else(|| "Missing value for --seed".to_string())?;
        let val = s
            .parse::<u64>()
            .map_err(|_| format!("Invalid seed value: {}", s))?;
        opts.seed = Some(val);
        return Ok(true);
    }
    if let Some(s) = arg.strip_prefix("--seed=") {
        let val = s
            .parse::<u64>()
            .map_err(|_| format!("Invalid seed value: {}", s))?;
        opts.seed = Some(val);
        return Ok(true);
    }
    if arg == "--trace" {
        *i += 1;
        let p = args
            .get(*i)
            .ok_or_else(|| "Missing path for --trace".to_string())?;
        opts.trace_output = Some(PathBuf::from(p));
        return Ok(true);
    }
    if let Some(p) = arg.strip_prefix("--trace=") {
        if p.is_empty() {
            return Err("Missing path for --trace=".to_string());
        }
        opts.trace_output = Some(PathBuf::from(p));
        return Ok(true);
    }
    if arg == "--trace-vars" {
        *i += 1;
        let spec = args
            .get(*i)
            .ok_or_else(|| "Missing variable list for --trace-vars".to_string())?;
        parse_trace_vars_spec(spec, &mut opts.trace_vars)?;
        return Ok(true);
    }
    if let Some(spec) = arg.strip_prefix("--trace-vars=") {
        parse_trace_vars_spec(spec, &mut opts.trace_vars)?;
        return Ok(true);
    }
    Ok(false)
}

fn parse_frames_spec(spec: &str) -> Result<(Option<u32>, u32), String> {
    if let Some((start_str, end_str)) = spec.split_once("..=").or_else(|| spec.split_once("..")) {
        let start = start_str
            .trim()
            .parse::<u32>()
            .map_err(|_| format!("Invalid start frame in range: {}", spec))?;
        let end = end_str
            .trim()
            .parse::<u32>()
            .map_err(|_| format!("Invalid end frame in range: {}", spec))?;
        if start == 0 || end < start {
            return Err(format!(
                "Invalid frame range '{}' (expected 1 <= start <= end)",
                spec
            ));
        }
        Ok((Some(start), end - start + 1))
    } else {
        let parsed = spec
            .trim()
            .parse::<u32>()
            .map_err(|_| format!("Invalid frame count: {}", spec))?;
        Ok((None, parsed.max(1)))
    }
}

fn parse_event_list_spec(spec: &str, flag_name: &str, out: &mut Vec<String>) -> Result<(), String> {
    let mut added = 0usize;
    for raw in spec.split(',') {
        let norm = raw.trim().trim_start_matches(':').trim();
        if norm.is_empty() {
            continue;
        }
        if !out.iter().any(|existing| existing == norm) {
            out.push(norm.to_string());
        }
        added += 1;
    }
    if added == 0 {
        return Err(format!("Empty event list for {}", flag_name));
    }
    Ok(())
}

fn parse_capture_on_spec(spec: &str, out: &mut Vec<String>) -> Result<(), String> {
    parse_event_list_spec(spec, "--capture-on", out)
}

fn parse_run_args(args: &[String]) -> Result<CliAction, String> {
    let mut script_path: Option<PathBuf> = None;
    let mut script_args = Vec::new();
    let mut named_args = BTreeMap::new();
    let mut screenshot_output: Option<OutputTarget> = None;
    let mut screenshot_gif: bool = false;
    let mut screenshot_strip: bool = false;
    let mut frames_opt: Option<u32> = None;
    let mut start_frame: u32 = 1;
    let mut strip_step: u32 = 15;
    let mut gacha: bool = false;
    let mut record_output: Option<OutputTarget> = None;
    let mut replay_opts = ReplayTraceCliOpts::default();
    let mut capture_on: Vec<String> = Vec::new();
    let mut capture_pad: u32 = 2;

    let mut i = 0;
    while i < args.len() {
        if try_parse_replay_trace_opt(args, &mut i, &mut replay_opts)? {
            i += 1;
            continue;
        }
        match args[i].as_str() {
            "-a" | "--arg" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for -a / --arg".to_string())?;
                let (k, v) = crate::parse_cli_kv_flag(spec)?;
                named_args.insert(k, v);
            }
            arg if arg.starts_with("--arg=") || arg.starts_with("-a=") => {
                let (_, spec) = arg.split_once('=').unwrap();
                let (k, v) = crate::parse_cli_kv_flag(spec)?;
                named_args.insert(k, v);
            }
            "--screenshot" | "-s" => {
                if let Some(next) = args.get(i + 1)
                    && !should_treat_output_arg_as_omitted(next, false, false)
                {
                    i += 1;
                    let p = PathBuf::from(next);
                    let is_gif_ext = p
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("gif"))
                        .unwrap_or(false);
                    screenshot_output = Some(OutputTarget::Path(p));
                    screenshot_gif = is_gif_ext;
                    screenshot_strip = false;
                } else {
                    screenshot_output = Some(OutputTarget::Auto);
                    screenshot_gif = false;
                    screenshot_strip = false;
                }
            }
            "--gif" => {
                if let Some(next) = args.get(i + 1)
                    && !should_treat_output_arg_as_omitted(next, false, false)
                {
                    i += 1;
                    let mut p = PathBuf::from(next);
                    let is_dir_like =
                        next.ends_with('/') || next.ends_with('\\') || p.is_dir();
                    if !is_dir_like && p.extension().is_none() {
                        p.set_extension("gif");
                    }
                    screenshot_output = Some(OutputTarget::Path(p));
                    screenshot_gif = true;
                    screenshot_strip = false;
                } else {
                    screenshot_output = Some(OutputTarget::Auto);
                    screenshot_gif = true;
                    screenshot_strip = false;
                }
            }
            "--strip" => {
                if let Some(next) = args.get(i + 1)
                    && !should_treat_output_arg_as_omitted(next, false, false)
                {
                    i += 1;
                    let mut p = PathBuf::from(next);
                    let is_dir_like =
                        next.ends_with('/') || next.ends_with('\\') || p.is_dir();
                    if !is_dir_like && p.extension().is_none() {
                        p.set_extension("png");
                    }
                    screenshot_output = Some(OutputTarget::Path(p));
                } else {
                    screenshot_output = Some(OutputTarget::Auto);
                }
                screenshot_gif = false;
                screenshot_strip = true;
            }
            "-f" | "--frames" | "--screenshot-frames" | "--gif-frames" => {
                i += 1;
                let f = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for --frames".to_string())?;
                let (range_start, count) = parse_frames_spec(f)?;
                if let Some(s) = range_start {
                    start_frame = s;
                }
                frames_opt = Some(count);
            }
            "--start-frame" | "--skip-frames" => {
                i += 1;
                let f = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for --start-frame".to_string())?;
                let parsed = f
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid start frame: {}", f))?;
                start_frame = parsed.max(1);
            }
            "--step" => {
                i += 1;
                let s = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for --step".to_string())?;
                let parsed = s
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid step interval: {}", s))?;
                if parsed == 0 {
                    return Err("Step interval must be >= 1".to_string());
                }
                strip_step = parsed;
            }
            "-g" | "--gacha" | "--mash" | "--fuzz" => {
                gacha = true;
            }
            "--capture-on" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for --capture-on".to_string())?;
                parse_capture_on_spec(spec, &mut capture_on)?;
            }
            arg if arg.starts_with("--capture-on=") => {
                let spec = &arg["--capture-on=".len()..];
                parse_capture_on_spec(spec, &mut capture_on)?;
            }
            "--capture-pad" => {
                i += 1;
                let s = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for --capture-pad".to_string())?;
                capture_pad = s
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --capture-pad frame count: {}", s))?;
            }
            arg if arg.starts_with("--capture-pad=") => {
                let s = &arg["--capture-pad=".len()..];
                capture_pad = s
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --capture-pad frame count: {}", s))?;
            }
            "--record" => {
                if let Some(next) = args.get(i + 1)
                    && !should_treat_output_arg_as_omitted(next, false, false)
                {
                    i += 1;
                    let mut p = PathBuf::from(next);
                    let is_dir_like =
                        next.ends_with('/') || next.ends_with('\\') || p.is_dir();
                    if !is_dir_like && p.extension().is_none() {
                        p.set_extension("json");
                    }
                    record_output = Some(OutputTarget::Path(p));
                } else {
                    record_output = Some(OutputTarget::Auto);
                }
            }
            arg if arg.starts_with("--record=") => {
                let val = &arg["--record=".len()..];
                if val.is_empty() {
                    record_output = Some(OutputTarget::Auto);
                } else {
                    let mut p = PathBuf::from(val);
                    let is_dir_like =
                        val.ends_with('/') || val.ends_with('\\') || p.is_dir();
                    if !is_dir_like && p.extension().is_none() {
                        p.set_extension("json");
                    }
                    record_output = Some(OutputTarget::Path(p));
                }
            }
            "--" => {
                i += 1;
                while i < args.len() {
                    if let Some((k, v)) = crate::try_parse_positional_kv(&args[i]) {
                        named_args.insert(k, v);
                    }
                    script_args.push(args[i].clone());
                    i += 1;
                }
                break;
            }
            arg if arg.starts_with('-') => {
                return Err(format!("Unknown option for `uk run`: {}", arg));
            }
            arg => {
                if script_path.is_none() {
                    if !has_source_or_resource_extension(arg)
                        && !Path::new(arg).exists()
                        && let Some((k, v)) = crate::try_parse_positional_kv(arg)
                    {
                        script_path = Some(PathBuf::from("game.rb"));
                        script_args.push(arg.to_string());
                        named_args.insert(k, v);
                    } else {
                        script_path = Some(PathBuf::from(arg));
                    }
                } else {
                    script_args.push(arg.to_string());
                    if let Some((k, v)) = crate::try_parse_positional_kv(arg) {
                        named_args.insert(k, v);
                    }
                }
            }
        }
        i += 1;
    }

    if replay_opts.inputs_path.is_some() && record_output.is_some() {
        return Err("Cannot specify both --inputs and --record".to_string());
    }

    let script_path = script_path.unwrap_or_else(|| PathBuf::from("game.rb"));

    let screenshot_frames = frames_opt.unwrap_or(if screenshot_gif {
        180
    } else if !capture_on.is_empty() {
        600
    } else if screenshot_strip {
        120
    } else {
        10
    });

    Ok(CliAction::Run {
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
        inputs_path: replay_opts.inputs_path,
        record_output,
        seed: replay_opts.seed,
        trace_output: replay_opts.trace_output,
        trace_vars: replay_opts.trace_vars,
        capture_on,
        capture_pad,
    })
}

/// `--seeds <spec>` をパースする。`1..20` / `1..=20`（両端含む範囲指定）および `1,2,5`（カンマ区切り）に対応。
pub fn parse_seeds_spec(spec: &str) -> Result<Vec<u64>, String> {
    const MAX_SEEDS_COUNT: usize = 10_000;
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Empty seed specification for --seeds".to_string());
    }
    let mut seeds = Vec::new();
    for raw_part in trimmed.split(',') {
        let part = raw_part.trim();
        if part.is_empty() {
            return Err(format!("Invalid seed specification '{}': empty item", spec));
        }
        if let Some((start_str, end_str)) = part.split_once("..=").or_else(|| part.split_once(".."))
        {
            let start = start_str
                .trim()
                .parse::<u64>()
                .map_err(|_| format!("Invalid start seed in '{}'", spec))?;
            let end = end_str
                .trim()
                .parse::<u64>()
                .map_err(|_| format!("Invalid end seed in '{}'", spec))?;
            if end < start {
                return Err(format!(
                    "Invalid seed range '{}' (expected start <= end)",
                    part
                ));
            }
            let count = (end - start).saturating_add(1);
            if count as usize > MAX_SEEDS_COUNT || seeds.len().saturating_add(count as usize) > MAX_SEEDS_COUNT {
                return Err(format!(
                    "Seed range '{}' exceeds maximum allowed count ({})",
                    spec, MAX_SEEDS_COUNT
                ));
            }
            for s in start..=end {
                seeds.push(s);
            }
        } else {
            let val = part
                .parse::<u64>()
                .map_err(|_| format!("Invalid seed value '{}' in --seeds", part))?;
            if seeds.len() >= MAX_SEEDS_COUNT {
                return Err(format!(
                    "Seed list '{}' exceeds maximum allowed count ({})",
                    spec, MAX_SEEDS_COUNT
                ));
            }
            seeds.push(val);
        }
    }
    if seeds.is_empty() {
        return Err(format!("No seeds specified in '{}'", spec));
    }
    Ok(seeds)
}

fn parse_jobs_value(raw: &str) -> Result<usize, String> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("auto") {
        return Ok(std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .max(1));
    }
    match trimmed.parse::<usize>() {
        Ok(n) if n >= 1 => Ok(n),
        _ => Err(format!(
            "Invalid --jobs value '{}': expected a positive integer (>= 1) or 'auto'",
            raw
        )),
    }
}

fn parse_check_args(args: &[String]) -> Result<CliAction, String> {
    let mut script_path: Option<PathBuf> = None;
    let mut script_args = Vec::new();
    let mut named_args = BTreeMap::new();
    let mut frames: u32 = 60;
    let mut gacha: bool = false;
    let mut strict: bool = false;
    let mut stats: bool = false;
    let mut no_draw: bool = false;
    let mut quiet: bool = false;
    let mut seeds: Option<Vec<u64>> = None;
    let mut jobs: Option<usize> = None;
    let mut stop_on_event: Vec<String> = Vec::new();
    let mut replay_opts = ReplayTraceCliOpts::default();

    let mut i = 0;
    while i < args.len() {
        if try_parse_replay_trace_opt(args, &mut i, &mut replay_opts)? {
            i += 1;
            continue;
        }
        match args[i].as_str() {
            "-a" | "--arg" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for -a / --arg".to_string())?;
                let (k, v) = crate::parse_cli_kv_flag(spec)?;
                named_args.insert(k, v);
            }
            arg if arg.starts_with("--arg=") || arg.starts_with("-a=") => {
                let (_, spec) = arg.split_once('=').unwrap();
                let (k, v) = crate::parse_cli_kv_flag(spec)?;
                named_args.insert(k, v);
            }
            "-f" | "--frames" => {
                i += 1;
                let f = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for -f / --frames".to_string())?;
                frames = f
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid frame count: {}", f))?;
            }
            "-g" | "--gacha" | "--mash" | "--fuzz" => {
                gacha = true;
            }
            "--strict" => {
                strict = true;
            }
            "--stats" => {
                stats = true;
            }
            "--no-draw" => {
                no_draw = true;
            }
            "-q" | "--quiet" => {
                quiet = true;
            }
            "--stop-on-event" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for --stop-on-event".to_string())?;
                parse_event_list_spec(spec, "--stop-on-event", &mut stop_on_event)?;
            }
            arg if arg.starts_with("--stop-on-event=") => {
                let spec = &arg["--stop-on-event=".len()..];
                parse_event_list_spec(spec, "--stop-on-event", &mut stop_on_event)?;
            }
            "--seeds" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --seeds".to_string())?;
                seeds = Some(parse_seeds_spec(spec)?);
            }
            arg if arg.starts_with("--seeds=") => {
                let spec = &arg["--seeds=".len()..];
                seeds = Some(parse_seeds_spec(spec)?);
            }
            "-j" | "--jobs" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "Missing value for -j / --jobs".to_string())?;
                jobs = Some(parse_jobs_value(val)?);
            }
            arg if arg.starts_with("--jobs=") || arg.starts_with("-j=") => {
                let (_, val) = arg.split_once('=').unwrap();
                jobs = Some(parse_jobs_value(val)?);
            }
            "--" => {
                i += 1;
                while i < args.len() {
                    if let Some((k, v)) = crate::try_parse_positional_kv(&args[i]) {
                        named_args.insert(k, v);
                    }
                    script_args.push(args[i].clone());
                    i += 1;
                }
                break;
            }
            arg if arg.starts_with('-') => {
                return Err(format!("Unknown option for `uk check`: {}", arg));
            }
            arg => {
                if script_path.is_none() {
                    if !has_source_or_resource_extension(arg)
                        && !Path::new(arg).exists()
                        && let Some((k, v)) = crate::try_parse_positional_kv(arg)
                    {
                        script_path = Some(PathBuf::from("game.rb"));
                        script_args.push(arg.to_string());
                        named_args.insert(k, v);
                    } else {
                        script_path = Some(PathBuf::from(arg));
                    }
                } else if let Some((k, v)) = crate::try_parse_positional_kv(arg) {
                    script_args.push(arg.to_string());
                    named_args.insert(k, v);
                } else {
                    return Err(format!("Unexpected extra argument for `uk check`: {}", arg));
                }
            }
        }
        i += 1;
    }

    if replay_opts.seed.is_some() && seeds.is_some() {
        return Err("Cannot specify both --seed and --seeds".to_string());
    }

    Ok(CliAction::Check {
        script_path: script_path.unwrap_or_else(|| PathBuf::from("game.rb")),
        script_args,
        named_args,
        frames,
        gacha,
        strict,
        stats,
        no_draw,
        quiet,
        inputs_path: replay_opts.inputs_path,
        seed: replay_opts.seed,
        seeds,
        jobs,
        trace_output: replay_opts.trace_output,
        trace_vars: replay_opts.trace_vars,
        stop_on_event,
    })
}

fn is_omitted_preview_kind_first_arg(arg: &str) -> bool {
    let lower = arg.to_ascii_lowercase();
    let is_file = lower.ends_with(".rb")
        || lower.ends_with(".spr")
        || lower.ends_with(".sfx")
        || lower.ends_with(".map")
        || lower.ends_with(".res")
        || lower.ends_with(".txt")
        || arg.contains('/')
        || arg.contains('\\')
        || Path::new(arg).exists();
    let is_option = arg.starts_with('-');
    let is_target = arg.starts_with(':')
        || arg.starts_with('#')
        || arg.parse::<i32>().is_ok()
        || (!arg.is_ascii() && !arg.contains('.'));
    is_file || is_option || is_target
}

fn parse_preview_args(args: &[String]) -> Result<CliAction, String> {
    let Some(first) = args.first() else {
        return parse_preview_spr_args(&[]);
    };
    match first.to_ascii_lowercase().as_str() {
        "spr" | "sprite" | "sprites" => parse_preview_spr_args(&args[1..]),
        "sfx" | "sound" | "music" | "bgm" => parse_preview_sfx_args(&args[1..]),
        "map" | "tilemap" | "maps" => parse_preview_map_args(&args[1..]),
        _ if is_omitted_preview_kind_first_arg(first) => parse_preview_spr_args(args),
        other => Err(format!(
            "Unknown preview kind `{}` (expected `spr`, `sfx`, or `map`).",
            other
        )),
    }
}

fn parse_grid_spec(spec: &str) -> Result<(usize, usize), String> {
    let Some((c_str, r_str)) = spec.split_once(['x', 'X']) else {
        return Err(format!(
            "Invalid --grid value `{}` (expected <cols>x<rows>, e.g. 3x2)",
            spec
        ));
    };
    let cols = c_str.trim().parse::<usize>().map_err(|_| {
        format!(
            "Invalid --grid value `{}` (expected <cols>x<rows>, e.g. 3x2)",
            spec
        )
    })?;
    let rows = r_str.trim().parse::<usize>().map_err(|_| {
        format!(
            "Invalid --grid value `{}` (expected <cols>x<rows>, e.g. 3x2)",
            spec
        )
    })?;
    if cols == 0 || rows == 0 {
        return Err(format!(
            "Invalid --grid value `{}` (cols and rows must be >= 1)",
            spec
        ));
    }
    Ok((cols, rows))
}

fn parse_preview_map_args(args: &[String]) -> Result<CliAction, String> {
    let mut script_path: Option<PathBuf> = None;
    let mut target: Option<String> = None;
    let mut output: Option<OutputTarget> = None;
    let mut scale: Option<usize> = None;
    let mut grid: Option<(usize, usize)> = None;
    let mut check_only: bool = false;
    let mut quiet: bool = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-s" | "--screenshot" | "-o" | "--output" => {
                if let Some(next) = args.get(i + 1)
                    && !should_treat_output_arg_as_omitted(next, true, false)
                {
                    i += 1;
                    output = Some(OutputTarget::Path(PathBuf::from(next)));
                } else {
                    output = Some(OutputTarget::Auto);
                }
            }
            "--scale" | "-x" => {
                i += 1;
                let s = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for --scale".to_string())?;
                let parsed = s
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid scale value: {}", s))?;
                if parsed == 0 || parsed > 16 {
                    return Err(format!("Scale must be between 1 and 16 (got {})", parsed));
                }
                scale = Some(parsed);
            }
            "--grid" => {
                i += 1;
                let s = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for --grid".to_string())?;
                grid = Some(parse_grid_spec(s)?);
            }
            arg if arg.starts_with("--grid=") => {
                let s = &arg["--grid=".len()..];
                grid = Some(parse_grid_spec(s)?);
            }
            "--check-only" | "--check" => {
                check_only = true;
            }
            "-q" | "--quiet" => {
                quiet = true;
            }
            arg if arg.starts_with('-') => {
                return Err(format!("Unknown option for `uk map`: {}", arg));
            }
            arg => {
                if script_path.is_none() {
                    let lower = arg.to_ascii_lowercase();
                    let looks_like_file = lower.ends_with(".rb")
                        || lower.ends_with(".map")
                        || lower.ends_with(".res")
                        || lower.ends_with(".txt")
                        || Path::new(arg).exists();
                    let looks_like_target = arg.starts_with(':') || !looks_like_file;
                    if looks_like_target && !Path::new(arg).exists() {
                        script_path = Some(PathBuf::from("game.rb"));
                        target = Some(arg.to_string());
                    } else {
                        script_path = Some(PathBuf::from(arg));
                    }
                } else if target.is_none() {
                    target = Some(arg.to_string());
                } else {
                    return Err(format!("Unexpected extra argument for `uk map`: {}", arg));
                }
            }
        }
        i += 1;
    }

    Ok(CliAction::PreviewMap {
        script_path: script_path.unwrap_or_else(|| PathBuf::from("game.rb")),
        target,
        output,
        scale,
        grid,
        check_only,
        quiet,
    })
}

fn parse_preview_spr_args(args: &[String]) -> Result<CliAction, String> {
    let mut script_path: Option<PathBuf> = None;
    let mut target: Option<String> = None;
    let mut output: Option<OutputTarget> = None;
    let mut scale: Option<usize> = None;
    let mut check_only: bool = false;
    let mut quiet: bool = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-s" | "--screenshot" | "-o" | "--output" => {
                if let Some(next) = args.get(i + 1)
                    && !should_treat_output_arg_as_omitted(next, true, false)
                {
                    i += 1;
                    output = Some(OutputTarget::Path(PathBuf::from(next)));
                } else {
                    output = Some(OutputTarget::Auto);
                }
            }
            "--scale" | "-x" => {
                i += 1;
                let s = args
                    .get(i)
                    .ok_or_else(|| "Missing argument for --scale".to_string())?;
                let parsed = s
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid scale value: {}", s))?;
                if parsed == 0 || parsed > 32 {
                    return Err(format!("Scale must be between 1 and 32 (got {})", parsed));
                }
                scale = Some(parsed);
            }
            "--check-only" | "--check" => {
                check_only = true;
            }
            "-q" | "--quiet" => {
                quiet = true;
            }
            arg if arg.starts_with('-') => {
                return Err(format!("Unknown option for `uk spr`: {}", arg));
            }
            arg => {
                if script_path.is_none() {
                    let looks_like_target = arg.starts_with(':')
                        || arg.starts_with('#')
                        || arg.parse::<i32>().is_ok()
                        || (!arg.is_ascii()
                            && !arg.contains('/')
                            && !arg.contains('\\')
                            && !arg.contains('.'));
                    if looks_like_target && !Path::new(arg).exists() {
                        script_path = Some(PathBuf::from("game.rb"));
                        target = Some(arg.to_string());
                    } else {
                        script_path = Some(PathBuf::from(arg));
                    }
                } else if target.is_none() {
                    target = Some(arg.to_string());
                } else {
                    return Err(format!("Unexpected extra argument for `uk spr`: {}", arg));
                }
            }
        }
        i += 1;
    }

    Ok(CliAction::PreviewSpr {
        script_path: script_path.unwrap_or_else(|| PathBuf::from("game.rb")),
        target,
        output,
        scale,
        check_only,
        quiet,
    })
}

fn is_sound_source_file_arg(arg: &str) -> bool {
    let lower = arg.to_ascii_lowercase();
    lower.ends_with(".rb")
        || lower.ends_with(".sfx")
        || lower.ends_with(".res")
        || lower.ends_with(".txt")
        || Path::new(arg).is_file()
}

fn parse_preview_sfx_args(args: &[String]) -> Result<CliAction, String> {
    let mut script_path: Option<PathBuf> = None;
    let mut target: Option<String> = None;
    let mut output: Option<OutputTarget> = None;
    let mut wav_output: Option<OutputTarget> = None;
    let mut play: Option<bool> = None;
    let mut watch: bool = false;
    let mut check_only: bool = false;
    let mut quiet: bool = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-s" | "--screenshot" | "-o" | "--output" => {
                if let Some(next) = args.get(i + 1)
                    && !should_treat_output_arg_as_omitted(next, true, true)
                {
                    i += 1;
                    if next.to_ascii_lowercase().ends_with(".wav") {
                        wav_output = Some(OutputTarget::Path(PathBuf::from(next)));
                    } else {
                        output = Some(OutputTarget::Path(PathBuf::from(next)));
                    }
                } else {
                    output = Some(OutputTarget::Auto);
                }
            }
            "--wav" => {
                if let Some(next) = args.get(i + 1)
                    && !should_treat_output_arg_as_omitted(next, true, true)
                {
                    i += 1;
                    let mut p = PathBuf::from(next);
                    let is_dir_like =
                        next.ends_with('/') || next.ends_with('\\') || p.is_dir();
                    if !is_dir_like && p.extension().is_none() {
                        p.set_extension("wav");
                    }
                    wav_output = Some(OutputTarget::Path(p));
                } else {
                    wav_output = Some(OutputTarget::Auto);
                }
            }
            "--no-play" | "--headless" | "--silent" => {
                play = Some(false);
            }
            "--play" => {
                play = Some(true);
            }
            "-w" | "--watch" => {
                watch = true;
            }
            "--check-only" | "--check" => {
                check_only = true;
            }
            "-q" | "--quiet" => {
                quiet = true;
            }
            arg if arg.starts_with('-') => {
                return Err(format!("Unknown option for `uk sfx`: {}", arg));
            }
            arg => {
                if script_path.is_none() && target.is_none() {
                    if is_sound_source_file_arg(arg) {
                        script_path = Some(PathBuf::from(arg));
                    } else {
                        target = Some(arg.to_string());
                    }
                } else if target.is_none() {
                    target = Some(arg.to_string());
                } else {
                    return Err(format!("Unexpected extra argument for `uk sfx`: {}", arg));
                }
            }
        }
        i += 1;
    }

    if script_path.is_none() && target.is_none() {
        script_path = Some(PathBuf::from("game.rb"));
    }

    Ok(CliAction::PreviewSfx {
        script_path,
        target,
        output,
        wav_output,
        play,
        watch,
        check_only,
        quiet,
    })
}

/// PNG 画像バイト列を `__END__` セクション用の `@PNG` または `@SHEET` テキストブロックに変換する。
pub fn encode_png_bytes_to_script_block(
    png_bytes: &[u8],
    label: &str,
    start_id: i32,
    tile_size: Option<(u16, u16)>,
) -> Result<String, String> {
    let img = macroquad::texture::Image::from_file_with_format(
        png_bytes,
        Some(macroquad::prelude::ImageFormat::Png),
    )
    .map_err(|e| format!("Invalid PNG image `{}`: {:?}", label, e))?;

    let b64 = crate::encode_base64(png_bytes);
    let mut out = String::new();

    if tile_size.is_none() && img.width == crate::SPRITE_SIZE as u16 && img.height == crate::SPRITE_SIZE as u16 {
        out.push_str(&format!("# {} ({}x{})\n", label, img.width, img.height));
        out.push_str(&format!("@PNG {}\n", start_id));
    } else {
        let (tw, th) = tile_size.unwrap_or((crate::SPRITE_SIZE as u16, crate::SPRITE_SIZE as u16));
        let cols = (img.width / tw.max(1)).max(1);
        let rows = (img.height / th.max(1)).max(1);
        out.push_str(&format!(
            "# {} ({}x{}, {}x{} tiles x {})\n",
            label,
            img.width,
            img.height,
            tw,
            th,
            cols * rows
        ));
        out.push_str(&format!("@SHEET {} {}x{}\n", start_id, tw, th));
    }

    for chunk in b64.as_bytes().chunks(76) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push('\n');
    }

    Ok(out)
}

/// 音声ファイル（WAV/OGG）のバイト列を `__END__` セクション用の `@WAV` または `@OGG` テキストブロックに変換する。
pub fn encode_audio_bytes_to_script_block(
    audio_bytes: &[u8],
    label: &str,
    start_id: i32,
    is_ogg: bool,
) -> Result<String, String> {
    if audio_bytes.is_empty() {
        return Err(format!("Audio file `{}` is empty", label));
    }
    let b64 = crate::encode_base64(audio_bytes);
    let tag = if is_ogg { "@OGG" } else { "@WAV" };
    let mut out = String::new();
    out.push_str(&format!("# {} ({} bytes)\n", label, audio_bytes.len()));
    out.push_str(&format!("{} {}\n", tag, start_id));

    for chunk in b64.as_bytes().chunks(76) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push('\n');
    }

    Ok(out)
}

pub fn cmd_encode(
    file_path: &Path,
    start_id: i32,
    tile_size: Option<(u16, u16)>,
) -> Result<String, String> {
    let bytes = fs::read(file_path)
        .map_err(|e| format!("Failed to read asset `{}`: {}", file_path.display(), e))?;
    let label = file_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "asset".to_string());
    let ext = file_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let block = if ext == "wav" {
        encode_audio_bytes_to_script_block(&bytes, &label, start_id, false)?
    } else if ext == "ogg" {
        encode_audio_bytes_to_script_block(&bytes, &label, start_id, true)?
    } else {
        encode_png_bytes_to_script_block(&bytes, &label, start_id, tile_size)?
    };

    print!("{}", block);
    Ok(block)
}

/// Ruby スクリプト文字列（`__END__` 区切り対応）をコンパイルし `(tail_data, mrb_bytes)` を返す。
pub fn compile_ruby_script_str(full_source: &str) -> Result<(String, Vec<u8>), String> {
    compile_ruby_script_str_with_filename(full_source, None)
}

pub fn compile_ruby_script_str_with_filename(
    full_source: &str,
    filename: Option<&str>,
) -> Result<(String, Vec<u8>), String> {
    let (ruby_code, tail_data) = crate::bundle::split_ruby_source_and_tail(full_source);
    let tail_data = tail_data.to_string();
    let normalized_code = crate::bundle::normalize_ruby_config_syntax(ruby_code);

    let mrb_bytes = unsafe {
        let mut compiler = mruby_compiler2_sys::MRubyCompiler2Context::new();
        if let Some(fn_str) = filename {
            compiler.set_filename(fn_str);
        }
        compiler
            .compile(&normalized_code)
            .map_err(|e| format!("{}", e))?
    };

    Ok((tail_data, mrb_bytes))
}

/// 指定パスの `.rb` ファイルを読み込み、外部リソース（`.spr`, `.map`, `.sfx`, `.res`）をマージして
/// コンパイルし `(full_source, merged_tail_data, mrb_bytes)` を返す。
pub fn compile_ruby_script_file(path: &Path) -> Result<(String, String, Vec<u8>), String> {
    let full_source = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read script `{}`: {}", path.display(), e))?;
    let path_str = path.to_string_lossy();
    let (embedded_tail, mrb_bytes) =
        compile_ruby_script_str_with_filename(&full_source, Some(&path_str))?;
    let (merged_tail, _) = crate::bundle::load_merged_tail_data(path, &embedded_tail);
    let parent_dir = path.parent().unwrap_or_else(|| Path::new(""));
    let final_tail = crate::bundle::inline_bank_file_paths_in_tail(&merged_tail, parent_dir);
    Ok((full_source, final_tail, mrb_bytes))
}

fn parse_pack_bg_size(spec: &str) -> Result<(u32, u32), String> {
    let trimmed = spec.trim();
    let sep = trimmed
        .find(['x', 'X'])
        .ok_or_else(|| format!("Invalid --max-bg-size `{}` (expected WxH, e.g. 256x256)", spec))?;
    let w_str = trimmed[..sep].trim();
    let h_str = trimmed[sep + 1..].trim();
    let w: u32 = w_str
        .parse()
        .map_err(|_| format!("Invalid width in --max-bg-size `{}`", spec))?;
    let h: u32 = h_str
        .parse()
        .map_err(|_| format!("Invalid height in --max-bg-size `{}`", spec))?;
    if w == 0 || h == 0 {
        return Err(format!("--max-bg-size dimensions must be > 0: `{}`", spec));
    }
    Ok((w, h))
}

/// `uk pack <script.rb> [-o <output>]` の実装:
/// 外部リソース（`.spr`, `.map`, `.sfx`, `.res`）を `__END__` に統合した単一の `.rb` ファイルを出力する。
pub fn cmd_pack(script_path: &Path, output_path: Option<&Path>) -> Result<PathBuf, String> {
    cmd_pack_with_options(
        script_path,
        output_path,
        &crate::bundle::PackOptions::default(),
    )
}

/// `PackOptions`（`@BG` 自動リサイズ等）付きで `uk pack` を実行する。
pub fn cmd_pack_with_options(
    script_path: &Path,
    output_path: Option<&Path>,
    options: &crate::bundle::PackOptions,
) -> Result<PathBuf, String> {
    let packed_source = if options.resize_bg || options.max_bg_size.is_some() {
        let explicit_max = options.max_bg_size;
        let hook = |full_source: &str, path: &Path, bytes: &[u8]| -> Result<Vec<u8>, String> {
            let (max_w, max_h) = explicit_max.unwrap_or_else(|| {
                let cfg = crate::config::parse_config_from_source(full_source);
                (cfg.screen_width.max(1), cfg.screen_height.max(1))
            });
            let fmt = crate::bg::detect_image_format_from_path(&path.to_string_lossy());
            crate::bg::resize_bg_bytes_to_fit(bytes, fmt, max_w, max_h)
        };
        crate::bundle::pack_script_to_standalone_source_with_bg_hook(script_path, Some(&hook))?
    } else {
        crate::bundle::pack_script_to_standalone_source(script_path)?
    };
    let target = match output_path {
        Some(p) => p.to_path_buf(),
        None => script_path.to_path_buf(),
    };
    fs::write(&target, packed_source)
        .map_err(|e| format!("Failed to write packed script `{}`: {}", target.display(), e))?;
    println!("Successfully packed `{}` -> `{}`", script_path.display(), target.display());
    Ok(target)
}

/// `uk unpack <script.rb>` の実装:
/// `__END__` セクションからリソースを抽出し、外部ファイル（`<stem>.spr`, `<stem>.map`, `<stem>.sfx`）に展開する。
pub fn cmd_unpack(script_path: &Path) -> Result<Vec<PathBuf>, String> {
    let generated = crate::bundle::unpack_script_to_files(script_path)?;
    println!("Successfully unpacked resources from `{}`:", script_path.display());
    for f in &generated {
        println!("  - {}", f.display());
    }
    Ok(generated)
}

/// `uk build <script.rb>` の実装:
/// 現在の `uk` 実行バイナリのクローン末尾にコンパイル済み `.mrb` と `tail_data` を結合し、
/// 単一実行可能バイナリを生成する。
pub fn cmd_build(script_path: &Path, output_path: Option<&Path>) -> Result<PathBuf, String> {
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Failed to locate current uk executable: {}", e))?;
    cmd_build_with_base_exe(&current_exe, script_path, output_path)
}

pub fn cmd_build_with_base_exe(
    base_exe_path: &Path,
    script_path: &Path,
    output_path: Option<&Path>,
) -> Result<PathBuf, String> {
    let (_source, tail_data, mrb_bytes) = compile_ruby_script_file(script_path)?;

    let raw_exe_bytes = fs::read(base_exe_path).map_err(|e| {
        format!(
            "Failed to read base executable `{}`: {}",
            base_exe_path.display(),
            e
        )
    })?;
    let clean_exe_bytes = strip_bundle_from_exe_bytes(&raw_exe_bytes);
    let bundle_payload = pack_bundle(&tail_data, &mrb_bytes);

    let out_path = match output_path {
        Some(p) => p.to_path_buf(),
        None => default_output_binary_path(script_path),
    };

    // 自分自身の実行ファイルを上書きしないよう保護
    if let (Ok(canon_base), Ok(canon_out)) = (base_exe_path.canonicalize(), out_path.canonicalize())
        && canon_base == canon_out
    {
        return Err(format!(
            "Output path `{}` is the same as the running `uk` binary. Specify a different `-o <output>`.",
            out_path.display()
        ));
    }

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create output directory: {}", e))?;
    }

    let mut out_file = fs::File::create(&out_path).map_err(|e| {
        format!(
            "Failed to create output binary `{}`: {}",
            out_path.display(),
            e
        )
    })?;
    out_file
        .write_all(clean_exe_bytes)
        .map_err(|e| format!("Failed to write executable base: {}", e))?;
    out_file
        .write_all(&bundle_payload)
        .map_err(|e| format!("Failed to write embedded bundle: {}", e))?;
    out_file
        .flush()
        .map_err(|e| format!("Failed to flush output binary: {}", e))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&out_path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(&out_path, perms);
        }
    }

    let total_bytes = clean_exe_bytes.len() + bundle_payload.len();
    let notices_dir = match out_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let notices_path = write_runtime_notices(notices_dir)?;

    println!(
        "Built standalone binary `{}` ({:.2} MB) from `{}`",
        out_path.display(),
        total_bytes as f64 / (1024.0 * 1024.0),
        script_path.display()
    );
    println!(
        "Wrote license notices to `{}` (include alongside the binary when redistributing).",
        notices_path.display()
    );

    Ok(out_path)
}

/// 指定ディレクトリへ `THIRD_PARTY_NOTICES.txt` を書き出す。
pub fn write_runtime_notices(dir: &Path) -> Result<PathBuf, String> {
    let path = dir.join(RUNTIME_NOTICES_FILENAME);
    fs::write(&path, EMBEDDED_RUNTIME_NOTICES.as_bytes()).map_err(|e| {
        format!(
            "Failed to write `{}`: {}",
            path.display(),
            e
        )
    })?;
    Ok(path)
}

/// `uk licenses [-o <path>]` の実装:
/// ランタイム配布用の `THIRD_PARTY_NOTICES.txt` を標準出力へ表示、または指定パスへ書き出す。
pub fn cmd_licenses(output_path: Option<&Path>) -> Result<(), String> {
    match output_path {
        Some(path) => {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create output directory: {}", e))?;
            }
            fs::write(path, EMBEDDED_RUNTIME_NOTICES.as_bytes()).map_err(|e| {
                format!("Failed to write license notices to `{}`: {}", path.display(), e)
            })?;
            println!("Wrote license notices to `{}`", path.display());
            Ok(())
        }
        None => {
            print!("{}", EMBEDDED_RUNTIME_NOTICES);
            Ok(())
        }
    }
}

fn default_output_binary_path(script_path: &Path) -> PathBuf {
    let mut stem = script_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "game".to_string());

    if stem.eq_ignore_ascii_case("uk") {
        stem = "uk_game".to_string();
    }

    if cfg!(windows) {
        PathBuf::from(format!("{}.exe", stem))
    } else {
        PathBuf::from(stem)
    }
}

/// `uk browser <script.rb|dir>` の実装:
/// `.rb` の場合は WASM ランタイム準備＋ホットリロード配信、ディレクトリ／`.html` の場合は静的サイトを配信する。
pub fn cmd_browser(
    script_path: &Path,
    preferred_port: Option<u16>,
    host: Option<&str>,
    pad: bool,
    open_browser: bool,
) -> Result<(), String> {
    if script_path.is_dir()
        || script_path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
    {
        return cmd_browser_static_dir(script_path, preferred_port, host, pad, open_browser);
    }

    // 1. 初回スクリプトのコンパイル検証
    let (initial_source, tail_data, mrb_bytes) = compile_ruby_script_file(script_path)?;
    let initial_bundle = pack_bundle(&tail_data, &mrb_bytes);
    let initial_cfg = crate::config::parse_config_from_source(&initial_source);
    let (initial_title, _, _) = extract_script_title_and_save_id(&initial_source, script_path);
    let initial_pad = if pad { Some(true) } else { initial_cfg.pad };
    let initial_html = render_player_html(
        &initial_title,
        initial_pad,
        false,
        initial_cfg.screen_width,
        initial_cfg.screen_height,
        None,
        None,
        None,
        None,
    );

    // 2. WASM ランタイム (`uk.wasm`) の取得またはビルド
    let wasm_bytes = locate_or_build_wasm()?;

    // 3. ローカル HTTP サーバーのバインド
    let bind_host = host.unwrap_or("127.0.0.1");
    let listener = bind_local_server(bind_host, preferred_port)?;
    let local_addr = listener
        .local_addr()
        .map_err(|e| format!("Failed to get local server address: {}", e))?;
    let display_host = if bind_host == "0.0.0.0" || bind_host == "::" {
        "127.0.0.1"
    } else {
        bind_host
    };
    let query = if pad { "/?pad=1" } else { "" };
    let url = format!("http://{}:{}{}", display_host, local_addr.port(), query);

    if bind_host != "127.0.0.1" {
        println!(
            "Running `{}` in browser on {}:{} (local: {})",
            script_path.display(),
            bind_host,
            local_addr.port(),
            url
        );
    } else {
        println!("Running `{}` in browser at {}", script_path.display(), url);
    }
    println!("Editing `{}` will automatically hot-reload in the browser.", script_path.display());
    println!("Press Ctrl+C to stop the server.");

    let shared_bundle = Arc::new(Mutex::new(initial_bundle));
    let shared_index_html = Arc::new(Mutex::new(initial_html));
    let sse_clients: Arc<Mutex<Vec<TcpStream>>> = Arc::new(Mutex::new(Vec::new()));

    // 4. ファイル変更監視スレッド（ホットリロード用: スクリプトおよび外部リソースを監視）
    {
        let watch_path = script_path.to_path_buf();
        let shared_bundle_for_watcher = Arc::clone(&shared_bundle);
        let shared_html_for_watcher = Arc::clone(&shared_index_html);
        let sse_clients_for_watcher = Arc::clone(&sse_clients);
        let mut last_snapshot = crate::bundle::get_script_and_resources_snapshot(&watch_path);

        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(250));

                let current_snapshot =
                    crate::bundle::get_script_and_resources_snapshot(&watch_path);
                if current_snapshot == last_snapshot {
                    continue;
                }
                last_snapshot = current_snapshot;

                match compile_ruby_script_file(&watch_path) {
                    Ok((new_src, new_tail, new_mrb)) => {
                        let new_bundle = pack_bundle(&new_tail, &new_mrb);
                        if let Ok(mut guard) = shared_bundle_for_watcher.lock() {
                            *guard = new_bundle;
                        }
                        let new_cfg = crate::config::parse_config_from_source(&new_src);
                        let (new_title, _, _) =
                            extract_script_title_and_save_id(&new_src, &watch_path);
                        let new_pad = if pad { Some(true) } else { new_cfg.pad };
                        let new_html = render_player_html(
                            &new_title,
                            new_pad,
                            false,
                            new_cfg.screen_width,
                            new_cfg.screen_height,
                            None,
                            None,
                            None,
                            None,
                        );
                        if let Ok(mut guard) = shared_html_for_watcher.lock() {
                            *guard = new_html;
                        }
                        println!("[uk browser] Hot-reloaded `{}`", watch_path.display());

                        if let Ok(mut clients) = sse_clients_for_watcher.lock() {
                            clients.retain_mut(|stream| {
                                stream
                                    .write_all(b"data: reload\n\n")
                                    .and_then(|_| stream.flush())
                                    .is_ok()
                            });
                        }
                    }
                    Err(err) => {
                        eprintln!(
                            "[uk browser] Compile error in `{}`:\n{}",
                            watch_path.display(),
                            err
                        );
                    }
                }
            }
        });
    }

    // 5. デフォルトブラウザを開く
    if open_browser {
        open_url_in_browser(&url);
    }

    // 6. HTTP リクエスト処理ループ
    let wasm_bytes = Arc::new(wasm_bytes);
    for stream in listener.incoming().flatten() {
        let shared_bundle = Arc::clone(&shared_bundle);
        let shared_index_html = Arc::clone(&shared_index_html);
        let sse_clients = Arc::clone(&sse_clients);
        let wasm_bytes = Arc::clone(&wasm_bytes);

        std::thread::spawn(move || {
            handle_http_client(
                stream,
                &wasm_bytes,
                &shared_bundle,
                &shared_index_html,
                &sse_clients,
            );
        });
    }

    Ok(())
}

fn cmd_browser_static_dir(
    target_path: &Path,
    preferred_port: Option<u16>,
    host: Option<&str>,
    pad: bool,
    open_browser: bool,
) -> Result<(), String> {
    let (root_dir, initial_rel) = if target_path.is_dir() {
        (target_path.to_path_buf(), String::new())
    } else {
        let parent = target_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let file = target_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("index.html")
            .to_string();
        (parent, file)
    };

    let check_entry = if initial_rel.is_empty() {
        root_dir.join("index.html")
    } else {
        root_dir.join(&initial_rel)
    };
    if !check_entry.is_file() {
        return Err(format!(
            "Static entry `{}` not found. Run `uk export web {} ...` first.",
            check_entry.display(),
            root_dir.display()
        ));
    }

    let bind_host = host.unwrap_or("127.0.0.1");
    let listener = bind_local_server(bind_host, preferred_port)?;
    let local_addr = listener
        .local_addr()
        .map_err(|e| format!("Failed to get local server address: {}", e))?;
    let display_host = if bind_host == "0.0.0.0" || bind_host == "::" {
        "127.0.0.1"
    } else {
        bind_host
    };
    let path_part = if initial_rel.is_empty() {
        if pad { "/?pad=1".to_string() } else { String::new() }
    } else if pad {
        format!("/{}?pad=1", initial_rel)
    } else {
        format!("/{}", initial_rel)
    };
    let url = format!("http://{}:{}{}", display_host, local_addr.port(), path_part);

    if bind_host != "127.0.0.1" {
        println!(
            "Serving static site `{}` on {}:{} (local: {})",
            root_dir.display(),
            bind_host,
            local_addr.port(),
            url
        );
    } else {
        println!("Serving static site `{}` at {}", root_dir.display(), url);
    }
    println!("Press Ctrl+C to stop the server.");

    if open_browser {
        open_url_in_browser(&url);
    }

    let root_dir = Arc::new(root_dir);
    for stream in listener.incoming().flatten() {
        let root_dir = Arc::clone(&root_dir);
        std::thread::spawn(move || {
            handle_static_http_client(stream, &root_dir);
        });
    }

    Ok(())
}

pub(crate) fn resolve_static_request_path(root_dir: &Path, raw_req_path: &str) -> Option<PathBuf> {
    let clean_path = raw_req_path.split('?').next().unwrap_or("/");
    let trimmed = clean_path.trim_start_matches('/');
    let rel_str = if trimmed.is_empty() { "index.html" } else { trimmed };

    let mut segments: Vec<&str> = Vec::new();
    for seg in rel_str.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg.contains('\\') {
            return None;
        }
        if seg == ".." {
            if segments.pop().is_none() {
                return None;
            }
            continue;
        }
        segments.push(seg);
    }

    let mut rel = PathBuf::new();
    for seg in segments {
        rel.push(seg);
    }

    let candidate = root_dir.join(rel);
    if candidate.is_dir() {
        let idx = candidate.join("index.html");
        if idx.is_file() { Some(idx) } else { None }
    } else if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

fn static_content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "application/javascript; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

pub(crate) fn handle_static_http_client(mut stream: TcpStream, root_dir: &Path) {
    let mut buf = [0u8; 4096];
    let Ok(n) = stream.read(&mut buf) else {
        return;
    };
    if n == 0 {
        return;
    }

    let req = String::from_utf8_lossy(&buf[..n]);
    let Some(first_line) = req.lines().next() else {
        return;
    };
    let raw_path = first_line.split_whitespace().nth(1).unwrap_or("/");

    if let Some(file_path) = resolve_static_request_path(root_dir, raw_path)
        && let Ok(bytes) = fs::read(&file_path)
    {
        let _ = write_http_response(&mut stream, "200 OK", static_content_type(&file_path), &bytes);
    } else {
        let _ = write_http_response(
            &mut stream,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"Not Found",
        );
    }
}

fn bind_local_server(host: &str, preferred_port: Option<u16>) -> Result<TcpListener, String> {
    if let Some(port) = preferred_port {
        return TcpListener::bind((host, port))
            .map_err(|e| format!("Failed to bind to {}:{}: {}", host, port, e));
    }

    for port in 8080..=8099 {
        if let Ok(listener) = TcpListener::bind((host, port)) {
            return Ok(listener);
        }
    }

    TcpListener::bind((host, 0))
        .map_err(|e| format!("Failed to bind local server on {}: {}", host, e))
}

fn handle_http_client(
    mut stream: TcpStream,
    wasm_bytes: &[u8],
    shared_bundle: &Arc<Mutex<Vec<u8>>>,
    shared_index_html: &Arc<Mutex<String>>,
    sse_clients: &Arc<Mutex<Vec<TcpStream>>>,
) {
    let mut buf = [0u8; 4096];
    let Ok(n) = stream.read(&mut buf) else {
        return;
    };
    if n == 0 {
        return;
    }

    let req = String::from_utf8_lossy(&buf[..n]);
    let Some(first_line) = req.lines().next() else {
        return;
    };
    let raw_path = first_line.split_whitespace().nth(1).unwrap_or("/");
    let path = raw_path.split('?').next().unwrap_or("/");

    match path {
        "/" | "/index.html" => {
            let html = shared_index_html
                .lock()
                .map(|g| g.clone())
                .unwrap_or_else(|_| WEB_INDEX_HTML.to_string());
            let _ = write_http_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                html.as_bytes(),
            );
        }
        "/mq_js_bundle.js" => {
            let _ = write_http_response(
                &mut stream,
                "200 OK",
                "application/javascript; charset=utf-8",
                WEB_MQ_JS_BUNDLE.as_bytes(),
            );
        }
        "/uk.wasm" => {
            let _ = write_http_response(&mut stream, "200 OK", "application/wasm", wasm_bytes);
        }
        "/__uk_bundle.bin" => {
            let bundle = shared_bundle
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            let _ = write_http_response(
                &mut stream,
                "200 OK",
                "application/octet-stream",
                &bundle,
            );
        }
        "/__uk_events" => {
            let headers = concat!(
                "HTTP/1.1 200 OK\r\n",
                "Content-Type: text/event-stream\r\n",
                "Cache-Control: no-cache, no-store\r\n",
                "Connection: keep-alive\r\n",
                "Access-Control-Allow-Origin: *\r\n",
                "\r\n",
                ": connected\n\n"
            );
            if stream.write_all(headers.as_bytes()).is_ok() && stream.flush().is_ok() {
                if let Ok(mut clients) = sse_clients.lock() {
                    clients.push(stream);
                }
            }
        }
        _ => {
            let _ = write_http_response(
                &mut stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                b"Not Found",
            );
        }
    }
}

fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

pub(crate) fn decompress_embedded_wasm(compressed: &[u8]) -> Result<Option<Vec<u8>>, String> {
    if compressed.is_empty() {
        return Ok(None);
    }
    let mut decoder = flate2::read::ZlibDecoder::new(compressed);
    let mut bytes = Vec::new();
    decoder
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed to decompress embedded WASM runtime: {}", e))?;
    if bytes.len() < 4 || bytes[..4] != WASM_MAGIC {
        return Err(
            "Embedded WASM runtime is corrupted (missing `\\0asm` magic header)".to_string(),
        );
    }
    Ok(Some(bytes))
}

fn collect_latest_rs_modified(dir: &Path, latest: &mut Option<std::time::SystemTime>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_latest_rs_modified(&path, latest);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs")
            && let Ok(meta) = fs::metadata(&path)
            && let Ok(modified) = meta.modified()
            && latest.is_none_or(|cur| modified > cur)
        {
            *latest = Some(modified);
        }
    }
}

fn latest_wasm_source_modified(root: &Path) -> Option<std::time::SystemTime> {
    let mut latest = fs::metadata(root.join("Cargo.toml"))
        .and_then(|m| m.modified())
        .ok();
    collect_latest_rs_modified(&root.join("src"), &mut latest);
    latest
}

fn missing_wasm_runtime_help(detail: &str) -> String {
    format!(
        "{}\n\
         Hint: Use an official Usakame release binary (which bundles `uk.wasm`), \
         place `uk.wasm` in the same directory as `uk`, \
         or set `UK_WASM_PATH=/path/to/uk.wasm`.",
        detail
    )
}

pub(crate) fn resolve_wasm_runtime_with<F>(
    prefer_release: bool,
    env_wasm_path: Option<&str>,
    exe_dir: Option<&Path>,
    embedded_wasm_zlib: &[u8],
    cwd: &Path,
    manifest_dir: Option<&Path>,
    build_wasm: F,
) -> Result<Vec<u8>, String>
where
    F: FnOnce(&Path, bool) -> Result<Vec<u8>, String>,
{
    // 1. 環境変数 UK_WASM_PATH（最優先オーバーライド）
    if let Some(raw) = env_wasm_path {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if !p.is_file() {
                return Err(format!("UK_WASM_PATH file not found: `{}`", p.display()));
            }
            return fs::read(&p)
                .map_err(|e| format!("Failed to read UK_WASM_PATH `{}`: {}", p.display(), e));
        }
    }

    // 2. 実行ファイルと同じディレクトリの <exe_dir>/uk.wasm（サイドバイサイド配置）
    if let Some(dir) = exe_dir {
        let side_by_side = dir.join("uk.wasm");
        if side_by_side.is_file() {
            return fs::read(&side_by_side)
                .map_err(|e| format!("Failed to read `{}`: {}", side_by_side.display(), e));
        }
    }

    // 3. バイナリ内蔵の圧縮 WASM（Release ビルド同梱）
    if let Some(bytes) = decompress_embedded_wasm(embedded_wasm_zlib)? {
        return Ok(bytes);
    }

    // 4. ローカル開発ツリーでのキャッシュ検索および cargo build 自動ビルド
    let mut candidates = vec![cwd.join("target/wasm32-unknown-unknown/release/uk.wasm")];
    if let Some(m) = manifest_dir {
        candidates.push(m.join("target/wasm32-unknown-unknown/release/uk.wasm"));
    }
    if !prefer_release {
        candidates.push(cwd.join("target/wasm32-unknown-unknown/debug/uk.wasm"));
        if let Some(m) = manifest_dir {
            candidates.push(m.join("target/wasm32-unknown-unknown/debug/uk.wasm"));
        }
    }

    let work_dir = manifest_dir
        .filter(|m| m.join("Cargo.toml").is_file())
        .or_else(|| cwd.join("Cargo.toml").is_file().then_some(cwd));

    let src_modified = work_dir.and_then(latest_wasm_source_modified);

    for candidate in &candidates {
        if candidate.is_file() {
            let wasm_up_to_date = match (
                src_modified,
                fs::metadata(candidate).and_then(|m| m.modified()).ok(),
            ) {
                (Some(src_t), Some(wasm_t)) => wasm_t >= src_t,
                _ => true,
            };
            if wasm_up_to_date {
                return fs::read(candidate)
                    .map_err(|e| format!("Failed to read `{}`: {}", candidate.display(), e));
            }
        }
    }

    let Some(work_dir) = work_dir else {
        return Err(missing_wasm_runtime_help(
            "WASM runtime (`uk.wasm`) was not found, and no Usakame source tree (`Cargo.toml`) is available to build it.",
        ));
    };

    build_wasm(work_dir, prefer_release)
}

fn locate_or_build_wasm() -> Result<Vec<u8>, String> {
    locate_or_build_wasm_with_mode(false)
}

fn locate_or_build_wasm_with_mode(prefer_release: bool) -> Result<Vec<u8>, String> {
    let env_wasm_path = std::env::var("UK_WASM_PATH").ok();
    let exe_path = std::env::current_exe().ok();
    let exe_dir = exe_path.as_deref().and_then(|p| p.parent());
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

    resolve_wasm_runtime_with(
        prefer_release,
        env_wasm_path.as_deref(),
        exe_dir,
        EMBEDDED_WASM_ZLIB,
        &cwd,
        Some(&manifest_dir),
        |work_dir, release| {
            // 未ビルドまたはソース更新時は自動で cargo build --target wasm32-unknown-unknown を実行
            if release {
                println!("Building WASM runtime (`uk.wasm`, release)...");
            } else {
                println!("Building WASM runtime (`uk.wasm`)...");
            }

            let mut args = vec!["build", "--target", "wasm32-unknown-unknown", "--bin", "uk"];
            if release {
                args.push("--release");
            }

            let status = Command::new("cargo")
                .args(&args)
                .current_dir(work_dir)
                .status()
                .map_err(|e| {
                    missing_wasm_runtime_help(&format!(
                        "Failed to invoke `cargo build --target wasm32-unknown-unknown`: {}",
                        e
                    ))
                })?;

            if !status.success() {
                return Err(missing_wasm_runtime_help(
                    "Failed to build WASM runtime. Make sure `rustup target add wasm32-unknown-unknown` is installed.",
                ));
            }

            let profile_dir = if release { "release" } else { "debug" };
            let built_wasm = work_dir.join(format!(
                "target/wasm32-unknown-unknown/{}/uk.wasm",
                profile_dir
            ));
            fs::read(&built_wasm).map_err(|e| {
                format!("Failed to read built WASM `{}`: {}", built_wasm.display(), e)
            })
        },
    )
}

const INLINE_FAVICON_TAG: &str = r#"<link rel="icon" type="image/svg+xml" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Crect width='16' height='16' rx='3' fill='%231d2b53'/%3E%3Crect x='3' y='4' width='4' height='8' fill='%2329adff'/%3E%3Crect x='9' y='4' width='4' height='8' fill='%23ffec27'/%3E%3C/svg%3E">"#;

struct ResolvedThumbnail {
    rel_path: String,
    width: Option<u32>,
    height: Option<u32>,
}

struct OgpMeta {
    title: String,
    description: String,
    canonical_url: Option<String>,
    image_url: Option<String>,
    image_width: Option<u32>,
    image_height: Option<u32>,
}

fn normalize_base_url(raw: Option<&str>) -> Option<String> {
    let candidate = match raw {
        Some(s) if !s.trim().is_empty() => Some(s.to_string()),
        _ => std::env::var("UK_EXPORT_BASE_URL")
            .ok()
            .filter(|s| !s.trim().is_empty()),
    }?;
    let trimmed = candidate.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn default_game_description(title: &str) -> String {
    format!(
        "Play {} in your browser — powered by Usakame Retro Game Engine.",
        title
    )
}

fn default_portal_description(count: usize) -> String {
    format!(
        "Play {} retro games in your browser — powered by Usakame Retro Game Engine.",
        count
    )
}

fn render_ogp_head_tags(ogp: &OgpMeta) -> String {
    let esc_title = html_escape(&ogp.title);
    let esc_desc = html_escape(&ogp.description);
    let mut out = String::new();
    out.push_str(&format!(
        "    <meta name=\"description\" content=\"{}\">\n",
        esc_desc
    ));
    out.push_str("    <meta property=\"og:type\" content=\"website\">\n");
    out.push_str(&format!(
        "    <meta property=\"og:title\" content=\"{}\">\n",
        esc_title
    ));
    out.push_str(&format!(
        "    <meta property=\"og:description\" content=\"{}\">\n",
        esc_desc
    ));
    if let Some(ref url) = ogp.canonical_url {
        let esc_url = html_escape(url);
        out.push_str(&format!(
            "    <meta property=\"og:url\" content=\"{}\">\n",
            esc_url
        ));
        out.push_str(&format!(
            "    <link rel=\"canonical\" href=\"{}\">\n",
            esc_url
        ));
    }
    if let Some(ref img) = ogp.image_url {
        let esc_img = html_escape(img);
        out.push_str(&format!(
            "    <meta property=\"og:image\" content=\"{}\">\n",
            esc_img
        ));
        if let (Some(w), Some(h)) = (ogp.image_width, ogp.image_height) {
            out.push_str(&format!(
                "    <meta property=\"og:image:width\" content=\"{}\">\n",
                w
            ));
            out.push_str(&format!(
                "    <meta property=\"og:image:height\" content=\"{}\">\n",
                h
            ));
        }
        out.push_str("    <meta name=\"twitter:card\" content=\"summary_large_image\">\n");
        out.push_str(&format!(
            "    <meta name=\"twitter:title\" content=\"{}\">\n",
            esc_title
        ));
        out.push_str(&format!(
            "    <meta name=\"twitter:description\" content=\"{}\">\n",
            esc_desc
        ));
        out.push_str(&format!(
            "    <meta name=\"twitter:image\" content=\"{}\">\n",
            esc_img
        ));
    } else {
        out.push_str("    <meta name=\"twitter:card\" content=\"summary\">\n");
        out.push_str(&format!(
            "    <meta name=\"twitter:title\" content=\"{}\">\n",
            esc_title
        ));
        out.push_str(&format!(
            "    <meta name=\"twitter:description\" content=\"{}\">\n",
            esc_desc
        ));
    }
    out
}

struct ExportGameEntry {
    slug: String,
    title: String,
    filename: String,
    thumb_rel: Option<String>,
    thumb_width: Option<u32>,
    thumb_height: Option<u32>,
    width: u32,
    height: u32,
    save_key: Option<String>,
}

/// `uk export web <out_dir> [scripts...]` の実装:
/// 1本または複数本のスクリプトを静的 HTML/WASM サイト（複数時はポータル付き）として書き出す。
#[allow(clippy::too_many_arguments)]
pub fn cmd_export_web(
    output_dir: &Path,
    raw_scripts: &[PathBuf],
    thumb_mode: ThumbMode,
    thumb_frame: u32,
    portal_title: Option<&str>,
    base_url: Option<&str>,
    description: Option<&str>,
    pad: bool,
    release_wasm: bool,
    portal_scripts: &[PathBuf],
    portal_css: &[PathBuf],
) -> Result<(), String> {
    let wasm_bytes = locate_or_build_wasm_with_mode(release_wasm)?;
    cmd_export_web_with_wasm(
        output_dir,
        raw_scripts,
        thumb_mode,
        thumb_frame,
        portal_title,
        base_url,
        description,
        pad,
        portal_scripts,
        portal_css,
        &wasm_bytes,
    )
}

fn validate_portal_asset_paths(paths: &[PathBuf], kind: &str) -> Result<(), String> {
    for path in paths {
        if !path.exists() {
            return Err(format!("Portal {} file not found: `{}`", kind, path.display()));
        }
        if !path.is_file() {
            return Err(format!("Portal {} path is not a file: `{}`", kind, path.display()));
        }
    }
    Ok(())
}

fn make_unique_asset_filename(
    raw_name: &str,
    used_names: &mut std::collections::HashSet<String>,
) -> String {
    if used_names.insert(raw_name.to_ascii_lowercase()) {
        return raw_name.to_string();
    }
    let p = Path::new(raw_name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(raw_name);
    let ext = p.extension().and_then(|s| s.to_str());
    let mut n = 2usize;
    loop {
        let candidate = match ext {
            Some(e) if !e.is_empty() => format!("{}_{}.{}", stem, n, e),
            _ => format!("{}_{}", stem, n),
        };
        if used_names.insert(candidate.to_ascii_lowercase()) {
            return candidate;
        }
        n += 1;
    }
}

fn copy_portal_assets(
    paths: &[PathBuf],
    kind: &str,
    output_dir: &Path,
    used_names: &mut std::collections::HashSet<String>,
) -> Result<Vec<String>, String> {
    let mut out = Vec::with_capacity(paths.len());
    for src in paths {
        let raw_name = src
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("Invalid portal {} file name: `{}`", kind, src.display()))?;
        let dest_name = make_unique_asset_filename(raw_name, used_names);
        let dest_path = output_dir.join(&dest_name);
        fs::copy(src, &dest_path).map_err(|e| {
            format!(
                "Failed to copy portal {} `{}` to `{}`: {}",
                kind,
                src.display(),
                dest_path.display(),
                e
            )
        })?;
        out.push(dest_name);
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn cmd_export_web_with_wasm(
    output_dir: &Path,
    raw_scripts: &[PathBuf],
    thumb_mode: ThumbMode,
    thumb_frame: u32,
    portal_title: Option<&str>,
    base_url: Option<&str>,
    description: Option<&str>,
    pad: bool,
    portal_scripts: &[PathBuf],
    portal_css: &[PathBuf],
    wasm_bytes: &[u8],
) -> Result<(), String> {
    validate_portal_asset_paths(portal_scripts, "script")?;
    validate_portal_asset_paths(portal_css, "CSS")?;

    let scripts = expand_export_scripts(raw_scripts)?;
    let norm_base_url = normalize_base_url(base_url);

    fs::create_dir_all(output_dir).map_err(|e| {
        format!(
            "Failed to create export directory `{}`: {}",
            output_dir.display(),
            e
        )
    })?;

    fs::write(output_dir.join("mq_js_bundle.js"), WEB_MQ_JS_BUNDLE.as_bytes())
        .map_err(|e| format!("Failed to write `mq_js_bundle.js`: {}", e))?;
    fs::write(output_dir.join("uk.wasm"), wasm_bytes)
        .map_err(|e| format!("Failed to write `uk.wasm`: {}", e))?;
    write_runtime_notices(output_dir)?;

    if scripts.len() == 1 {
        let script_path = &scripts[0];
        let (source, tail_data, mrb_bytes) = compile_ruby_script_file(script_path)?;
        let bundle = pack_bundle(&tail_data, &mrb_bytes);
        let (title, _save_id, _save_salt) = extract_script_title_and_save_id(&source, script_path);
        let parsed_cfg = crate::config::parse_config_from_source(&source);

        let mut used_slugs = std::collections::HashSet::new();
        let slug = make_unique_slug(script_path, &mut used_slugs);
        let thumbs_dir = output_dir.join("thumbs");
        let resolved_thumb =
            resolve_game_thumbnail(script_path, &slug, &thumbs_dir, thumb_mode, thumb_frame);

        let desc = description
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .unwrap_or_else(|| default_game_description(&title));
        let canonical_url = norm_base_url.as_ref().map(|b| format!("{}/", b));
        let image_url = resolved_thumb.as_ref().map(|t| match norm_base_url {
            Some(ref b) => format!("{}/{}", b, t.rel_path),
            None => t.rel_path.clone(),
        });
        let ogp = OgpMeta {
            title: title.clone(),
            description: desc,
            canonical_url,
            image_url,
            image_width: resolved_thumb.as_ref().and_then(|t| t.width),
            image_height: resolved_thumb.as_ref().and_then(|t| t.height),
        };
        let pad_hint = if pad { Some(true) } else { parsed_cfg.pad };

        fs::write(output_dir.join("__uk_bundle.bin"), &bundle)
            .map_err(|e| format!("Failed to write `__uk_bundle.bin`: {}", e))?;
        let html = render_export_player_html(
            &title,
            pad_hint,
            parsed_cfg.screen_width,
            parsed_cfg.screen_height,
            None,
            None,
            None,
            Some(&ogp),
        );
        fs::write(output_dir.join("index.html"), html.as_bytes())
            .map_err(|e| format!("Failed to write `index.html`: {}", e))?;

        println!(
            "Exported `{}` to `{}/` (standalone static site)",
            script_path.display(),
            output_dir.display()
        );
        println!(
            "Tip: Run `uk browser {}` to preview locally, or deploy to GitHub Pages.",
            output_dir.display()
        );
        return Ok(());
    }

    let games_dir = output_dir.join("games");
    let play_dir = output_dir.join("play");
    let thumbs_dir = output_dir.join("thumbs");
    fs::create_dir_all(&games_dir)
        .map_err(|e| format!("Failed to create `{}`: {}", games_dir.display(), e))?;
    fs::create_dir_all(&play_dir)
        .map_err(|e| format!("Failed to create `{}`: {}", play_dir.display(), e))?;

    let mut used_slugs = std::collections::HashSet::new();
    let mut seen_save_ids: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut entries: Vec<ExportGameEntry> = Vec::with_capacity(scripts.len());

    for script_path in &scripts {
        let (source, tail_data, mrb_bytes) = compile_ruby_script_file(script_path)?;
        let bundle = pack_bundle(&tail_data, &mrb_bytes);
        let slug = make_unique_slug(script_path, &mut used_slugs);
        let (title, save_id, save_salt) = extract_script_title_and_save_id(&source, script_path);
        let parsed_cfg = crate::config::parse_config_from_source(&source);

        if let Some(ref sid) = save_id {
            if let Some(prev) = seen_save_ids.insert(sid.clone(), script_path.display().to_string())
            {
                eprintln!(
                    "[WARNING] Duplicate save_id `{}` in `{}` and `{}` (localStorage will collide on same origin).",
                    sid,
                    prev,
                    script_path.display()
                );
            }
        } else {
            eprintln!(
                "[WARNING] `{}` has no `save_id:` in config(...); if it uses save_data, localStorage may collide with other games.",
                script_path.display()
            );
        }

        let save_key = match (&save_id, &save_salt) {
            (Some(id), Some(salt)) => Some(format!(
                "usakame_save:{}:{}",
                crate::save::sanitize_id_part(id),
                crate::save::sanitize_id_part(salt)
            )),
            _ => None,
        };

        fs::write(games_dir.join(format!("{}.bin", slug)), &bundle)
            .map_err(|e| format!("Failed to write bundle for `{}`: {}", slug, e))?;

        let resolved_thumb =
            resolve_game_thumbnail(script_path, &slug, &thumbs_dir, thumb_mode, thumb_frame);

        let filename = script_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&slug)
            .to_string();

        let (thumb_rel, thumb_width, thumb_height) = match resolved_thumb {
            Some(t) => (Some(t.rel_path), t.width, t.height),
            None => (None, None, None),
        };

        let game_desc = description
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .unwrap_or_else(|| default_game_description(&title));
        let encoded_slug = url_encode_component(&slug);
        let game_canonical = norm_base_url
            .as_ref()
            .map(|b| format!("{}/play/{}.html", b, encoded_slug));
        let game_image_url = thumb_rel.as_ref().map(|rel| match norm_base_url {
            Some(ref b) => format!("{}/{}", b, rel),
            None => format!("../{}", rel),
        });
        let game_ogp = OgpMeta {
            title: title.clone(),
            description: game_desc,
            canonical_url: game_canonical,
            image_url: game_image_url,
            image_width: thumb_width,
            image_height: thumb_height,
        };
        let game_pad_hint = if pad { Some(true) } else { parsed_cfg.pad };
        let game_bundle_url = format!("../games/{}.bin", encoded_slug);
        let game_html = render_export_player_html(
            &title,
            game_pad_hint,
            parsed_cfg.screen_width,
            parsed_cfg.screen_height,
            Some("../index.html"),
            Some("../"),
            Some(&game_bundle_url),
            Some(&game_ogp),
        );
        fs::write(play_dir.join(format!("{}.html", slug)), game_html.as_bytes())
            .map_err(|e| format!("Failed to write `play/{}.html`: {}", slug, e))?;

        entries.push(ExportGameEntry {
            slug,
            title,
            filename,
            thumb_rel,
            thumb_width,
            thumb_height,
            width: parsed_cfg.screen_width,
            height: parsed_cfg.screen_height,
            save_key,
        });
    }

    let mut used_asset_names: std::collections::HashSet<String> = [
        "index.html",
        "play.html",
        "mq_js_bundle.js",
        "uk.wasm",
        "games.json",
        RUNTIME_NOTICES_FILENAME,
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let copied_css = copy_portal_assets(portal_css, "CSS", output_dir, &mut used_asset_names)?;
    let copied_scripts =
        copy_portal_assets(portal_scripts, "script", output_dir, &mut used_asset_names)?;

    let page_title = portal_title.unwrap_or("Usakame Games");
    let portal_desc = description
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .unwrap_or_else(|| default_portal_description(entries.len()));

    let (portal_thumb_rel, portal_thumb_w, portal_thumb_h) = {
        let ogp_png = output_dir.join("ogp.png");
        if ogp_png.is_file() {
            let dims = read_png_dimensions(&ogp_png);
            (
                Some("ogp.png".to_string()),
                dims.map(|(w, _)| w),
                dims.map(|(_, h)| h),
            )
        } else if let Some(first) = entries.iter().find(|e| e.thumb_rel.is_some()) {
            (
                first.thumb_rel.clone(),
                first.thumb_width,
                first.thumb_height,
            )
        } else {
            (None, None, None)
        }
    };
    let portal_image_url = portal_thumb_rel.as_ref().map(|rel| match norm_base_url {
        Some(ref b) => format!("{}/{}", b, rel),
        None => rel.clone(),
    });
    let portal_ogp = OgpMeta {
        title: page_title.to_string(),
        description: portal_desc.clone(),
        canonical_url: norm_base_url.as_ref().map(|b| format!("{}/", b)),
        image_url: portal_image_url.clone(),
        image_width: portal_thumb_w,
        image_height: portal_thumb_h,
    };

    let play_fallback_ogp = OgpMeta {
        title: page_title.to_string(),
        description: portal_desc,
        canonical_url: norm_base_url.as_ref().map(|b| format!("{}/play.html", b)),
        image_url: portal_image_url,
        image_width: portal_thumb_w,
        image_height: portal_thumb_h,
    };
    let play_html = render_export_player_html(
        page_title,
        if pad { Some(true) } else { None },
        crate::config::SCREEN_WIDTH,
        crate::config::SCREEN_HEIGHT,
        Some("index.html"),
        None,
        None,
        Some(&play_fallback_ogp),
    );
    fs::write(output_dir.join("play.html"), play_html.as_bytes())
        .map_err(|e| format!("Failed to write `play.html`: {}", e))?;

    let games_json = render_export_games_json(&entries);
    fs::write(output_dir.join("games.json"), games_json.as_bytes())
        .map_err(|e| format!("Failed to write `games.json`: {}", e))?;

    let portal_html = render_export_portal_html(
        page_title,
        &entries,
        pad,
        &copied_css,
        &copied_scripts,
        &portal_ogp,
    );
    fs::write(output_dir.join("index.html"), portal_html.as_bytes())
        .map_err(|e| format!("Failed to write `index.html`: {}", e))?;

    println!(
        "Exported {} games to `{}/` (portal + shared WASM runtime)",
        entries.len(),
        output_dir.display()
    );
    println!(
        "Tip: Run `uk browser {}` to preview locally, or deploy to GitHub Pages.",
        output_dir.display()
    );
    Ok(())
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_pi, mut star_ti) = (None, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi].eq_ignore_ascii_case(&t[ti])) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub(crate) fn expand_export_scripts(raw_scripts: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    if raw_scripts.is_empty() {
        return Ok(vec![PathBuf::from("game.rb")]);
    }
    let mut out = Vec::new();
    for path in raw_scripts {
        let raw_str = path.to_string_lossy();
        if raw_str.contains('*') || raw_str.contains('?') {
            let parent = match path.parent() {
                Some(p) if !p.as_os_str().is_empty() => p,
                _ => Path::new("."),
            };
            let pat = path
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| format!("Invalid wildcard pattern `{}`", path.display()))?;
            let rd = fs::read_dir(parent)
                .map_err(|e| format!("Failed to read directory `{}`: {}", parent.display(), e))?;
            let mut matched = Vec::new();
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_file()
                    && let Some(name) = p.file_name().and_then(|s| s.to_str())
                    && wildcard_match(pat, name)
                {
                    matched.push(p);
                }
            }
            matched.sort();
            if matched.is_empty() {
                return Err(format!("No files matched pattern `{}`", path.display()));
            }
            out.extend(matched);
        } else if path.is_dir() {
            let mut dir_scripts = Vec::new();
            let rd = fs::read_dir(path)
                .map_err(|e| format!("Failed to read directory `{}`: {}", path.display(), e))?;
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("rb"))
                {
                    dir_scripts.push(p);
                }
            }
            dir_scripts.sort();
            if dir_scripts.is_empty() {
                return Err(format!(
                    "No .rb scripts found in directory `{}`",
                    path.display()
                ));
            }
            out.extend(dir_scripts);
        } else {
            out.push(path.clone());
        }
    }
    Ok(out)
}

fn extract_script_title_and_save_id(
    source: &str,
    script_path: &Path,
) -> (String, Option<String>, Option<String>) {
    let (code, _) = crate::bundle::split_ruby_source_and_tail(source);
    let cleaned = strip_ruby_comments(code);
    let title = extract_ruby_kwarg_string(&cleaned, "title")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            script_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Usakame Game")
                .to_string()
        });
    let save_id = extract_ruby_kwarg_string(&cleaned, "save_id").filter(|s| !s.trim().is_empty());
    let save_salt =
        extract_ruby_kwarg_string(&cleaned, "save_salt").filter(|s| !s.trim().is_empty());
    (title, save_id, save_salt)
}

fn strip_ruby_comments(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    for line in code.split_inclusive('\n') {
        let mut in_single = false;
        let mut in_double = false;
        let mut escaped = false;
        let mut cut_at = line.len();
        for (i, ch) in line.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            if (in_single || in_double) && ch == '\\' {
                escaped = true;
                continue;
            }
            if !in_double && ch == '\'' {
                in_single = !in_single;
            } else if !in_single && ch == '"' {
                in_double = !in_double;
            } else if !in_single && !in_double && ch == '#' {
                cut_at = i;
                break;
            }
        }
        out.push_str(&line[..cut_at]);
        if cut_at < line.len() && line.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

fn extract_ruby_kwarg_string(code: &str, key: &str) -> Option<String> {
    let pattern = format!("{}:", key);
    let mut search_from = 0;
    while let Some(rel_idx) = code[search_from..].find(&pattern) {
        let idx = search_from + rel_idx;
        let prev_ok = idx == 0
            || !code[..idx]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        let after = &code[idx + pattern.len()..];
        let trimmed = after.trim_start();
        if prev_ok && (trimmed.starts_with('"') || trimmed.starts_with('\'')) {
            let quote = trimmed.chars().next()?;
            let inner = &trimmed[quote.len_utf8()..];
            if let Some(end_idx) = inner.find(quote) {
                return Some(inner[..end_idx].to_string());
            }
        }
        search_from = idx + pattern.len();
    }
    None
}

fn make_unique_slug(script_path: &Path, used: &mut std::collections::HashSet<String>) -> String {
    let stem = script_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("game");
    let mut base: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if base.is_empty() {
        base = "game".to_string();
    }
    if used.insert(base.clone()) {
        return base;
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{}_{}", base, n);
        if used.insert(candidate.clone()) {
            return candidate;
        }
        n += 1;
    }
}

fn read_png_dimensions(path: &Path) -> Option<(u32, u32)> {
    let file = fs::File::open(path).ok()?;
    let decoder = png::Decoder::new(file);
    let reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width > 0 && info.height > 0 {
        Some((info.width, info.height))
    } else {
        None
    }
}

/// PNG サムネイルの幅・高さがともに 512px 未満の場合、アスペクト比を維持したまま
/// 長辺が 512px 以上になる最小の整数倍率でニアレストネイバー拡大して上書き保存し、
/// 最終的な画像ピクセル寸法 `(width, height)` を返す。
fn upscale_pixel_art_png_if_small(path: &Path) -> Option<(u32, u32)> {
    let file = fs::File::open(path).ok()?;
    let mut decoder = png::Decoder::new(file);
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let w = info.width;
    let h = info.height;
    if w == 0 || h == 0 {
        return None;
    }
    if w >= 512 || h >= 512 {
        return Some((w, h));
    }

    let raw = &buf[..info.buffer_size()];
    let pixel_count = (w as usize) * (h as usize);
    let mut rgba = Vec::with_capacity(pixel_count * 4);
    match info.color_type {
        png::ColorType::Rgba => {
            if raw.len() < pixel_count * 4 {
                return Some((w, h));
            }
            rgba.extend_from_slice(&raw[..pixel_count * 4]);
        }
        png::ColorType::Rgb => {
            if raw.len() < pixel_count * 3 {
                return Some((w, h));
            }
            for chunk in raw[..pixel_count * 3].chunks_exact(3) {
                rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            if raw.len() < pixel_count * 2 {
                return Some((w, h));
            }
            for chunk in raw[..pixel_count * 2].chunks_exact(2) {
                rgba.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
        }
        png::ColorType::Grayscale => {
            if raw.len() < pixel_count {
                return Some((w, h));
            }
            for &g in &raw[..pixel_count] {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        _ => return Some((w, h)),
    }

    let max_dim = w.max(h);
    let scale = 512u32.div_ceil(max_dim).max(2);
    let new_w = w * scale;
    let new_h = h * scale;
    let mut out_rgba = vec![0u8; (new_w as usize) * (new_h as usize) * 4];
    for ny in 0..new_h as usize {
        let sy = ny / (scale as usize);
        let src_row = sy * (w as usize) * 4;
        let dst_row = ny * (new_w as usize) * 4;
        for nx in 0..new_w as usize {
            let sx = nx / (scale as usize);
            let s_idx = src_row + sx * 4;
            let d_idx = dst_row + nx * 4;
            out_rgba[d_idx..d_idx + 4].copy_from_slice(&rgba[s_idx..s_idx + 4]);
        }
    }

    let mut encoded = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut encoded, new_w, new_h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let Ok(mut writer) = encoder.write_header() else {
            return Some((w, h));
        };
        if writer.write_image_data(&out_rgba).is_err() {
            return Some((w, h));
        }
    }
    if fs::write(path, &encoded).is_ok() {
        Some((new_w, new_h))
    } else {
        Some((w, h))
    }
}

fn resolve_game_thumbnail(
    script_path: &Path,
    slug: &str,
    thumbs_dir: &Path,
    mode: ThumbMode,
    frame: u32,
) -> Option<ResolvedThumbnail> {
    if mode == ThumbMode::None {
        return None;
    }

    let stem = script_path.file_stem().and_then(|s| s.to_str()).unwrap_or(slug);
    for ext in ["png", "jpg", "jpeg", "webp"] {
        let mut candidates = vec![script_path.with_extension(ext)];
        if let Some(parent) = script_path.parent() {
            candidates.push(parent.join("thumbs").join(format!("{}.{}", stem, ext)));
        }
        for cand in candidates {
            if cand.is_file() {
                if let Err(e) = fs::create_dir_all(thumbs_dir) {
                    eprintln!("[WARNING] Failed to create thumbs dir: {}", e);
                    return None;
                }
                let dest_name = format!("{}.{}", slug, ext);
                let dest = thumbs_dir.join(&dest_name);
                if let Err(e) = fs::copy(&cand, &dest) {
                    eprintln!(
                        "[WARNING] Failed to copy thumbnail `{}`: {}",
                        cand.display(),
                        e
                    );
                    return None;
                }
                let dims = if ext.eq_ignore_ascii_case("png") {
                    upscale_pixel_art_png_if_small(&dest)
                } else {
                    image::image_dimensions(&dest).ok()
                };
                return Some(ResolvedThumbnail {
                    rel_path: format!("thumbs/{}", dest_name),
                    width: dims.map(|(w, _)| w),
                    height: dims.map(|(_, h)| h),
                });
            }
        }
    }

    if mode == ThumbMode::Manual {
        return None;
    }

    if let Err(e) = fs::create_dir_all(thumbs_dir) {
        eprintln!("[WARNING] Failed to create thumbs dir: {}", e);
        return None;
    }
    let out_name = format!("{}.png", slug);
    let out_png = thumbs_dir.join(&out_name);
    let Ok(exe) = std::env::current_exe() else {
        return None;
    };
    let status = Command::new(exe)
        .arg("run")
        .arg(script_path)
        .arg("-s")
        .arg(&out_png)
        .arg("--frames")
        .arg(frame.to_string())
        .status();

    match status {
        Ok(st) if st.success() && out_png.is_file() => {
            let dims = upscale_pixel_art_png_if_small(&out_png);
            Some(ResolvedThumbnail {
                rel_path: format!("thumbs/{}", out_name),
                width: dims.map(|(w, _)| w),
                height: dims.map(|(_, h)| h),
            })
        }
        Ok(_) => {
            eprintln!(
                "[WARNING] Failed to auto-capture thumbnail for `{}`; falling back to text card.",
                script_path.display()
            );
            None
        }
        Err(e) => {
            eprintln!(
                "[WARNING] Failed to run thumbnail capture for `{}`: {}; falling back to text card.",
                script_path.display(),
                e
            );
            None
        }
    }
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn url_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn render_player_html(
    title: &str,
    pad: Option<bool>,
    static_mode: bool,
    width: u32,
    height: u32,
    home_href: Option<&str>,
    root_prefix: Option<&str>,
    bundle_url: Option<&str>,
    ogp: Option<&OgpMeta>,
) -> String {
    let mut attrs = format!(
        r#"<html lang="ja" data-uk-width="{}" data-uk-height="{}""#,
        width, height
    );
    if static_mode {
        attrs.push_str(r#" data-uk-static="1""#);
    }
    match pad {
        Some(true) => attrs.push_str(r#" data-uk-pad="1""#),
        Some(false) => attrs.push_str(r#" data-uk-pad="0""#),
        None => {}
    }
    if let Some(href) = home_href {
        attrs.push_str(&format!(r#" data-uk-home="{}""#, html_escape(href)));
    }
    if let Some(root) = root_prefix {
        attrs.push_str(&format!(r#" data-uk-root="{}""#, html_escape(root)));
    }
    if let Some(bundle) = bundle_url {
        attrs.push_str(&format!(r#" data-uk-bundle="{}""#, html_escape(bundle)));
    }
    attrs.push('>');

    let esc_title = html_escape(title);
    let title_replacement = if let Some(ogp_meta) = ogp {
        format!(
            "<title>{}</title>\n{}",
            esc_title,
            render_ogp_head_tags(ogp_meta).trim_end_matches('\n')
        )
    } else {
        format!("<title>{}</title>", esc_title)
    };

    let mut html = WEB_INDEX_HTML
        .replacen(r#"<html lang="ja">"#, &attrs, 1)
        .replacen("<title>Usakame Retro Engine</title>", &title_replacement, 1)
        .replacen(
            "Usakame Retro Engine (256x256)",
            &format!("{} ({}x{})", esc_title, width, height),
            1,
        );

    if let Some(root) = root_prefix {
        html = html.replacen(
            r#"<script src="mq_js_bundle.js"></script>"#,
            &format!(r#"<script src="{}mq_js_bundle.js"></script>"#, html_escape(root)),
            1,
        );
    }
    html
}

#[allow(clippy::too_many_arguments)]
fn render_export_player_html(
    title: &str,
    pad: Option<bool>,
    width: u32,
    height: u32,
    home_href: Option<&str>,
    root_prefix: Option<&str>,
    bundle_url: Option<&str>,
    ogp: Option<&OgpMeta>,
) -> String {
    render_player_html(
        title,
        pad,
        true,
        width,
        height,
        home_href,
        root_prefix,
        bundle_url,
        ogp,
    )
}

fn json_escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn render_export_games_json(entries: &[ExportGameEntry]) -> String {
    let mut out = String::from("[\n");
    for (idx, entry) in entries.iter().enumerate() {
        let thumb_json = match &entry.thumb_rel {
            Some(t) => json_escape_str(t),
            None => "null".to_string(),
        };
        let save_key_json = match &entry.save_key {
            Some(k) => json_escape_str(k),
            None => "null".to_string(),
        };
        let url_rel = format!("play/{}.html", url_encode_component(&entry.slug));
        out.push_str("  {\n");
        out.push_str(&format!("    \"slug\": {},\n", json_escape_str(&entry.slug)));
        out.push_str(&format!("    \"title\": {},\n", json_escape_str(&entry.title)));
        out.push_str(&format!(
            "    \"filename\": {},\n",
            json_escape_str(&entry.filename)
        ));
        out.push_str(&format!("    \"url\": {},\n", json_escape_str(&url_rel)));
        out.push_str(&format!("    \"thumb\": {},\n", thumb_json));
        out.push_str(&format!("    \"width\": {},\n", entry.width));
        out.push_str(&format!("    \"height\": {},\n", entry.height));
        out.push_str(&format!("    \"save_key\": {}\n", save_key_json));
        if idx + 1 < entries.len() {
            out.push_str("  },\n");
        } else {
            out.push_str("  }\n");
        }
    }
    out.push_str("]\n");
    out
}

fn render_export_portal_html(
    portal_title: &str,
    entries: &[ExportGameEntry],
    pad: bool,
    portal_css: &[String],
    portal_scripts: &[String],
    ogp: &OgpMeta,
) -> String {
    let esc_portal = html_escape(portal_title);
    let mut cards = String::new();
    for entry in entries {
        let esc_title = html_escape(&entry.title);
        let esc_file = html_escape(&entry.filename);
        let esc_slug = html_escape(&entry.slug);
        let save_key_attr = match &entry.save_key {
            Some(sk) => format!(r#" data-save-key="{}""#, html_escape(sk)),
            None => String::new(),
        };
        let pad_q = if pad { "?pad=1" } else { "" };
        let href = format!("play/{}.html{}", url_encode_component(&entry.slug), pad_q);
        let thumb_html = if let Some(ref thumb_rel) = entry.thumb_rel {
            format!(
                r#"<div class="thumb-wrap"><img src="{}" alt="{}" loading="lazy"></div>"#,
                html_escape(thumb_rel),
                esc_title
            )
        } else {
            String::new()
        };
        let card_class = if entry.thumb_rel.is_some() {
            "card"
        } else {
            "card card-text"
        };
        cards.push_str(&format!(
            r#"<a class="{}" href="{}" data-slug="{}"{}>{}<div class="card-body"><div class="card-title">{}</div><div class="card-meta"><span>{}</span><span class="play-badge">PLAY</span></div></div></a>"#,
            card_class, href, esc_slug, save_key_attr, thumb_html, esc_title, esc_file
        ));
    }

    let ogp_tags = render_ogp_head_tags(ogp);

    let mut extra_css = String::new();
    for css_file in portal_css {
        extra_css.push_str(&format!(
            "    <link rel=\"stylesheet\" href=\"{}\">\n",
            html_escape(&url_encode_component(css_file))
        ));
    }
    let mut extra_scripts = String::new();
    for js_file in portal_scripts {
        extra_scripts.push_str(&format!(
            "    <script src=\"{}\"></script>\n",
            html_escape(&url_encode_component(js_file))
        ));
    }

    format!(
        r##"<!DOCTYPE html>
<html lang="ja">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
    <meta name="theme-color" content="#0d1117">
    {favicon}
    <title>{title}</title>
{ogp_tags}    <style>
        * {{ box-sizing: border-box; }}
        body {{
            margin: 0;
            padding: 20px 16px 40px;
            background: #0d1117;
            color: #fff1e8;
            font-family: monospace;
            min-height: 100dvh;
        }}
        header {{
            max-width: 1080px;
            margin: 0 auto 20px;
            display: flex;
            align-items: baseline;
            justify-content: space-between;
            gap: 12px;
            border-bottom: 2px solid #5f574f;
            padding-bottom: 10px;
        }}
        h1 {{
            margin: 0;
            font-size: 20px;
            color: #fff1e8;
        }}
        .count {{
            font-size: 13px;
            color: #29adff;
        }}
        .grid {{
            max-width: 1080px;
            margin: 0 auto;
            display: grid;
            grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
            gap: 16px;
        }}
        .card {{
            display: flex;
            flex-direction: column;
            text-decoration: none;
            color: inherit;
            background: #161b22;
            border: 2px solid #5f574f;
            border-radius: 6px;
            overflow: hidden;
            transition: transform 0.1s, border-color 0.1s;
        }}
        .card:hover, .card:focus-visible {{
            border-color: #29adff;
            transform: translateY(-2px);
            outline: none;
        }}
        .thumb-wrap {{
            width: 100%;
            aspect-ratio: 1 / 1;
            background: #000000;
            display: flex;
            align-items: center;
            justify-content: center;
            border-bottom: 1px solid #5f574f;
        }}
        .thumb-wrap img {{
            width: 100%;
            height: 100%;
            object-fit: contain;
            image-rendering: pixelated;
            image-rendering: crisp-edges;
        }}
        .card-body {{
            padding: 12px;
            display: flex;
            flex-direction: column;
            gap: 8px;
            flex: 1;
            justify-content: space-between;
        }}
        .card-text .card-body {{
            min-height: 96px;
        }}
        .card-title {{
            font-size: 15px;
            font-weight: bold;
            color: #fff1e8;
            word-break: break-word;
        }}
        .card-meta {{
            display: flex;
            align-items: center;
            justify-content: space-between;
            gap: 8px;
            font-size: 11px;
            color: #c2c3c7;
        }}
        .play-badge {{
            background: #1d2b53;
            color: #29adff;
            border: 1px solid #29adff;
            border-radius: 3px;
            padding: 2px 6px;
            font-weight: bold;
        }}
        @media (max-width: 520px) {{
            body {{
                padding: 14px 10px 28px;
            }}
            header {{
                margin-bottom: 14px;
            }}
            h1 {{
                font-size: 17px;
            }}
            .grid {{
                grid-template-columns: repeat(2, minmax(0, 1fr));
                gap: 10px;
            }}
            .card-body {{
                padding: 8px;
                gap: 6px;
            }}
            .card-title {{
                font-size: 13px;
            }}
            .card-meta {{
                font-size: 10px;
            }}
        }}
    </style>
{extra_css}</head>
<body>
    <header>
        <h1>{title}</h1>
        <span class="count">{count} games</span>
    </header>
    <main class="grid">
        {cards}
    </main>
{extra_scripts}</body>
</html>
"##,
        favicon = INLINE_FAVICON_TAG,
        title = esc_portal,
        ogp_tags = ogp_tags,
        count = entries.len(),
        cards = cards,
        extra_css = extra_css,
        extra_scripts = extra_scripts
    )
}

fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

/// 圧縮済みの `examples_archive.bin` バイト列を展開し、`(ファイル名, 内容)` のリストを返す。
pub fn unpack_examples_archive(compressed: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut decoder = flate2::read::ZlibDecoder::new(compressed);
    let mut raw = Vec::new();
    decoder
        .read_to_end(&mut raw)
        .map_err(|e| format!("Failed to decompress examples archive: {}", e))?;

    if raw.len() < 4 {
        return Err("Invalid examples archive (too short)".to_string());
    }
    let count = u32::from_le_bytes(raw[0..4].try_into().unwrap()) as usize;
    let mut pos = 4;
    let mut entries = Vec::with_capacity(count);

    for _ in 0..count {
        if pos + 4 > raw.len() {
            return Err("Corrupted examples archive (unexpected EOF reading name len)".to_string());
        }
        let name_len = u32::from_le_bytes(raw[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        if pos + name_len > raw.len() {
            return Err("Corrupted examples archive (unexpected EOF reading name)".to_string());
        }
        let name = String::from_utf8(raw[pos..pos + name_len].to_vec())
            .map_err(|e| format!("Invalid UTF-8 filename in archive: {}", e))?;
        pos += name_len;

        if pos + 4 > raw.len() {
            return Err("Corrupted examples archive (unexpected EOF reading data len)".to_string());
        }
        let data_len = u32::from_le_bytes(raw[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        if pos + data_len > raw.len() {
            return Err("Corrupted examples archive (unexpected EOF reading data)".to_string());
        }
        let data = raw[pos..pos + data_len].to_vec();
        pos += data_len;

        entries.push((name, data));
    }

    Ok(entries)
}

/// 圧縮アーカイブを指定ディレクトリに展開する共通ヘルパー。
fn extract_archive_to_dir(archive_bytes: &[u8], dest_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = unpack_examples_archive(archive_bytes)?;
    fs::create_dir_all(dest_dir).map_err(|e| {
        format!(
            "Failed to create directory `{}`: {}",
            dest_dir.display(),
            e
        )
    })?;

    let mut written = Vec::with_capacity(entries.len());
    for (name, bytes) in entries {
        let out_path = dest_dir.join(&name);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!("Failed to create directory `{}`: {}", parent.display(), e)
            })?;
        }
        fs::write(&out_path, &bytes)
            .map_err(|e| format!("Failed to write `{}`: {}", out_path.display(), e))?;
        written.push(out_path);
    }
    Ok(written)
}

/// 指定ディレクトリに `examples/PROJECT_EXAMPLES` で許可された `examples/` ファイルを展開する。
pub fn extract_examples_to_dir(dest_dir: &Path) -> Result<Vec<PathBuf>, String> {
    extract_archive_to_dir(EMBEDDED_EXAMPLES_ARCHIVE, dest_dir)
}

/// 指定ディレクトリに `.agents/skills/PROJECT_SKILLS` で許可されたスキルを展開する。
pub fn extract_project_skills_to_dir(dest_dir: &Path) -> Result<Vec<PathBuf>, String> {
    extract_archive_to_dir(EMBEDDED_SKILLS_ARCHIVE, dest_dir)
}

/// `PROJECT_SKILLS` / `PROJECT_EXAMPLES` 形式のマニフェスト文字列から対象名一覧をパースする。
pub fn parse_manifest_entries(manifest: &str) -> Vec<&str> {
    manifest
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

/// `PROJECT_SKILLS` マニフェスト文字列から配布対象のスキル名一覧をパースする。
pub fn parse_project_skills_manifest(manifest: &str) -> Vec<&str> {
    parse_manifest_entries(manifest)
}

/// `PROJECT_EXAMPLES` マニフェスト文字列から同梱対象のサンプルファイル名一覧をパースする。
pub fn parse_project_examples_manifest(manifest: &str) -> Vec<&str> {
    parse_manifest_entries(manifest)
}

/// `uk examples [dest_dir]` の実装
pub fn cmd_examples(dest_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let written = extract_examples_to_dir(dest_dir)?;
    println!(
        "Extracted {} example files to `{}`!",
        written.len(),
        dest_dir.display()
    );
    println!("Try running an example:");
    println!(
        "  uk run {}/platformer.rb",
        dest_dir.to_string_lossy().replace('\\', "/")
    );
    println!(
        "  uk run {}/survivors.rb",
        dest_dir.to_string_lossy().replace('\\', "/")
    );
    Ok(written)
}

const PROJECT_GITIGNORE: &str = "\
# Usakame generated files
/screenshots/
/*_packed.rb
/*.exe
/*.wasm

# AI / Reference files (untracked)
/refs/
";

const TEMPLATE_MINIMAL_RB: &str = r#"# ==============================================================================
# 🐰 {{PROJECT_TITLE}}
# ==============================================================================

config(
  width: 256,
  height: 256,
  scale: 2,
  title: "{{PROJECT_TITLE}}"
)

$frame = 0

def update
  $frame += 1
end

def draw
  cls(1)
  print_text("HELLO USAKAME!", 72, 110, 7)
  spr("🐰", 120, 128 + (sin($frame * 0.1) * 4).to_i)
end
"#;

const TEMPLATE_STARTER_CODE_RB: &str = r#"# ==============================================================================
# 🐰 {{PROJECT_TITLE}}
# ------------------------------------------------------------------------------
# Run:            uk run game.rb
# Preview Assets: uk preview game.rb
# Edit Sprites:   uk edit game.rb
# Build EXE:      uk build game.rb
# Web Browser:    uk browser game.rb
# ==============================================================================

config(
  width: 256,
  height: 256,
  scale: 2,
  title: "{{PROJECT_TITLE}}"
)

$px = 120.0
$py = 120.0
$facing_left = false
$frame = 0

def can_move_to?(nx, ny)
  corners = [
    [nx + 2, ny + 2],
    [nx + 13, ny + 2],
    [nx + 2, ny + 13],
    [nx + 13, ny + 13]
  ]
  corners.each do |pt|
    tx = (pt[0] / 16).to_i
    ty = (pt[1] / 16).to_i
    return false if tx < 0 || tx >= 16 || ty < 0 || ty >= 16
    return false if mget(tx, ty) == 2
  end
  true
end

def update
  $frame += 1

  speed = 1.5
  dx = 0.0
  dy = 0.0

  if btn(:left)
    dx -= speed
    $facing_left = true
  end
  if btn(:right)
    dx += speed
    $facing_left = false
  end
  dy -= speed if btn(:up)
  dy += speed if btn(:down)

  if dx != 0.0 && can_move_to?($px + dx, $py)
    $px += dx
  end
  if dy != 0.0 && can_move_to?($px, $py + dy)
    $py += dy
  end

  if btnp(1)
    sfx(0)
  end
end

def draw
  cls(1)

  # Draw 16x16 tilemap
  map(0, 0, 0, 0, 16, 16)

  # Draw player sprite
  moving = btn(:left) || btn(:right) || btn(:up) || btn(:down)
  bob = (moving && ($frame / 6) % 2 == 1) ? -1 : 0
  spr(0, $px, $py + bob, $facing_left, false)

  # Header UI
  rectfill(0, 0, 256, 14, 0)
  print_text("{{PROJECT_TITLE}}", 6, 3, 7)
  print_text("ARROWS:MOVE Z:ACT", 114, 3, 10)
end
"#;

const TEMPLATE_STARTER_SPR: &str = "\
@SPRITE 0
....77....77....
...7EE7..7EE7...
...7EE7..7EE7...
...7777..7777...
...7777777777...
..777777777777..
.77707777770777.
.77707777770777.
.777777EE777777.
..777777777777..
...8888AA8888...
..778888888877..
..77.777777.77..
....777..777....
...777....777...
................

@SPRITE 1
3333333333333333
33B3333333333B33
3333333333333333
3333333B33333333
3333333333333333
3B33333333333333
33333333333B3333
3333333333333333
3333B33333333333
3333333333333333
333333333B333333
33333333333333B3
33B3333333333333
333333B333333333
3333333333333333
3333333333333333

@SPRITE 2
.....BBBBBB.....
...BBBBBBBBBB...
..BBBB3333BBBB..
.BBBB33BB33BBBB.
.BBB33BBBB33BBB.
.BBB3BBBBBB3BBB.
.BBBBBBBBBBBBBB.
..BBBB3333BBBB..
...BBBBBBBBBB...
.....334433.....
......4444......
......4444......
.....444444.....
....33333333....
...3333333333...
................

@SPRITE 3
3333333333333333
3333333333333333
3333337733333333
333337AA73333333
3333337733333333
333333BB33333333
33333B33B3333333
3333333333333333
3333333333773333
3333333337EE7333
3333333333773333
3333333333BB3333
333333333B33B333
3333333333333333
3333333333333333
3333333333333333
";

const TEMPLATE_STARTER_MAP: &str = "\
@MAP 0 0
2222222222222222
2111111111111112
2131111111111312
2111111111111112
2111221111221112
2111111111111112
2111111331111112
2111111111111112
2111111111111112
2111111331111112
2111111111111112
2111221111221112
2111111111111112
2131111111111312
2111111111111112
2222222222222222
";

const TEMPLATE_STARTER_SFX: &str = "\
@SFX 0
square T180 L16 c5 e5 g5 c6
";

const PROJECT_AGENTS_MD: &str = r#"# AGENTS.md ({{PROJECT_TITLE}})

このプロジェクトはゲームエンジン **Usakame (`uk`)** で作成された Ruby ゲームプロジェクトです。
AI エージェントがコードの生成・編集・デバッグを行う際は、以下のガイドラインを必ず遵守してください。

---

## 1. ドキュメント（編集前に必ず確認すること）

Usakame のスクリプト実行環境は軽量 Ruby VM **mrubyedge** です。標準の CRuby とは利用できる組み込みメソッドが異なります。
コードを記述する前に必ず以下のローカルドキュメントを参照してください。

* **[docs/mrubyedge_api.md](docs/mrubyedge_api.md)**: mrubyedge で利用可能な Ruby 標準クラス・メソッド一覧、および未実装メソッドと代替コード集。
* **[docs/api.md](docs/api.md)**: Usakame エンジン固有の描画・入力・タイルマップ・バンク・サウンド API（`cls`, `spr`, `blt`, `btn`, `map`, `sfx`, `music` 等）。
* **[.agents/skills/usakame-gamedev/SKILL.md](.agents/skills/usakame-gamedev/SKILL.md)**: コンセプト設計・不変条件（`uk_verify` / `check_balance`）・複数シード統計調整・手触り仕上げまでを回す自律ゲーム開発ワークフロースキル。
* **[.agents/skills/usakame-sprite/SKILL.md](.agents/skills/usakame-sprite/SKILL.md)** / **[usakame-sprite-fast](.agents/skills/usakame-sprite-fast/SKILL.md)**: スプライト（`@SPRITE`）やカスタムパレット（`@PALETTE`）生成用のスキルガイド。
* **`refs/examples/*.rb`**（存在する場合、または `uk examples refs/examples` でいつでも展開可能）: 実践的なサンプルゲーム群（アクション、サバイバー、RPG、エディタ等）。

---

## 2. ⚠️ Ruby コード作成・編集時の絶対ルール（最重要）

Usakame は **mrubyedge v2.2.0（`ruby-compat` 有効）** を採用しているため、`Array#sample` / `shuffle` / `reverse` / `delete` / `dig`、`Hash#key?` / `fetch` / `dig`、`String#gsub` / `sub` / `reverse`、`Integer#upto` / `downto` / `even?` / `odd?` 等は利用可能です。
一方、以下のメソッド・構文は **mrubyedge に存在しないため呼び出すと `NoMethodError` 等でクラッシュします**。必ず記載の代替パターンを使用してください。

* ❌ `array.compact!` / `shuffle!`（一部破壊的版は未実装） → ⭕ 非破壊版を再代入（`array = array.compact` / `array = array.shuffle`）
* ❌ `hash.include?(k)` → ⭕ **`hash.key?(k)`** または **`hash.has_key?(k)`**
* ❌ `hash.select` / `reject` → ⭕ 手動ループ（`res = {}; hash.each { |k, v| res[k] = v if ... }`）
* ❌ `sleep(sec)` / `Time.now` → ⭕ ゲームループ（毎フレーム呼ばれる `update`）内のフレームカウンタ変数で制御
* ❌ `require` / `load` / `eval` → ⭕ 単一スクリプト構成で記述する
* ❌ `:"prefix_#{x}"`（動的シンボル補間） → ⭕ `"prefix_#{x}".to_sym` またはシンボルリテラルのハッシュテーブルを使用
* ❌ `[[a, b]].each do |x, y|`（ブロック引数の配列展開非対応）→ ⭕ `each do |pair| x = pair[0]; y = pair[1]` で添字アクセスする

### タイルマップ API（`mget` / `mset` / `mdel`）のルール
* **空マスの取得**: `mget(x, y)` は空マス・未設定セルに対して **`nil`** を返します（`-1` ではありません）。
  * ⭕ `if mget(x, y)` でタイルが存在するか判定できます（0番タイルも真になります）。
  * ❌ `if mget(x, y) > 0` や `if mget(x, y) != -1` と書かないこと。
* **タイルの消去**: 消去には **`mdel(x, y)`** または **`mset(x, y, nil)`** を使用してください（`-1` を渡すと `ArgumentError` になります）。

---

## 3. 実行・テスト・AI による自動視覚検証コマンド

* **🤖 高速ヘッドレス検証（構文 & 60フレーム実行チェック、推奨）**:
  GUI ウィンドウを開かずに一瞬（0.1秒未満）で構文エラーや実行時例外（`NoMethodError` 等）を検証できます：
  ```bash
  uk check game.rb
  # ガチャキーモード（方向キー・パッドボタンの擬似連打テスト）
  uk check game.rb -g --frames 120
  # 実行時引数（--arg / key=val）で後半ステージやボス戦へ直行して検証
  uk check game.rb stage=4 --arg god -g
  # レイアウトはみ出し・未使用リソース等の [WARNING] を失敗扱いにする厳格モード
  uk check game.rb --strict
  # 決定論的な入力スクリプト再生・乱数シード固定・状態トレース・プレイ統計
  uk check game.rb --inputs play.json --seed 42 --trace trace.json --trace-vars px,py,hp --stats
  # 複数シード一括シミュレーション（--no-draw で draw をスキップし高速に mean/min/max/median を集計）
  uk check game.rb scene=play bot=human --seeds 1..20 --frames 1800 --no-draw --stats
  ```
  コードを生成・編集した直後は、まずこのコマンドを実行してクラッシュしないことを確認してください。
* **ゲームの起動（ホットリロード対応）＆ 人間プレイの入力録画**:
  ```bash
  uk run game.rb
  # 人間プレイの入力を --inputs 互換 JSON（シード付き・RLE圧縮）へ録画（終了時または F10 で保存）
  uk run game.rb --record play.json
  ```
* **ライブアセットプレビュー / 内蔵スプライトエディタ**:
  ```bash
  uk preview game.rb       # SPR / SFX / MAP 統合ライブプレビューウィンドウを起動
  uk edit game.rb          # 内蔵スプライトエディタを起動
  ```
* **🤖 AI エージェントによる自動動作確認 & スクリーンショット / アセット検証**:
  画面の描画結果を画像として自律確認したい場合は、以下を実行すると指定フレーム後に PNG を保存して自動終了します（`-s` のパスを省略すると `screenshots/screenshot_001.png` へ自動連番保存されます）：
  ```bash
  uk run game.rb -s --frames 60
  # 明示パス指定も可能
  uk run game.rb --screenshot screenshots/check.png --frames 60
  # 連続フレームのフィルムストリップ PNG を 1 枚に合成して動き・手触りを目視確認
  uk run game.rb --inputs play.json --strip --frames 1..120 --step 10
  ```
  また、スプライト・サウンド・タイルマップ単体をヘッドレス検証・画像出力する場合は、**必ず `-s`（自動連番またはパス指定）、`--wav`、`--no-play`、または `--check-only` を付与してください**（これらのフラグを省略すると人間向けの対話ライブプレビューウィンドウが起動して待機します）：
  ```bash
  uk spr game.rb -s                # screenshots/game_sprites_001.png に連番出力して即終了
  uk spr game.rb :hero -s          # 単体スプライトを連番 PNG 出力
  uk map game.rb -s                # screenshots/game_map_001.png に連番出力して即終了
  uk sfx game.rb --check-only -q   # 全 @SFX / @MUSIC の無音・音割れ・曲長ズレ検証のみ実行
  uk sfx game.rb :bgm --wav        # screenshots/game_bgm_001.wav に WAV 連番出力
  ```
  コードを変更した後はこれらのコマンドでクラッシュがないか・描画やアセットが意図通りかを自律的に確認してください。
* **リソース分離・結合・配布ビルド**:
  ```bash
  uk unpack game.rb        # __END__ リソースを .spr / .map / .sfx に分離
  uk pack game.rb          # .spr / .map / .sfx を game.rb の __END__ に統合
  uk build game.rb         # 単一実行ファイル (.exe) を生成
  uk browser game.rb       # ブラウザ (WASM) でホットリロード実行
  ```
"#;

/// テンプレート名に対応する埋め込みサンプルスクリプトの stem 名を解決する
fn resolve_example_template_stem(template_lower: &str) -> Option<&str> {
    match template_lower {
        "default" | "starter" | "minimal" | "empty" | "split" => None,
        other => Some(other.strip_suffix(".rb").unwrap_or(other)),
    }
}

/// `uk new <dir>` / `uk init [dir]` の実装
pub fn cmd_new(opts: &NewProjectOptions) -> Result<Vec<PathBuf>, String> {
    cmd_new_with_generator(opts, |prompt, title| {
        crate::llm::generate_verified_game_rb(
            prompt,
            title,
            opts.api_key.as_deref(),
            opts.model.as_deref(),
        )
    })
}

/// 任意の LLM 生成関数（テスト時のモック等）を注入可能な `uk new` 実装
pub fn cmd_new_with_generator<G>(
    opts: &NewProjectOptions,
    mut generator: G,
) -> Result<Vec<PathBuf>, String>
where
    G: FnMut(&str, &str) -> Result<(String, usize), String>,
{
    let dir = &opts.project_dir;
    let game_rb_path = dir.join("game.rb");
    if game_rb_path.exists() {
        return Err(format!(
            "`{}` already exists. Aborting so existing files are not overwritten.",
            game_rb_path.display()
        ));
    }

    fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create directory `{}`: {}", dir.display(), e))?;

    let project_title = resolve_project_title(dir);

    let mut created_files = Vec::new();

    // 1. .gitignore
    let gitignore_path = dir.join(".gitignore");
    if !gitignore_path.exists() {
        fs::write(&gitignore_path, PROJECT_GITIGNORE)
            .map_err(|e| format!("Failed to write `{}`: {}", gitignore_path.display(), e))?;
        created_files.push(gitignore_path);
    }

    // 2. game.rb (LLM生成 / 埋め込みサンプルテンプレート / 標準テンプレート)
    let tpl_lower = opts.template.to_ascii_lowercase();
    if let Some(ref prompt_text) = opts.prompt {
        let (generated_rb, attempts) = generator(prompt_text, &project_title)?;
        println!(
            "✨ Generated and verified `game.rb` in {} attempt(s)!",
            attempts
        );
        if opts.split {
            let (code_only, tail_only) = crate::bundle::split_ruby_source_and_tail(&generated_rb);
            fs::write(&game_rb_path, format!("{}\n", code_only.trim_end()))
                .map_err(|e| format!("Failed to write `{}`: {}", game_rb_path.display(), e))?;
            created_files.push(game_rb_path.clone());

            if !tail_only.trim().is_empty() {
                let tmp_packed = dir.join("__tmp_full_game.rb");
                fs::write(&tmp_packed, &generated_rb).ok();
                let _ = crate::bundle::unpack_script_to_files(&game_rb_path);
                let _ = fs::remove_file(&tmp_packed);
                // Write full first, unpack, then strip __END__
                fs::write(&game_rb_path, &generated_rb).ok();
                if let Ok(unpacked) = crate::bundle::unpack_script_to_files(&game_rb_path) {
                    created_files.extend(unpacked);
                }
                fs::write(&game_rb_path, format!("{}\n", code_only.trim_end())).ok();
            }
        } else {
            fs::write(&game_rb_path, &generated_rb)
                .map_err(|e| format!("Failed to write `{}`: {}", game_rb_path.display(), e))?;
            created_files.push(game_rb_path);
        }
    } else if let Some(example_stem) = resolve_example_template_stem(&tpl_lower) {
        let entries = unpack_examples_archive(EMBEDDED_EXAMPLES_ARCHIVE)?;
        let target_rb_name = format!("{}.rb", example_stem);
        let found_rb = entries
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&target_rb_name));

        let Some((_, rb_bytes)) = found_rb else {
            return Err(format!(
                "Unknown template `{}`. Available templates: default, minimal, split, or examples/<name>",
                opts.template
            ));
        };

        let rb_str = String::from_utf8_lossy(rb_bytes).to_string();
        fs::write(&game_rb_path, &rb_str)
            .map_err(|e| format!("Failed to write `{}`: {}", game_rb_path.display(), e))?;
        created_files.push(game_rb_path.clone());

        // 同梱の関連アセット (例: platformer_bg.png, tiny_dungeon.png, split_game.spr 等) もコピー
        for (name, data) in &entries {
            if name.eq_ignore_ascii_case(&target_rb_name) {
                continue;
            }
            if name.starts_with(example_stem) {
                let ext = Path::new(name)
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                let dest_file = if matches!(ext, "spr" | "map" | "sfx" | "res")
                    && name.eq_ignore_ascii_case(&format!("{}.{}", example_stem, ext))
                {
                    dir.join(format!("game.{}", ext))
                } else {
                    dir.join(name)
                };
                fs::write(&dest_file, data)
                    .map_err(|e| format!("Failed to write `{}`: {}", dest_file.display(), e))?;
                created_files.push(dest_file);
            }
        }

        if opts.split {
            let (code_only, tail_only) = crate::bundle::split_ruby_source_and_tail(&rb_str);
            if !tail_only.trim().is_empty() {
                if let Ok(unpacked) = crate::bundle::unpack_script_to_files(&game_rb_path) {
                    created_files.extend(unpacked);
                }
                fs::write(&game_rb_path, format!("{}\n", code_only.trim_end())).ok();
            }
        }
    } else {
        let code_body = if tpl_lower == "minimal" || tpl_lower == "empty" {
            TEMPLATE_MINIMAL_RB.replace("{{PROJECT_TITLE}}", &project_title)
        } else {
            TEMPLATE_STARTER_CODE_RB.replace("{{PROJECT_TITLE}}", &project_title)
        };

        if opts.split {
            fs::write(&game_rb_path, &code_body)
                .map_err(|e| format!("Failed to write `{}`: {}", game_rb_path.display(), e))?;
            created_files.push(game_rb_path);

            let spr_path = dir.join("game.spr");
            fs::write(&spr_path, TEMPLATE_STARTER_SPR)
                .map_err(|e| format!("Failed to write `{}`: {}", spr_path.display(), e))?;
            created_files.push(spr_path);

            let map_path = dir.join("game.map");
            fs::write(&map_path, TEMPLATE_STARTER_MAP)
                .map_err(|e| format!("Failed to write `{}`: {}", map_path.display(), e))?;
            created_files.push(map_path);

            let sfx_path = dir.join("game.sfx");
            fs::write(&sfx_path, TEMPLATE_STARTER_SFX)
                .map_err(|e| format!("Failed to write `{}`: {}", sfx_path.display(), e))?;
            created_files.push(sfx_path);
        } else if tpl_lower == "minimal" || tpl_lower == "empty" {
            fs::write(&game_rb_path, &code_body)
                .map_err(|e| format!("Failed to write `{}`: {}", game_rb_path.display(), e))?;
            created_files.push(game_rb_path);
        } else {
            let full_game_rb = format!(
                "{}\n__END__\n{}\n{}\n{}",
                code_body.trim_end(),
                TEMPLATE_STARTER_SPR.trim_end(),
                TEMPLATE_STARTER_MAP.trim_end(),
                TEMPLATE_STARTER_SFX
            );
            fs::write(&game_rb_path, full_game_rb)
                .map_err(|e| format!("Failed to write `{}`: {}", game_rb_path.display(), e))?;
            created_files.push(game_rb_path);
        }
    }

    // 3. AI Agent Docs (default ON, skipped if --minimal)
    if !opts.minimal {
        let docs = write_project_docs(dir, &project_title)?;
        created_files.extend(docs);
    }

    // 4. Reference examples (--with-refs)
    if opts.with_refs {
        let refs_examples_dir = dir.join("refs").join("examples");
        let extracted = extract_examples_to_dir(&refs_examples_dir)?;
        created_files.extend(extracted);
    }

    println!("🐰 Created new Usakame project in `{}`!", dir.display());
    for f in &created_files {
        if !f.components().any(|c| c.as_os_str() == "refs") {
            println!("  + {}", f.display());
        }
    }
    if opts.with_refs {
        println!(
            "  + {}/refs/examples/* (bundled reference examples)",
            dir.display()
        );
    }
    println!("\nNext steps:");
    if dir != Path::new(".") {
        println!("  cd {}", dir.display());
    }
    println!("  uk run                 # Run the game with live hot-reload");
    println!("  uk preview             # Open live asset preview (SPR / SFX / MAP)");
    println!("  uk edit                # Open built-in Sprite Editor");

    Ok(created_files)
}

/// プロジェクトディレクトリからプロジェクト表示用タイトル（大文字）を推測する
pub fn resolve_project_title(dir: &Path) -> String {
    dir.file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty() && *s != ".")
        .or_else(|| {
            std::env::current_dir()
                .ok()
                .and_then(|c| c.file_name().and_then(|s| s.to_str()).map(String::from))
                .as_deref()
                .map(|_| "Usakame Game")
        })
        .unwrap_or("Usakame Game")
        .to_uppercase()
}

/// プロジェクトディレクトリに AGENTS.md、docs/（api.md, mrubyedge_api.md）、および許可された .agents/skills/ を書き込む
pub fn write_project_docs(dir: &Path, project_title: &str) -> Result<Vec<PathBuf>, String> {
    let mut written_files = Vec::new();

    fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create directory `{}`: {}", dir.display(), e))?;

    let agents_md_path = dir.join("AGENTS.md");
    let agents_content = PROJECT_AGENTS_MD.replace("{{PROJECT_TITLE}}", project_title);
    fs::write(&agents_md_path, agents_content)
        .map_err(|e| format!("Failed to write `{}`: {}", agents_md_path.display(), e))?;
    written_files.push(agents_md_path);

    let docs_dir = dir.join("docs");
    fs::create_dir_all(&docs_dir)
        .map_err(|e| format!("Failed to create `{}`: {}", docs_dir.display(), e))?;

    let api_md_path = docs_dir.join("api.md");
    fs::write(&api_md_path, EMBEDDED_API_MD)
        .map_err(|e| format!("Failed to write `{}`: {}", api_md_path.display(), e))?;
    written_files.push(api_md_path);

    let mruby_md_path = docs_dir.join("mrubyedge_api.md");
    fs::write(&mruby_md_path, EMBEDDED_MRUBYEDGE_API_MD)
        .map_err(|e| format!("Failed to write `{}`: {}", mruby_md_path.display(), e))?;
    written_files.push(mruby_md_path);

    let skills_root = dir.join(".agents").join("skills");
    let extracted_skills = extract_project_skills_to_dir(&skills_root)?;
    written_files.extend(extracted_skills);

    Ok(written_files)
}

/// `uk update-docs [dir]` の実装（既存プロジェクトの AGENTS.md、docs/、および .agents/skills/ を最新化）
pub fn cmd_update_docs(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let project_title = resolve_project_title(dir);
    let files = write_project_docs(dir, &project_title)?;

    println!(
        "✨ Updated AGENTS.md, docs/, and .agents/skills/ in `{}`:",
        dir.display()
    );
    for f in &files {
        println!("  - {}", f.display());
    }

    Ok(files)
}

/// プロンプト文字列から安全で使いやすいスクリプトファイル名（拡張子除くstem）を導出する
pub fn prompt_to_file_stem(prompt: &str) -> String {
    let mut stem = String::new();
    let mut last_was_sep = false;

    for ch in prompt.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                stem.push(lower);
            }
            last_was_sep = false;
        } else if !last_was_sep && !stem.is_empty() {
            stem.push('_');
            last_was_sep = true;
        }
        if stem.chars().count() >= 30 {
            break;
        }
    }

    let trimmed = stem.trim_end_matches('_');
    if trimmed.is_empty() {
        "game".to_string()
    } else {
        trimmed.to_string()
    }
}

/// 指定したパスが既に存在する場合、上書きせず連番（`_2.rb`, `_3.rb` ...）を付与した空いているパスを返す
pub fn resolve_unique_script_path(base_path: &Path) -> PathBuf {
    if !base_path.exists() {
        return base_path.to_path_buf();
    }
    let parent = base_path.parent();
    let stem = base_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("game");
    let ext = base_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("rb");

    let mut index = 2;
    loop {
        let candidate_name = format!("{}_{}.{}", stem, index, ext);
        let candidate_path = match parent {
            Some(p) if !p.as_os_str().is_empty() => p.join(&candidate_name),
            _ => PathBuf::from(&candidate_name),
        };
        if !candidate_path.exists() {
            return candidate_path;
        }
        index += 1;
    }
}

/// Rubyコードのコメント行から `# filename: <name>.rb` 等の推奨ファイル名stemを抽出する
pub fn extract_filename_from_ruby_code(code: &str) -> Option<String> {
    for line in code.lines().take(30) {
        let trimmed = line.trim();
        let comment = if let Some(c) = trimmed.strip_prefix('#') {
            c.trim()
        } else if let Some(c) = trimmed.strip_prefix("//") {
            c.trim()
        } else {
            continue;
        };

        let lower = comment.to_ascii_lowercase();
        let raw_val = if lower.starts_with("filename:") {
            Some(&comment["filename:".len()..])
        } else if lower.starts_with("filename=") {
            Some(&comment["filename=".len()..])
        } else if lower.starts_with("file:") {
            Some(&comment["file:".len()..])
        } else if lower.starts_with("file=") {
            Some(&comment["file=".len()..])
        } else if lower.starts_with("script:") {
            Some(&comment["script:".len()..])
        } else {
            None
        };

        if let Some(val) = raw_val {
            let cleaned = val.trim().trim_matches(|c| c == '`' || c == '"' || c == '\'');
            let cleaned = cleaned.strip_suffix(".rb").unwrap_or(cleaned);
            let stem = prompt_to_file_stem(cleaned);
            if !stem.is_empty() && stem != "game" {
                return Some(stem);
            }
        }
    }
    None
}

/// `uk generate "<prompt>" [-o <script.rb>]` のジェネレータ抽象化実装（テスト容易化用）
pub fn cmd_generate_with_generator<F>(
    prompt: &str,
    output_path: Option<&Path>,
    generator: F,
) -> Result<PathBuf, String>
where
    F: FnOnce(&str, &str) -> Result<(String, usize), String>,
{
    let initial_title = match output_path {
        Some(p) => p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Usakame Game")
            .replace('_', " ")
            .to_uppercase(),
        None => prompt_to_file_stem(prompt)
            .replace('_', " ")
            .to_uppercase(),
    };

    let (generated_rb, attempts) = generator(prompt, &initial_title)?;

    let target_path = match output_path {
        Some(p) => p.to_path_buf(),
        None => {
            let stem = extract_filename_from_ruby_code(&generated_rb)
                .unwrap_or_else(|| prompt_to_file_stem(prompt));
            let base_path = PathBuf::from(format!("{}.rb", stem));
            resolve_unique_script_path(&base_path)
        }
    };

    if let Some(parent) = target_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory `{}`: {}", parent.display(), e))?;
    }
    fs::write(&target_path, &generated_rb)
        .map_err(|e| format!("Failed to write `{}`: {}", target_path.display(), e))?;
    println!(
        "✨ Generated and verified `{}` in {} attempt(s)!",
        target_path.display(),
        attempts
    );
    Ok(target_path)
}

/// `uk generate "<prompt>" [-o <script.rb>]` の実装
pub fn cmd_generate(
    prompt: &str,
    output_path: Option<&Path>,
    model: Option<&str>,
    api_key: Option<&str>,
) -> Result<PathBuf, String> {
    cmd_generate_with_generator(prompt, output_path, |p, title| {
        crate::llm::generate_verified_game_rb(p, title, api_key, model)
    })
}

fn parse_save_init_args(args: &[String]) -> Result<CliAction, String> {
    let mut script_path: Option<PathBuf> = None;
    let mut save_id: Option<String> = None;
    let mut rotate = false;
    let mut print_only = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--id" | "--save-id" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "Missing value after `--id`".to_string())?;
                save_id = Some(val.clone());
            }
            "--rotate" | "--reset-salt" => {
                rotate = true;
            }
            "--print" | "-p" => {
                print_only = true;
            }
            arg if arg.starts_with('-') => {
                return Err(format!("Unknown option for `uk save-init`: {}", arg));
            }
            arg => {
                if script_path.is_none() {
                    script_path = Some(PathBuf::from(arg));
                } else {
                    return Err(format!("Unexpected extra argument for `uk save-init`: {}", arg));
                }
            }
        }
        i += 1;
    }
    Ok(CliAction::SaveInit {
        script_path,
        save_id,
        rotate,
        print_only,
    })
}

fn replace_config_key_value(segment: &str, key: &str, new_val: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let key_bytes = key.as_bytes();
    let mut i = 0;
    while i + key_bytes.len() < bytes.len() {
        if &bytes[i..i + key_bytes.len()] == key_bytes {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_';
            if prev_ok {
                let mut j = i + key_bytes.len();
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b':' {
                    j += 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                        let quote = bytes[j];
                        let val_start = j + 1;
                        let mut val_end = val_start;
                        while val_end < bytes.len() && bytes[val_end] != quote {
                            val_end += 1;
                        }
                        if val_end < bytes.len() {
                            let mut out = String::with_capacity(segment.len() + new_val.len());
                            out.push_str(&segment[..val_start]);
                            out.push_str(new_val);
                            out.push_str(&segment[val_end..]);
                            return Some(out);
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn has_config_key(segment: &str, key: &str) -> bool {
    replace_config_key_value(segment, key, "").is_some()
}

/// Ruby スクリプト内の `config(...)` に `save_id` と `save_salt` を追加・更新する
pub fn apply_save_init_to_source(
    source: &str,
    default_save_id: &str,
    explicit_save_id: Option<&str>,
    new_salt: &str,
    rotate: bool,
) -> (String, String, String) {
    let (code_part, tail_part) = match source.find("__END__") {
        Some(idx) => (&source[..idx], Some(&source[idx..])),
        None => (source, None),
    };

    let sanitized_default_id = crate::save::sanitize_id_part(default_save_id);
    let target_id = explicit_save_id
        .map(crate::save::sanitize_id_part)
        .unwrap_or(sanitized_default_id);

    // 既存の `config(...)` 呼び出しを探す（行頭の `config` に限定）
    let mut line_offset = 0;
    let mut found_config_start: Option<usize> = None;
    for line in code_part.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("config(") || trimmed.starts_with("config ") {
            let leading = line.len() - trimmed.len();
            found_config_start = Some(line_offset + leading);
            break;
        }
        line_offset += line.len();
    }

    let mut final_id = target_id.clone();
    let mut final_salt = new_salt.to_string();

    let new_code = if let Some(cfg_start) = found_config_start {
        let after_kw = &code_part[cfg_start + 6..];
        let trimmed_after = after_kw.trim_start();
        if trimmed_after.starts_with('(') {
            let paren_rel = after_kw.find('(').unwrap();
            let paren_abs = cfg_start + 6 + paren_rel;
            // 対応する閉じ括弧を探す
            let mut depth = 0usize;
            let mut close_abs = None;
            for (idx, ch) in code_part[paren_abs..].char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            close_abs = Some(paren_abs + idx);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(close_idx) = close_abs {
                let mut inner = code_part[paren_abs + 1..close_idx].to_string();
                if has_config_key(&inner, "save_id") {
                    if let Some(exp) = explicit_save_id {
                        let s = crate::save::sanitize_id_part(exp);
                        if let Some(rep) = replace_config_key_value(&inner, "save_id", &s) {
                            inner = rep;
                            final_id = s;
                        }
                    } else {
                        let parsed = crate::config::parse_config_from_source(source);
                        if let Some(existing) = parsed.save_id {
                            final_id = existing;
                        }
                    }
                } else {
                    let sep = if inner.trim().is_empty() { "" } else { ", " };
                    inner.push_str(&format!("{}save_id: \"{}\"", sep, final_id));
                }

                if has_config_key(&inner, "save_salt") {
                    if rotate {
                        if let Some(rep) = replace_config_key_value(&inner, "save_salt", new_salt) {
                            inner = rep;
                        }
                    } else {
                        let parsed = crate::config::parse_config_from_source(source);
                        if let Some(existing) = parsed.save_salt {
                            final_salt = existing;
                        }
                    }
                } else {
                    let sep = if inner.trim().is_empty() { "" } else { ", " };
                    inner.push_str(&format!("{}save_salt: \"{}\"", sep, final_salt));
                }

                format!(
                    "{}{}{}",
                    &code_part[..paren_abs + 1],
                    inner,
                    &code_part[close_idx..]
                )
            } else {
                code_part.to_string()
            }
        } else {
            // 括弧なし `config ...` 行
            let line_end = code_part[cfg_start..]
                .find('\n')
                .map(|o| cfg_start + o)
                .unwrap_or(code_part.len());
            let mut line_str = code_part[cfg_start..line_end].trim_end_matches('\r').to_string();
            let cr = if code_part[cfg_start..line_end].ends_with('\r') { "\r" } else { "" };
            if !has_config_key(&line_str, "save_id") {
                line_str.push_str(&format!(", save_id: \"{}\"", final_id));
            } else if let Some(exp) = explicit_save_id {
                let s = crate::save::sanitize_id_part(exp);
                if let Some(rep) = replace_config_key_value(&line_str, "save_id", &s) {
                    line_str = rep;
                    final_id = s;
                }
            }
            if !has_config_key(&line_str, "save_salt") {
                line_str.push_str(&format!(", save_salt: \"{}\"", final_salt));
            } else if rotate {
                if let Some(rep) = replace_config_key_value(&line_str, "save_salt", new_salt) {
                    line_str = rep;
                }
            } else {
                let parsed = crate::config::parse_config_from_source(source);
                if let Some(existing) = parsed.save_salt {
                    final_salt = existing;
                }
            }
            format!(
                "{}{}{}{}",
                &code_part[..cfg_start],
                line_str,
                cr,
                &code_part[line_end..]
            )
        }
    } else {
        // 先頭コメント直後に挿入
        let mut insert_pos = 0;
        for line in code_part.split_inclusive('\n') {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                insert_pos += line.len();
            } else {
                break;
            }
        }
        let snippet = format!("config(save_id: \"{}\", save_salt: \"{}\")\n", final_id, final_salt);
        format!(
            "{}{}{}",
            &code_part[..insert_pos],
            snippet,
            &code_part[insert_pos..]
        )
    };

    let full = match tail_part {
        Some(t) => format!("{}{}", new_code, t),
        None => new_code,
    };
    (full, final_id, final_salt)
}

/// `uk save-init [script.rb]` の実装
pub fn cmd_save_init(
    script_path: Option<&Path>,
    save_id: Option<&str>,
    rotate: bool,
    print_only: bool,
) -> Result<(), String> {
    let salt = crate::save::generate_random_salt();
    if print_only {
        let id = save_id
            .map(crate::save::sanitize_id_part)
            .unwrap_or_else(|| "my_game".to_string());
        println!("config(save_id: \"{}\", save_salt: \"{}\")", id, salt);
        return Ok(());
    }

    let path = script_path.unwrap_or_else(|| Path::new("game.rb"));
    if !path.exists() {
        return Err(format!(
            "Script file `{}` not found. Pass a script path or use `--print` to generate a snippet.",
            path.display()
        ));
    }
    let source = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read `{}`: {}", path.display(), e))?;

    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("my_game");
    let default_id = if stem == "game" {
        std::fs::canonicalize(path)
            .ok()
            .and_then(|p| p.parent().and_then(|d| d.file_name()).map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_else(|| "my_game".to_string())
    } else {
        stem.to_string()
    };

    let (updated, final_id, final_salt) =
        apply_save_init_to_source(&source, &default_id, save_id, &salt, rotate);

    fs::write(path, updated)
        .map_err(|e| format!("Failed to write `{}`: {}", path.display(), e))?;
    println!(
        "Updated `{}`: save_id=\"{}\", save_salt=\"{}\"",
        path.display(),
        final_id,
        final_salt
    );
    Ok(())
}
