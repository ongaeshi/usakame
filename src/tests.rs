use super::*;
use crate::bundle::{pack_bundle, strip_bundle_from_exe_bytes, unpack_bundle_from_bytes};

#[test]
fn test_resolution_and_sprite_constants() {
    assert_eq!(SCREEN_WIDTH, 256);
    assert_eq!(SCREEN_HEIGHT, 256);
    assert_eq!(WINDOW_WIDTH, 512);
    assert_eq!(WINDOW_HEIGHT, 512);
    assert_eq!(SPRITE_SIZE, 16);
}

#[test]
fn test_shinonome_japanese_font_lookup() {
    for ch in ['あ', 'い', 'ウ', 'サ', 'ギ', '兎', '亀', '漢', '字', '！'] {
        let glyph = lookup_shinonome_glyph(ch as u16)
            .unwrap_or_else(|| panic!("Shinonome glyph should exist for '{}'", ch));
        assert_eq!(glyph.width, 16, "Glyph '{}' should be width 16", ch);
        assert!(
            glyph.bitmap.iter().any(|&b| b != 0),
            "Glyph '{}' should have non-zero pixel bytes",
            ch
        );
    }
    for ch in ['A', 'Z', '0', '9', '?'] {
        let glyph = lookup_shinonome_glyph(ch as u16)
            .unwrap_or_else(|| panic!("Shinonome glyph should exist for '{}'", ch));
        assert_eq!(glyph.width, 8, "Glyph '{}' should be width 8", ch);
        assert!(
            glyph.bitmap.iter().any(|&b| b != 0),
            "Glyph '{}' should have non-zero pixel bytes",
            ch
        );
    }
}

#[test]
fn test_parse_config_from_source() {
    let code = r#"
config(
  width: 640,
  height: 480,
  scale: 1.5,
  sprite_scale: 2.0,
  text_size: 16,
  title: "MY RETRO RPG",
  show_fps: true
)
x = 10
"#;
    let cfg = parse_config_from_source(code);
    assert_eq!(cfg.screen_width, 640);
    assert_eq!(cfg.screen_height, 480);
    assert_eq!(cfg.window_scale, 1.5);
    assert_eq!(cfg.sprite_scale, 2.0);
    assert_eq!(cfg.text_size, 16);
    assert_eq!(cfg.title, "MY RETRO RPG");
    assert!(cfg.show_fps);
    assert_eq!(cfg.resolved_text_size(), 16);
    assert_eq!(cfg.window_width(), 960);
    assert_eq!(cfg.window_height(), 720);

    // デフォルト判定（解像度によらずデフォルトは 8px）
    let default_cfg = AppConfig::default();
    assert_eq!(default_cfg.resolved_text_size(), 8); // 256x256 -> 8
    let vga_cfg = AppConfig {
        screen_width: 640,
        screen_height: 480,
        ..Default::default()
    };
    assert_eq!(vga_cfg.resolved_text_size(), 8); // 640x480 でもデフォルトは 8
}

#[test]
fn test_config_api_and_text_size_in_ruby_script() {
    let script = r#"
config(
  width: 640,
  height: 480,
  scale: 2,
  sprite_scale: 2,
  text_size: 16,
  title: "Test RPG"
)

def update
end

def draw
  cls(1)
  spr(1, 10, 20)
  spr(1, 50, 50, false, false, 0, 1.0)
  map(0, 0, 0, 0, 10, 10)
  print_text("こんにちは！🐰", 10, 10, 7)
  print_text("STATUS", 10, 30, 7, size: 8)
  print_text("VGA", 10, 50, 7, 16)
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(script, Some("test.rb")).expect("Compile should succeed");
    let mut runtime = GameRuntime::new(&tail, &mrb, true).expect("Runtime init should succeed");
    assert_eq!(runtime.config.borrow().screen_width, 640);
    assert_eq!(runtime.config.borrow().screen_height, 480);
    assert_eq!(runtime.config.borrow().sprite_scale, 2.0);
    assert_eq!(runtime.config.borrow().text_size, 16);
    assert_eq!(runtime.config.borrow().resolved_text_size(), 16);
    assert_eq!(runtime.config.borrow().title, "Test RPG");

    runtime.call_update();
    runtime.call_draw();
}

#[test]
fn test_direct_sprite_data_in_ruby_script() {
    let script = r#"
        pixels = Array.new(256, 7)
        pixels[0] = nil
        spr(pixels, 10, 20)
        $has_draw_sprite_data = respond_to?(:draw_sprite_data)
        $has_spr_data = respond_to?(:spr_data)
        $ok = true
    "#;
    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(script, Some("test.rb")).unwrap();
    let runtime = GameRuntime::new(&tail, &mrb, true).unwrap();
    assert_eq!(
        runtime.vm.globals.get("$ok").map(|v| v.as_ref().clone()),
        Some(RObject::boolean(true))
    );
    assert_eq!(
        runtime.vm.globals.get("$has_draw_sprite_data").map(|v| v.as_ref().clone()),
        Some(RObject::boolean(false))
    );
    assert_eq!(
        runtime.vm.globals.get("$has_spr_data").map(|v| v.as_ref().clone()),
        Some(RObject::boolean(false))
    );
}

#[test]
fn bench_slot_rendering() {
    let old_script = r#"
        $slots = Array.new(16) { Array.new(256, 8) }
        def draw
          16.times do |sid|
            sgrid = $slots[sid]
            16.times do |py|
              16.times do |px|
                c = sgrid[py * 16 + px]
                pset(px, py, c) if c
              end
            end
          end
        end
    "#;
    let new_script = r#"
        $slots = Array.new(16) { Array.new(256, 8) }
        def draw
          16.times do |sid|
            spr($slots[sid], 0, 0)
          end
        end
    "#;
    let (_, old_mrb) = cli::compile_ruby_script_str(old_script).unwrap();
    let mut old_rt = GameRuntime::new("", &old_mrb, true).unwrap();

    let (_, new_mrb) = cli::compile_ruby_script_str(new_script).unwrap();
    let mut new_rt = GameRuntime::new("", &new_mrb, true).unwrap();

    for _ in 0..10 {
        old_rt.call_draw();
        new_rt.call_draw();
    }

    let iters = 20;
    let t0 = std::time::Instant::now();
    for _ in 0..iters {
        old_rt.call_draw();
    }
    let old_dur = t0.elapsed();

    let t1 = std::time::Instant::now();
    for _ in 0..iters {
        new_rt.call_draw();
    }
    let new_dur = t1.elapsed();

    let old_frame_ms = old_dur.as_secs_f64() * 1000.0 / iters as f64;
    let new_frame_ms = new_dur.as_secs_f64() * 1000.0 / iters as f64;

    assert!(old_frame_ms > new_frame_ms, "spr direct drawing should be significantly faster than pset loops");
}

#[test]
fn test_screen_to_virtual_coordinates() {
    // 等倍 512x512 ウィンドウ -> 256x256 仮想画面（スケール 2.0, オフセット 0）
    assert_eq!(screen_to_virtual(0.0, 0.0, 512.0, 512.0, 256.0, 256.0), (0, 0));
    assert_eq!(screen_to_virtual(100.0, 200.0, 512.0, 512.0, 256.0, 256.0), (50, 100));
    assert_eq!(screen_to_virtual(511.0, 511.0, 512.0, 512.0, 256.0, 256.0), (255, 255));

    // 横長 640x480 ウィンドウ -> 256x256 仮想画面（スケール 1.875, 480x480 表示, 左右オフセット 80.0）
    assert_eq!(screen_to_virtual(80.0, 0.0, 640.0, 480.0, 256.0, 256.0), (0, 0));
    assert_eq!(screen_to_virtual(560.0, 480.0, 640.0, 480.0, 256.0, 256.0), (256, 256));
    // 黒帯内（左側）
    assert!(screen_to_virtual(0.0, 240.0, 640.0, 480.0, 256.0, 256.0).0 < 0);
}

#[test]
fn test_button_parsing_symbols_and_numbers() {
    assert_eq!(parse_button_name("left"), Some(ButtonId::Left));
    assert_eq!(parse_button_name("right"), Some(ButtonId::Right));
    assert_eq!(parse_button_name("up"), Some(ButtonId::Up));
    assert_eq!(parse_button_name("down"), Some(ButtonId::Down));

    // 旧短縮・旧アクションシンボルは廃止
    assert_eq!(parse_button_name("l"), None);
    assert_eq!(parse_button_name("r"), None);
    assert_eq!(parse_button_name("u"), None);
    assert_eq!(parse_button_name("d"), None);
    assert_eq!(parse_button_name("a"), None);
    assert_eq!(parse_button_name("btn1"), None);
    assert_eq!(parse_button_name("z"), None);
    assert_eq!(parse_button_name("btn_a"), None);
    assert_eq!(parse_button_name("b"), None);
    assert_eq!(parse_button_name("btn2"), None);
    assert_eq!(parse_button_name("x"), None);
    assert_eq!(parse_button_name("btn_b"), None);

    // マウス
    assert_eq!(parse_button_name("mouse_l"), Some(ButtonId::MouseLeft));
    assert_eq!(parse_button_name("click"), Some(ButtonId::MouseLeft));
    assert_eq!(parse_button_name("mouse_r"), Some(ButtonId::MouseRight));
    assert_eq!(parse_button_name("mouse_m"), Some(ButtonId::MouseMiddle));

    // フルキーボード (:key_* 必須 + 特殊キー)
    assert_eq!(parse_button_name("key_a"), Some(ButtonId::Key(macroquad::input::KeyCode::A)));
    assert_eq!(parse_button_name("key_b"), Some(ButtonId::Key(macroquad::input::KeyCode::B)));
    assert_eq!(parse_button_name("key_z"), Some(ButtonId::Key(macroquad::input::KeyCode::Z)));
    assert_eq!(parse_button_name("key_0"), Some(ButtonId::Key(macroquad::input::KeyCode::Key0)));
    assert_eq!(parse_button_name("key_1"), Some(ButtonId::Key(macroquad::input::KeyCode::Key1)));
    assert_eq!(parse_button_name("key_9"), Some(ButtonId::Key(macroquad::input::KeyCode::Key9)));
    assert_eq!(parse_button_name("space"), Some(ButtonId::Key(macroquad::input::KeyCode::Space)));
    assert_eq!(parse_button_name("key_space"), Some(ButtonId::Key(macroquad::input::KeyCode::Space)));
    assert_eq!(parse_button_name("enter"), Some(ButtonId::Key(macroquad::input::KeyCode::Enter)));
    assert_eq!(parse_button_name("return"), Some(ButtonId::Key(macroquad::input::KeyCode::Enter)));
    assert_eq!(parse_button_name("key_enter"), Some(ButtonId::Key(macroquad::input::KeyCode::Enter)));
    assert_eq!(parse_button_name("tab"), Some(ButtonId::Key(macroquad::input::KeyCode::Tab)));
    assert_eq!(parse_button_name("ctrl"), Some(ButtonId::Key(macroquad::input::KeyCode::LeftControl)));
    assert_eq!(parse_button_name("del"), Some(ButtonId::Key(macroquad::input::KeyCode::Delete)));
    assert_eq!(parse_button_name("backspace"), Some(ButtonId::Key(macroquad::input::KeyCode::Backspace)));

    // 1文字英数字は廃止
    assert_eq!(parse_button_name("s"), None);
    assert_eq!(parse_button_name("g"), None);
    assert_eq!(parse_button_name("c"), None);
    assert_eq!(parse_button_name("0"), None);
    assert_eq!(parse_button_name("1"), None);

    assert_eq!(parse_button_name("invalid_key_name"), None);
}

#[test]
fn test_split_ruby_source_and_tail() {
    // コメント内に __END__ が含まれていても誤検知せず、独立した行の __END__ を正しく認識する
    let source_with_comment = r#"# サウンドはすべてこのスクリプト内（__END__ 以降の @SFX / @MUSIC）で定義されています。
def update; end
def draw; end
__END__
@SFX 0 c2 e2 g2
"#;
    let (code, tail) = bundle::split_ruby_source_and_tail(source_with_comment);
    assert!(code.contains("def update; end"));
    assert!(code.contains("def draw; end"));
    assert!(!code.contains("c2 e2 g2"));
    assert!(tail.contains("@SFX 0 c2 e2 g2"));

    // __END__ が存在しない場合
    let source_no_end = "def update; end\ndef draw; end\n";
    let (code, tail) = bundle::split_ruby_source_and_tail(source_no_end);
    assert_eq!(code, source_no_end);
    assert_eq!(tail, "");
}

#[test]
fn test_mouse_and_btn_api_in_ruby_script() {
    let script = r#"
        $bx = btn(:left)
        $bm = btn(:mouse_l)
        $bpm = btnp(:mouse_l)
        $btab = btnp(:tab)
        $bctrl = btn(:ctrl)
        $bk1 = btnp(:key_1)
        $mx = mouse_x
        $my = mouse_y
        $mw = mouse_wheel
        show_mouse(false)
        show_mouse(true)
        show_mouse
        $cur_fps = fps
        $ok = true
    "#;
    let (tail, mrb_bytes) = cli::compile_ruby_script_str_with_filename(script, Some("test.rb")).unwrap();
    let runtime = GameRuntime::new(&tail, &mrb_bytes, true).unwrap();
    assert_eq!(
        runtime.vm.globals.get("$ok").map(|v| v.as_ref().clone()),
        Some(RObject::boolean(true))
    );
    assert_eq!(
        runtime.vm.globals.get("$cur_fps").map(|v| v.as_ref().clone()),
        Some(RObject::integer(60))
    );
    assert_eq!(
        runtime.vm.globals.get("$bx").map(|v| v.as_ref().clone()),
        Some(RObject::boolean(false))
    );
    assert_eq!(
        runtime.vm.globals.get("$bm").map(|v| v.as_ref().clone()),
        Some(RObject::boolean(false))
    );
    assert_eq!(
        runtime.vm.globals.get("$btab").map(|v| v.as_ref().clone()),
        Some(RObject::boolean(false))
    );
    assert_eq!(
        runtime.vm.globals.get("$bctrl").map(|v| v.as_ref().clone()),
        Some(RObject::boolean(false))
    );
    assert_eq!(
        runtime.vm.globals.get("$bk1").map(|v| v.as_ref().clone()),
        Some(RObject::boolean(false))
    );
    assert_eq!(
        runtime.vm.globals.get("$bpm").map(|v| v.as_ref().clone()),
        Some(RObject::boolean(false))
    );
}

#[test]
fn test_script_compile_and_sprite_parse() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("game.rb"))
            .expect("game.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("Runtime should initialize");

    {
        let sprites = runtime.sprites.borrow();
        assert!(sprites.contains_key(&0), "Sprite 0 should be parsed");
        assert!(sprites.contains_key(&1), "Sprite 1 should be parsed");
        assert_eq!(sprites[&0].width, 16);
        assert_eq!(sprites[&0].height, 16);
    }

    runtime.call_update();
    let t_val: i32 = runtime
        .vm
        .globals
        .get("$t")
        .expect("$t should exist")
        .as_ref()
        .try_into()
        .unwrap();
    assert_eq!(t_val, 1);
}

#[test]
fn test_emoji_and_base64_sprites_in_script() {
    let pattern_lines = [
        "....77....77....",
        "...7887..7887...",
        "...7887..7887...",
        "...7777..7777...",
        "...7777777777...",
        "..777777777777..",
        ".77707777770777.",
        ".777777EE777777.",
        ".77777777777777.",
        "..777777777777..",
        "...7777777777...",
        "..777777777777..",
        "..777777777777..",
        "...7777..7777...",
        "...777....777...",
        "................",
    ];
    let b64_compact = SpriteData::encode_16x16_palette_b64(&pattern_lines);

    let script = format!(
        r#"
def update
end

def draw
  spr("🐰", 10, 20)
  spr("🐢", 30, 40, true, false)
  spr("⚔️", 50, 60)
  spr(10, 70, 80)
  spr(20, 90, 100)
end
__END__
@SPRITE 10 🍎

@B64 20
{}
"#,
        b64_compact
    );

    let (tail, mrb) = cli::compile_ruby_script_str(&script).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();

    {
        let sprites = runtime.sprites.borrow();
        // @SPRITE 10 🍎 (絵文字エイリアス)
        assert!(sprites.contains_key(&10));
        assert_eq!(sprites[&10].width, 16);
        assert_eq!(sprites[&10].height, 16);

        // @B64 20 (Base64圧縮パレットスプライト)
        assert!(sprites.contains_key(&20));
        let expected = SpriteData::from_lines(&pattern_lines);
        assert_eq!(sprites[&20].rgba, expected.rgba);
    }

    // draw 内で spr("🐰", ...) 等が呼ばれてもエラーにならないこと
    runtime.call_draw();
}

#[test]
fn test_hot_reload_preserves_globals_and_updates_methods_and_sprites() {
    let script_v1 = r#"
$x = 60
$y = 60
$t = 0

def update
  $x += 5
  $t += 1
end

def draw
end
__END__
@SPRITE 0
1111111111111111
"#;
    let (tail_v1, mrb_v1) = cli::compile_ruby_script_str(script_v1).unwrap();
    let mut runtime = GameRuntime::new(&tail_v1, &mrb_v1, true).unwrap();

    // 2フレーム進める: $x = 70, $t = 2
    runtime.call_update();
    runtime.call_update();

    let x_before: i32 = runtime.vm.globals.get("$x").unwrap().as_ref().try_into().unwrap();
    assert_eq!(x_before, 70);

    // スクリプト編集: $x の初期値(60)は変えず、update の移動量を +10 に変更し、新しいグローバル $score = 100 と @SPRITE 2 を追加
    let script_v2 = r#"
$x = 60
$y = 60
$t = 0
$score = 100

def update
  $x += 10
  $t += 1
end

def draw
end
__END__
@SPRITE 0
2222222222222222

@SPRITE 2
3333333333333333
"#;
    let (tail_v2, mrb_v2) = cli::compile_ruby_script_str(script_v2).unwrap();
    runtime.hot_reload(&tail_v2, &mrb_v2).expect("Hot reload should succeed");

    // $x はリセットされず 70 のまま維持されていること
    let x_after_reload: i32 = runtime.vm.globals.get("$x").unwrap().as_ref().try_into().unwrap();
    assert_eq!(x_after_reload, 70);

    // 新規追加された $score = 100 も反映されていること
    let score: i32 = runtime.vm.globals.get("$score").unwrap().as_ref().try_into().unwrap();
    assert_eq!(score, 100);

    // スプライト2が追加されていること
    assert!(runtime.sprites.borrow().contains_key(&2));

    // 新しい update メソッド (+10) が使われること
    runtime.call_update();
    let x_after_step: i32 = runtime.vm.globals.get("$x").unwrap().as_ref().try_into().unwrap();
    assert_eq!(x_after_step, 80);
}

#[test]
fn test_bundle_pack_and_unpack() {
    let fake_exe = b"MZ_FAKE_EXE_HEADER_BYTES";
    let tail = "@SPRITE 0\n12345678\n";
    let mrb = vec![1u8, 2, 3, 4, 5, 6, 7, 8];

    let bundle = pack_bundle(tail, &mrb);
    let mut combined = fake_exe.to_vec();
    combined.extend_from_slice(&bundle);

    let (unpacked_tail, unpacked_mrb) =
        unpack_bundle_from_bytes(&combined).expect("Should unpack bundle from exe");
    assert_eq!(unpacked_tail, tail);
    assert_eq!(unpacked_mrb, mrb);

    let stripped = strip_bundle_from_exe_bytes(&combined);
    assert_eq!(stripped, fake_exe);
}

#[test]
fn test_cli_arg_parsing() {
    let run_act = cli::parse_cli_args(["uk", "run", "game.rb"].map(String::from)).unwrap();
    assert_eq!(
        run_act,
        cli::CliAction::Run {
            script_path: std::path::PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: std::collections::BTreeMap::new(),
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
        }
    );

    let run_with_args = cli::parse_cli_args(["uk", "run", "editor.rb", "--", "target.spr"].map(String::from)).unwrap();
    assert_eq!(
        run_with_args,
        cli::CliAction::Run {
            script_path: std::path::PathBuf::from("editor.rb"),
            script_args: vec!["target.spr".to_string()],
            named_args: std::collections::BTreeMap::new(),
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
        }
    );

    let run_with_screenshot = cli::parse_cli_args(
        ["uk", "run", "editor.rb", "--screenshot", "out.png", "--frames", "5", "--", "target.spr"]
            .map(String::from),
    )
    .unwrap();
    assert_eq!(
        run_with_screenshot,
        cli::CliAction::Run {
            script_path: std::path::PathBuf::from("editor.rb"),
            script_args: vec!["target.spr".to_string()],
            named_args: std::collections::BTreeMap::new(),
            screenshot_output: Some(cli::OutputTarget::Path(std::path::PathBuf::from("out.png"))),
            screenshot_gif: false,
            screenshot_strip: false,
            screenshot_frames: 5,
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
        }
    );

    // -s / --gif パス省略（自動連番）およびソース誤上書き防止 (`uk run -s game.rb`)
    let run_omitted_png =
        cli::parse_cli_args(["uk", "run", "-s", "game.rb"].map(String::from)).unwrap();
    assert_eq!(
        run_omitted_png,
        cli::CliAction::Run {
            script_path: std::path::PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: std::collections::BTreeMap::new(),
            screenshot_output: Some(cli::OutputTarget::Auto),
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
        }
    );

    let run_omitted_gif =
        cli::parse_cli_args(["uk", "run", "game.rb", "--gif"].map(String::from)).unwrap();
    assert_eq!(
        run_omitted_gif,
        cli::CliAction::Run {
            script_path: std::path::PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: std::collections::BTreeMap::new(),
            screenshot_output: Some(cli::OutputTarget::Auto),
            screenshot_gif: true,
            screenshot_strip: false,
            screenshot_frames: 180,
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
        }
    );

    // --gif オプション指定時、フレーム数省略時はデフォルト 180 フレーム (3.0秒) になる
    let run_with_gif_default = cli::parse_cli_args(
        ["uk", "run", "game.rb", "--gif", "demo.gif"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        run_with_gif_default,
        cli::CliAction::Run {
            script_path: std::path::PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: std::collections::BTreeMap::new(),
            screenshot_output: Some(cli::OutputTarget::Path(std::path::PathBuf::from("demo.gif"))),
            screenshot_gif: true,
            screenshot_strip: false,
            screenshot_frames: 180,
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
        }
    );

    // --gif, --frames, --start-frame, -g の組み合わせ
    let run_with_gif_options = cli::parse_cli_args(
        [
            "uk",
            "run",
            "game.rb",
            "--gif",
            "play.gif",
            "--frames",
            "300",
            "--start-frame",
            "60",
            "-g",
        ]
        .map(String::from),
    )
    .unwrap();
    assert_eq!(
        run_with_gif_options,
        cli::CliAction::Run {
            script_path: std::path::PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: std::collections::BTreeMap::new(),
            screenshot_output: Some(cli::OutputTarget::Path(std::path::PathBuf::from("play.gif"))),
            screenshot_gif: true,
            screenshot_strip: false,
            screenshot_frames: 300,
            start_frame: 60,
            strip_step: 15,
            gacha: true,
            inputs_path: None,
            record_output: None,
            seed: None,
            trace_output: None,
            trace_vars: Vec::new(),
            capture_on: Vec::new(),
            capture_pad: 2,
        }
    );

    let build_act = cli::parse_cli_args(
        ["uk", "build", "game.rb", "-o", "dist/mygame.exe"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        build_act,
        cli::CliAction::Build {
            script_path: std::path::PathBuf::from("game.rb"),
            output_path: Some(std::path::PathBuf::from("dist/mygame.exe")),
        }
    );

    let browser_act = cli::parse_cli_args(
        ["uk", "browser", "game.rb", "-p", "3000", "--no-open"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        browser_act,
        cli::CliAction::Browser {
            script_path: std::path::PathBuf::from("game.rb"),
            port: Some(3000),
            host: None,
            pad: false,
            open_browser: false,
        }
    );

    let browser_pad_act = cli::parse_cli_args(
        [
            "uk",
            "browser",
            "examples/01_hello.rb",
            "--pad",
            "--host",
            "0.0.0.0",
        ]
        .map(String::from),
    )
    .unwrap();
    assert_eq!(
        browser_pad_act,
        cli::CliAction::Browser {
            script_path: std::path::PathBuf::from("examples/01_hello.rb"),
            port: None,
            host: Some("0.0.0.0".to_string()),
            pad: true,
            open_browser: true,
        }
    );

    let export_web_default = cli::parse_cli_args(
        ["uk", "export", "web", "dist/", "a.rb", "b.rb"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        export_web_default,
        cli::CliAction::ExportWeb {
            output_dir: std::path::PathBuf::from("dist/"),
            scripts: vec![
                std::path::PathBuf::from("a.rb"),
                std::path::PathBuf::from("b.rb"),
            ],
            thumb_mode: cli::ThumbMode::Auto,
            thumb_frame: 60,
            title: None,
            base_url: None,
            description: None,
            pad: false,
            release_wasm: false,
            portal_scripts: vec![],
            portal_css: vec![],
        }
    );

    let export_web_opts = cli::parse_cli_args(
        [
            "uk",
            "export",
            "web",
            "out",
            "games/",
            "--thumb",
            "manual",
            "--thumb-frame",
            "120",
            "--title",
            "My Arcade",
            "--base-url",
            "https://example.com/arcade/",
            "--description",
            "Retro games collection",
            "--pad",
            "--release",
            "--portal-script",
            "assets/portal.js",
            "--portal-script",
            "assets/badges.js",
            "--portal-css",
            "assets/portal.css",
            "--portal-css",
            "assets/theme.css",
        ]
        .map(String::from),
    )
    .unwrap();
    assert_eq!(
        export_web_opts,
        cli::CliAction::ExportWeb {
            output_dir: std::path::PathBuf::from("out"),
            scripts: vec![std::path::PathBuf::from("games/")],
            thumb_mode: cli::ThumbMode::Manual,
            thumb_frame: 120,
            title: Some("My Arcade".to_string()),
            base_url: Some("https://example.com/arcade/".to_string()),
            description: Some("Retro games collection".to_string()),
            pad: true,
            release_wasm: true,
            portal_scripts: vec![
                std::path::PathBuf::from("assets/portal.js"),
                std::path::PathBuf::from("assets/badges.js"),
            ],
            portal_css: vec![
                std::path::PathBuf::from("assets/portal.css"),
                std::path::PathBuf::from("assets/theme.css"),
            ],
        }
    );
    assert!(
        cli::parse_cli_args(["uk", "export", "web", "out", "--portal-script"].map(String::from))
            .is_err()
    );
    assert!(
        cli::parse_cli_args(["uk", "export", "web", "out", "--base-url"].map(String::from))
            .is_err()
    );
    assert!(
        cli::parse_cli_args(["uk", "export", "web", "out", "--description"].map(String::from))
            .is_err()
    );
    assert!(
        cli::parse_cli_args(["uk", "export", "web", "out", "--portal-css"].map(String::from))
            .is_err()
    );

    let encode_act = cli::parse_cli_args(
        ["uk", "encode", "sheet.png", "--id", "10", "--tile", "16x16"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        encode_act,
        cli::CliAction::Encode {
            image_path: std::path::PathBuf::from("sheet.png"),
            start_id: 10,
            tile_size: Some((16, 16)),
        }
    );

    let pack_act = cli::parse_cli_args(
        ["uk", "pack", "my_game.rb", "-o", "packed.rb"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        pack_act,
        cli::CliAction::Pack {
            script_path: std::path::PathBuf::from("my_game.rb"),
            output_path: Some(std::path::PathBuf::from("packed.rb")),
            resize_bg: false,
            max_bg_size: None,
        }
    );

    let unpack_act = cli::parse_cli_args(
        ["uk", "unpack", "my_game.rb"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        unpack_act,
        cli::CliAction::Unpack {
            script_path: std::path::PathBuf::from("my_game.rb"),
        }
    );

    assert_eq!(
        cli::parse_cli_args(["uk", "--version"].map(String::from)).unwrap(),
        cli::CliAction::Version
    );
    assert_eq!(
        cli::parse_cli_args(["uk", "-V"].map(String::from)).unwrap(),
        cli::CliAction::Version
    );
    assert_eq!(
        cli::parse_cli_args(["uk", "version"].map(String::from)).unwrap(),
        cli::CliAction::Version
    );

    let ver = cli::version_string();
    assert!(ver.starts_with(&format!("uk {}", env!("CARGO_PKG_VERSION"))));
    assert!(ver.starts_with("uk 1.0.0"));
    if option_env!("UK_COMMIT_HASH").is_some() {
        assert!(ver.contains('('));
        assert!(ver.contains(')'));
    }
}

#[test]
fn test_external_resource_overlay_and_pack_unpack() {
    let temp_dir = std::env::temp_dir().join("uk_test_overlay");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let rb_path = temp_dir.join("game.rb");
    let spr_path = temp_dir.join("game.spr");
    let packed_path = temp_dir.join("game_packed.rb");

    // 1. game.rb には初期スプライト @SPRITE 0 (色 0) を定義
    let rb_src = "def update; end\ndef draw; end\n__END__\n@SPRITE 0\n0000\n0000\n";
    std::fs::write(&rb_path, rb_src).unwrap();

    // 2. 外部 game.spr にオーバーレイスプライト @SPRITE 0 (色 7) を定義
    let spr_src = "@SPRITE 0\n7777\n7777\n";
    std::fs::write(&spr_path, spr_src).unwrap();

    // 3. compile_ruby_script_file で読み込み、外部スプライトで上書きされているか検証
    let (_, merged_tail, _mrb) = cli::compile_ruby_script_file(&rb_path).unwrap();
    let sprites = parse_tail_resources(&merged_tail);
    let sp0 = sprites.get(&0).expect("Sprite 0 should exist");
    // 外部リソース @SPRITE 0 (色 7) の内容が適用されている
    assert_eq!(&sp0.rgba[0..4], &PALETTE_RGBA[7]);

    // 4. pack コマンドで単一ファイルに統合
    let packed_out = cli::cmd_pack(&rb_path, Some(&packed_path)).unwrap();
    assert_eq!(packed_out, packed_path);
    let packed_content = std::fs::read_to_string(&packed_path).unwrap();
    assert!(packed_content.contains("__END__"));
    assert!(packed_content.contains("Loaded external resource: game.spr"));

    // 5. unpack コマンドで外部ファイルに再展開
    let unpacked_dir = temp_dir.join("unpacked_dest");
    std::fs::create_dir_all(&unpacked_dir).unwrap();
    let copy_packed = unpacked_dir.join("stage.rb");
    std::fs::write(&copy_packed, &packed_content).unwrap();
    let gen_files = cli::cmd_unpack(&copy_packed).unwrap();
    assert_eq!(gen_files.len(), 1);
    assert_eq!(gen_files[0], unpacked_dir.join("stage.spr"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}


#[test]
fn test_argv_and_file_io_in_ruby() {
    let temp_dir = std::env::temp_dir().join("uk_test_file_io");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let test_file = temp_dir.join("hello.txt");
    std::fs::write(&test_file, "Hello Usakame!").unwrap();
    let test_file_str = test_file.to_str().unwrap().replace('\\', "/");

    let script = format!(r#"
$arg0 = ARGV[0]
$arg1 = $ARGV[1]
$read_back = read_file("{}")
$mtime = file_mtime("{}")
"#, test_file_str, test_file_str);

    let (_, mrb) = cli::compile_ruby_script_str(&script).unwrap();
    let args = vec!["arg_one".to_string(), "arg_two".to_string()];
    let runtime = GameRuntime::new_internal_editor("", &mrb, true, &args).unwrap();

    let arg0: String = runtime.vm.globals.get("$arg0").unwrap().as_ref().try_into().unwrap();
    let arg1: String = runtime.vm.globals.get("$arg1").unwrap().as_ref().try_into().unwrap();
    assert_eq!(arg0, "arg_one");
    assert_eq!(arg1, "arg_two");

    let read_back: String = runtime.vm.globals.get("$read_back").unwrap().as_ref().try_into().unwrap();
    assert_eq!(read_back, "Hello Usakame!");

    let mtime: i64 = runtime.vm.globals.get("$mtime").unwrap().as_ref().try_into().unwrap();
    assert!(mtime > 0);

    let _ = std::fs::remove_dir_all(&temp_dir);
}


#[test]
fn test_png_sheet_encode_and_parse() {
    // 1x1 透明PNGを最小構成でテスト、または内蔵絵文字アトラスPNGから @SHEET ブロックを生成してパース検証
    let block = cli::encode_png_bytes_to_script_block(
        emoji::EMOJI_ATLAS_PNG,
        "emoji_atlas.png",
        100,
        Some((16, 16)),
    )
    .expect("Should encode PNG bytes into @SHEET block");
    assert!(block.contains("@SHEET 100 16x16"));

    let parsed = parse_tail_resources(&block);
    assert!(parsed.contains_key(&100));
    assert!(parsed.contains_key(&101));
    assert_eq!(parsed[&100].width, 16);
    assert_eq!(parsed[&100].height, 16);
}

#[test]
fn test_audio_wav_encode_and_parse() {
    let pcm = sound::synthesize_preset_pcm("coin", 1.0, 1.0, 1.0).unwrap();
    let wav_bytes = sound::pcm_to_wav_bytes(&pcm, sound::SAMPLE_RATE);
    let block = cli::encode_audio_bytes_to_script_block(&wav_bytes, "coin.wav", 42, false)
        .expect("Should encode WAV bytes into @WAV block");
    assert!(block.contains("@WAV 42"));

    let (sfx_map, _) = sound::parse_tail_sounds(&block);
    let k42 = sound::SoundKey::Id(42);
    assert!(sfx_map.contains_key(&k42));
    assert!(!sfx_map[&k42].pcm.is_empty());
    assert_eq!(sfx_map[&k42].wav_bytes, wav_bytes);
}

#[test]
fn test_misaki_japanese_font_lookup() {
    for ch in ['あ', 'い', 'ウ', 'サ', 'ギ', '兎', '亀', 'ｱ', '！'] {
        let rows = lookup_misaki_glyph(ch as u16)
            .unwrap_or_else(|| panic!("Misaki glyph should exist for '{}'", ch));
        assert!(
            rows.iter().any(|&b| b != 0),
            "Glyph '{}' should have non-zero pixel rows",
            ch
        );
    }
}

#[test]
fn test_print_text_with_emoji_8x8() {
    let script = r#"
def update
end

def draw
  print_text("🐰うさぎと🐢かめ⚔️❤️⭐", 8, 8, 7)
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(script, Some("test.rb")).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();
    runtime.call_draw();

    let mut atlas = runtime.emoji_atlas.borrow_mut();
    for emoji in ["🐰", "🐢", "⚔️", "❤️", "⭐"] {
        let cp = emoji::resolve_emoji_codepoint(emoji).unwrap();
        let sp8 = atlas
            .get_or_insert_8x8_by_cp(cp, false)
            .expect("8x8 emoji should be cached");
        assert_eq!(sp8.width, 8);
        assert_eq!(sp8.height, 8);
    }
}

#[test]
fn test_sprite_rotate_and_scale() {
    // 16x16 スプライトを座標 (100, 120) に描画する場合、元の中心は (108, 128)
    let (dx, dy, params) =
        compute_sprite_draw_params(16.0, 16.0, 100.0, 120.0, false, false, 90.0, 2.0)
            .expect("Should compute draw params");
    // scale = 2.0 のときサイズは 32x32、中心 (108, 128) を維持するため左上は (92, 112)
    assert!((dx - 92.0).abs() < 1e-4);
    assert!((dy - 112.0).abs() < 1e-4);
    assert_eq!(params.dest_size, Some(vec2(32.0, 32.0)));
    assert_eq!(params.pivot, Some(vec2(108.0, 128.0)));
    assert!((params.rotation - 90.0f32.to_radians()).abs() < 1e-5);
    assert!(!params.flip_x);
    assert!(!params.flip_y);

    // scale = 0.0 は描画しない
    assert!(
        compute_sprite_draw_params(16.0, 16.0, 100.0, 120.0, false, false, 0.0, 0.0).is_none()
    );

    // 負の scale は反転として扱う
    let (_, _, neg_params) =
        compute_sprite_draw_params(16.0, 16.0, 10.0, 20.0, false, true, 45.0, -1.5).unwrap();
    assert_eq!(neg_params.dest_size, Some(vec2(24.0, 24.0)));
    assert!(neg_params.flip_x);
    assert!(!neg_params.flip_y);

    // Ruby スクリプトから整数・浮動小数点両方で rotate, scale を渡せることを検証
    let script = r#"
def update
end

def draw
  spr("🐰", 40, 50, false, false, 45, 2)
  spr("🐢", 80.5, 90.2, true, false, 180.0, 1.5)
  spr(0, 120, 120, false, false, 270, 0.5)
end
__END__
@SPRITE 0
1111111111111111
"#;
    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(script, Some("test.rb")).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();
    runtime.call_draw();
}

#[test]
fn test_basic_shape_rasterization() {
    // 1. line: 水平・垂直・斜め・単一点
    assert_eq!(rasterize_line(10, 20, 10, 20), vec![PixelSpan::new(10, 20, 1, 1)]);
    assert_eq!(rasterize_line(15, 20, 10, 20), vec![PixelSpan::new(10, 20, 6, 1)]);
    assert_eq!(rasterize_line(10, 25, 10, 20), vec![PixelSpan::new(10, 20, 1, 6)]);

    let diag = rasterize_line(0, 0, 3, 3);
    assert_eq!(diag.len(), 4);
    for i in 0..=3 {
        assert!(diag.iter().any(|s| s.contains(i, i)));
    }

    // 2. rect / rectfill: 枠線と塗りつぶし
    assert!(rasterize_rect(0, 0, 0, 5).is_empty());
    assert!(rasterize_rectfill(0, 0, -2, 5).is_empty());
    assert_eq!(rasterize_rect(5, 6, 1, 1), vec![PixelSpan::new(5, 6, 1, 1)]);

    let rect_spans = rasterize_rect(10, 20, 4, 3);
    let rect_pixels: usize = rect_spans.iter().map(|s| s.pixel_count()).sum();
    // 4x3 矩形の外周ピクセル数は 4*3 - 2*1 = 10 ピクセル（重複なし）
    assert_eq!(rect_pixels, 10);
    assert!(rect_spans.iter().any(|s| s.contains(10, 20)));
    assert!(rect_spans.iter().any(|s| s.contains(13, 22)));
    assert!(!rect_spans.iter().any(|s| s.contains(11, 21)));
    assert!(!rect_spans.iter().any(|s| s.contains(12, 21)));

    // 3. circ / circfill: 半径負・0・正の対称性と重複なし検証
    assert!(rasterize_circ(10, 10, -1).is_empty());
    assert!(rasterize_circfill(10, 10, -1).is_empty());
    assert_eq!(rasterize_circ(10, 10, 0), vec![PixelSpan::new(10, 10, 1, 1)]);
    assert_eq!(rasterize_circfill(10, 10, 0), vec![PixelSpan::new(10, 10, 1, 1)]);

    // r = 1 の円枠は上下左右の4ピクセル（中心は含まない）
    let c1 = rasterize_circ(10, 10, 1);
    let c1_pixels: usize = c1.iter().map(|s| s.pixel_count()).sum();
    assert_eq!(c1_pixels, 4);
    assert!(c1.iter().any(|s| s.contains(10, 9)));
    assert!(c1.iter().any(|s| s.contains(10, 11)));
    assert!(c1.iter().any(|s| s.contains(9, 10)));
    assert!(c1.iter().any(|s| s.contains(11, 10)));
    assert!(!c1.iter().any(|s| s.contains(10, 10)));

    // r = 4 の塗りつぶし円は 2*4 + 1 = 9 本の水平スパンからなり、中心および四端を含む
    let cf4 = rasterize_circfill(50, 60, 4);
    assert_eq!(cf4.len(), 9);
    assert!(cf4.iter().any(|s| s.contains(50, 60)));
    assert!(cf4.iter().any(|s| s.contains(50, 56)));
    assert!(cf4.iter().any(|s| s.contains(50, 64)));
    assert!(cf4.iter().any(|s| s.contains(46, 60)));
    assert!(cf4.iter().any(|s| s.contains(54, 60)));

    // 4. tri / trifill: 三角形の枠線と塗りつぶし
    let tri_outline = rasterize_tri(10, 10, 16, 10, 13, 13);
    let tri_filled = rasterize_trifill(10, 10, 16, 10, 13, 13);
    assert_eq!(tri_filled.len(), 4); // y = 10..=13
    // 枠線上のすべてのピクセルが塗りつぶし三角形にも含まれていること
    for span in &tri_outline {
        for py in span.y..(span.y + span.h) {
            for px in span.x..(span.x + span.w) {
                assert!(
                    tri_filled.iter().any(|fs| fs.contains(px, py)),
                    "Filled triangle should contain outline pixel ({}, {})",
                    px,
                    py
                );
            }
        }
    }
    // 内部ピクセル (13, 11) は trifill に含まれ、tri (枠線) には含まれない
    assert!(tri_filled.iter().any(|s| s.contains(13, 11)));
    assert!(!tri_outline.iter().any(|s| s.contains(13, 11)));
}

#[test]
fn test_basic_shapes_in_ruby_script() {
    let script = r#"
def update
end

def draw
  line(0, 0, 255, 255, 8)
  line(10.5, 20.2, 50.8, 20.2, 12)
  rect(16, 16, 32, 24, 7)
  rectfill(20, 20, 24, 16, 1)
  circ(128, 128, 20, 10)
  circle(128, 128, 24, 11)
  circfill(64, 64, 12, 14)
  circlefill(192, 64, 12, 15)
  tri(100, 180, 120, 180, 110, 165, 9)
  trifill(140, 180, 160, 180, 150, 165, 11)
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(script, Some("test.rb")).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();
    runtime.call_draw();
}

#[test]
fn test_camera_and_clip_state_and_spans() {
    let mut state = DrawState::default();
    assert_eq!(state.cam_x, 0.0);
    assert_eq!(state.cam_y, 0.0);
    assert_eq!(state.clip, None);

    // カメラオフセット (100, 50) の適用検証
    state.set_camera(100.0, 50.0);
    let raw_rect = rasterize_rectfill(120, 80, 16, 10);
    let transformed = state.transform_and_clip_spans(&raw_rect);
    assert_eq!(transformed, vec![PixelSpan::new(20, 30, 16, 10)]);

    // クリッピング領域 (25, 32, 8, 6) を画面座標系で設定
    state.set_clip(25, 32, 8, 6);
    assert_eq!(state.clip, Some(PixelSpan::new(25, 32, 8, 6)));
    let clipped = state.transform_and_clip_spans(&raw_rect);
    // 画面座標 (20..36, 30..40) と clip (25..33, 32..38) の交差は (25, 32, 8, 6)
    assert_eq!(clipped, vec![PixelSpan::new(25, 32, 8, 6)]);

    // 画面外にはみ出す clip 指定は (0, 0, 256, 256) にクランプされること
    state.set_clip(-10, 200, 50, 100);
    assert_eq!(state.clip, Some(PixelSpan::new(0, 200, 40, 56)));

    // 幅または高さが 0 以下の clip は空領域となり何も描画されないこと
    state.set_clip(10, 10, 0, 20);
    assert!(state.is_clip_empty());
    assert!(state.transform_and_clip_spans(&raw_rect).is_empty());

    // リセット確認
    state.reset_camera();
    state.reset_clip();
    assert_eq!(state, DrawState::default());
}

#[test]
fn test_camera_and_clip_in_ruby_script() {
    let script = r#"
def update
  camera(32, 16)
end

def draw
  cls(1)
  rectfill(32, 16, 64, 64, 3)
  spr("🐰", 48, 32)
  print_text("WORLD", 40, 20, 7)

  # 画面座標系でのクリッピング設定と部分クリア
  clip(160, 8, 88, 64)
  cls(0)
  camera(100, 50)
  circfill(140, 80, 24, 11)
  line(100, 50, 200, 120, 8)
  spr("🐢", 132, 72)

  # クリッピング解除・カメラを特定オフセットに設定して終了（テスト側で状態検証）
  clip()
  camera(12, -8)
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(script, Some("test.rb")).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();

    runtime.call_update();
    assert_eq!(runtime.draw_state.borrow().cam_x, 32.0);
    assert_eq!(runtime.draw_state.borrow().cam_y, 16.0);

    runtime.call_draw();
    assert_eq!(runtime.draw_state.borrow().cam_x, 12.0);
    assert_eq!(runtime.draw_state.borrow().cam_y, -8.0);
    assert_eq!(runtime.draw_state.borrow().clip, None);
}

#[test]
fn test_camera_clip_example_script() {
    let (_, tail_data, mrb_bytes) = cli::compile_ruby_script_file(std::path::Path::new(
        "examples/camera_clip.rb",
    ))
    .expect("examples/camera_clip.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("Example should initialize");

    for _ in 0..5 {
        runtime.call_update();
        runtime.call_draw();
    }
    assert_eq!(runtime.draw_state.borrow().cam_x, 0.0);
    assert_eq!(runtime.draw_state.borrow().cam_y, 0.0);
    assert_eq!(runtime.draw_state.borrow().clip, None);
}

#[test]
fn test_sound_example_script() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("examples/sound.rb"))
            .expect("examples/sound.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("Example should initialize");
    {
        let bank = runtime.sound_bank.borrow();
        for id in 0..4 {
            let key = sound::SoundKey::Id(id);
            assert!(bank.sfx.contains_key(&key), "@SFX {} should be parsed", id);
            assert!(!bank.sfx[&key].pcm.is_empty());
        }
        let m0 = sound::SoundKey::Id(0);
        assert!(bank.music.contains_key(&m0), "@MUSIC 0 should be parsed");
        // 約 4 小節 (T140) 以上の長さ
        assert!(bank.music[&m0].pcm.len() > sound::SAMPLE_RATE as usize * 4);
    }
    for _ in 0..5 {
        runtime.call_update();
        runtime.call_draw();
    }
}

#[test]
fn test_sound_api_queues_commands() {
    let src = r#"
$SFX = ["square c2 e2 g2"]
def update
  sfx(0)
  sfx(:jump, 2, 0.5)
  sfx("tri c3")
  stop_sfx(1)
  music(0, false)
  stop_music
end
def draw; end
__END__
@MUSIC 0
ch0 T120 L4 O4 c d e f
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(src).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();
    assert!(runtime.sound_bank.borrow().sfx.contains_key(&sound::SoundKey::Id(0)));
    assert!(runtime.sound_bank.borrow().music.contains_key(&sound::SoundKey::Id(0)));

    runtime.call_update();
    {
        let bank = runtime.sound_bank.borrow();
        use sound::AudioCommand::*;
        assert_eq!(bank.pending_commands.len(), 6);
        assert!(matches!(
            &bank.pending_commands[0],
            PlaySfxKey { key: sound::SoundKey::Id(0), channel: -1, .. }
        ));
        assert!(matches!(
            &bank.pending_commands[1],
            PlaySfxInline { spec, channel: 2, .. } if spec == "jump"
        ));
        assert!(matches!(
            &bank.pending_commands[2],
            PlaySfxInline { spec, .. } if spec == "tri c3"
        ));
        assert!(matches!(bank.pending_commands[3], StopSfx { channel: 1 }));
        assert!(matches!(
            &bank.pending_commands[4],
            PlayMusic { key: sound::SoundKey::Id(0), looped: false, .. }
        ));
        assert!(matches!(bank.pending_commands[5], StopMusic));
        assert!(bank.inline_cache.contains_key("jump"));
        assert!(bank.inline_cache.contains_key("tri c3"));
    }
}

#[test]
fn test_sound_api_callable_at_top_level() {
    let src = "$t = 0\nmusic(0)\nsfx(:jump)\ndef update\n  $t += 1\nend\ndef draw; end\n__END__\n@MUSIC 0\nch0 T120 L4 O4 c d e f\n";
    let (tail, mrb) = cli::compile_ruby_script_str(src).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();
    assert_eq!(
        runtime.sound_bank.borrow().current_music_key,
        Some(sound::SoundKey::Id(0))
    );
    runtime.call_update();
    let t: i32 = runtime.vm.globals.get("$t").unwrap().as_ref().try_into().unwrap();
    assert_eq!(t, 1);
}

#[test]
fn test_game_script_sound_resources() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("game.rb"))
            .expect("game.rb should compile");
    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("game.rb should initialize");
    {
        let bank = runtime.sound_bank.borrow();
        for id in 0..=16 {
            assert!(bank.sfx.contains_key(&sound::SoundKey::Id(id)), "game.rb @SFX {} missing", id);
        }
        for id in 0..=2 {
            assert!(bank.music.contains_key(&sound::SoundKey::Id(id)), "game.rb @MUSIC {} missing", id);
        }
        // トップレベルでタイトル BGM を要求している
        assert_eq!(bank.current_music_key, Some(sound::SoundKey::Id(0)));
    }
    runtime.call_update();
    runtime.call_draw();

    // 各 @MUSIC の ch0..ch3 が同じ長さ（ループ時にズレない）であること
    let mut block: Vec<String> = Vec::new();
    let mut blocks: Vec<Vec<String>> = Vec::new();
    for line in tail_data.lines() {
        let l = line.trim();
        if l.starts_with('@') {
            if !block.is_empty() {
                blocks.push(std::mem::take(&mut block));
            }
            if !l.starts_with("@MUSIC") {
                continue;
            }
            block.push(String::new());
        } else if !block.is_empty() && l.starts_with("ch") {
            block.push(l[3..].trim().to_string());
        }
    }
    if !block.is_empty() {
        blocks.push(block);
    }
    assert_eq!(blocks.len(), 3);
    for b in &blocks {
        let lens: Vec<usize> = b[1..]
            .iter()
            .map(|s| sound::parse_and_synthesize_sfx_pcm(s).len())
            .collect();
        let max = *lens.iter().max().unwrap();
        let min = *lens.iter().min().unwrap();
        assert!(max - min < sound::SAMPLE_RATE as usize / 50, "channel lengths differ: {:?}", lens);
    }
}

#[test]
fn test_sound_sharp_is_not_comment() {
    assert_eq!(sound::strip_sound_comment("c# d# # comment"), "c# d#");
    assert_eq!(sound::strip_sound_comment("# whole line"), "");
    // シャープ付きは半音上で、ナチュラルとは異なる波形になる
    let natural = sound::parse_and_synthesize_sfx_pcm("c2 d2");
    let sharp = sound::parse_and_synthesize_sfx_pcm("c#2 d#2");
    assert_eq!(natural.len(), sharp.len());
    assert_ne!(natural, sharp);
}

#[test]
fn test_sound_hot_reload_updates_definitions() {
    let v1 = "def update; end\ndef draw; end\n__END__\n@SFX 0 c2 e2\n";
    let v2 = "def update; end\ndef draw; end\n__END__\n@SFX 0 c2 e2 g2 c3\n@SFX 1 :coin\n";
    let (tail1, mrb1) = cli::compile_ruby_script_str(v1).unwrap();
    let (tail2, mrb2) = cli::compile_ruby_script_str(v2).unwrap();
    let mut runtime = GameRuntime::new(&tail1, &mrb1, true).unwrap();
    let k0 = sound::SoundKey::Id(0);
    let k1 = sound::SoundKey::Id(1);
    let len1 = runtime.sound_bank.borrow().sfx[&k0].pcm.len();
    runtime.hot_reload(&tail2, &mrb2).unwrap();
    let bank = runtime.sound_bank.borrow();
    assert!(bank.sfx[&k0].pcm.len() > len1);
    assert!(bank.sfx.contains_key(&k1));
}

#[test]
fn test_sound_tone_and_pitch_and_music_nil() {
    let src = r#"
def update
  tone(440, 0.1, :square, 0.5, 220.0)
  tone(220, 0.05, :sine, 0.8)
  sfx(:coin, -1, 0.8, 1.5)
  sfx(0, 1, 0.9, 0.5)
  music(0, true, 0.7)
  music(nil)
  music(0)
  music(-1)
end
def draw; end
__END__
@SFX 0 c2 e2 g2
@MUSIC 0
ch0 T120 L4 O4 c d e f
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(src).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();
    runtime.call_update();

    let bank = runtime.sound_bank.borrow();
    use sound::AudioCommand::*;
    assert_eq!(bank.pending_commands.len(), 8);
    assert!(matches!(
        &bank.pending_commands[0],
        PlaySfxInline { spec, pitch, .. } if spec.starts_with("tone:440.0:") && (*pitch - 1.0).abs() < 0.01
    ));
    assert!(matches!(
        &bank.pending_commands[1],
        PlaySfxInline { spec, .. } if spec.starts_with("tone:220.0:")
    ));
    assert!(matches!(
        &bank.pending_commands[2],
        PlaySfxInline { spec, pitch, .. } if spec == "coin" && (*pitch - 1.5).abs() < 0.01
    ));
    assert!(matches!(
        &bank.pending_commands[3],
        PlaySfxKey { key: sound::SoundKey::Id(0), channel: 1, pitch, .. } if (*pitch - 0.5).abs() < 0.01
    ));
    assert!(matches!(
        &bank.pending_commands[4],
        PlayMusic { key: sound::SoundKey::Id(0), .. }
    ));
    assert!(matches!(&bank.pending_commands[5], StopMusic));
    assert!(matches!(
        &bank.pending_commands[6],
        PlayMusic { key: sound::SoundKey::Id(0), .. }
    ));
    assert!(matches!(&bank.pending_commands[7], StopMusic));
    assert_eq!(bank.current_music_key, None);
}

#[test]
fn test_sound_volume_api_getter_setter_and_clamp() {
    let src = r#"
$m0 = master_vol
$s0 = sfx_vol
$b0 = music_vol
$m1 = master_vol(1.5)
$s1 = sfx_vol(-0.5)
$b1 = music_vol(0.4)
$m2 = master_vol(0.5)
$s2 = sfx_vol(0.8)
def update; end
def draw; end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(src).unwrap();
    let runtime = GameRuntime::new(&tail, &mrb, true).unwrap();

    let get_f = |name: &str| -> f64 {
        runtime.vm.globals.get(name).unwrap().as_ref().try_into().unwrap()
    };
    assert!((get_f("$m0") - 1.0).abs() < 1e-4);
    assert!((get_f("$s0") - 1.0).abs() < 1e-4);
    assert!((get_f("$b0") - 1.0).abs() < 1e-4);
    assert!((get_f("$m1") - 1.0).abs() < 1e-4);
    assert!((get_f("$s1") - 0.0).abs() < 1e-4);
    assert!((get_f("$b1") - 0.4).abs() < 1e-4);
    assert!((get_f("$m2") - 0.5).abs() < 1e-4);
    assert!((get_f("$s2") - 0.8).abs() < 1e-4);

    let bank = runtime.sound_bank.borrow();
    assert!((bank.effective_sfx_volume(1.0) - 0.4).abs() < 1e-4);
    assert!((bank.effective_music_volume(1.0) - 0.2).abs() < 1e-4);
    assert!(bank.pending_commands.iter().any(|c| matches!(c, sound::AudioCommand::UpdateMusicVolume)));
    assert!(bank.pending_commands.iter().any(|c| matches!(c, sound::AudioCommand::UpdateSfxVolume)));
}

#[test]
fn test_sound_cooldown_and_voice_stealing() {
    let mut bank = sound::SoundBank::new(Default::default(), Default::default());

    // 同一フレーム・次フレームでは間引かれ、2フレーム後に再発音可能
    assert!(!bank.should_skip_sfx_cooldown("id:0"));
    assert!(bank.should_skip_sfx_cooldown("id:0"));
    bank.advance_frame();
    assert!(bank.should_skip_sfx_cooldown("id:0"));
    bank.advance_frame();
    assert!(!bank.should_skip_sfx_cooldown("id:0"));

    // 全チャンネルが埋まった状態で新規発音すると最古のチャンネル (0) をボイススチールする
    for i in 0..sound::NUM_SFX_CHANNELS {
        bank.advance_frame();
        let key = format!("k{}", i);
        let (ch, stolen) = bank.allocate_sfx_channel(-1, &key, 1.0, 2.0);
        assert_eq!(ch, i);
        assert!(stolen.is_none());
    }
    bank.advance_frame();
    let (ch, stolen) = bank.allocate_sfx_channel(-1, "overflow", 1.0, 2.0);
    assert_eq!(ch, 0);
    assert_eq!(stolen.as_deref(), Some("k0"));
}

#[test]
fn test_sound_hot_reload_syncs_sfx_and_bgm() {
    let v1 = r#"
music(0)
def update; end
def draw; end
__END__
@MUSIC 0
ch0 T120 L4 O4 c d e f
@MUSIC 1
ch0 T140 L4 O4 g a b c5
"#;
    let v2_same_bgm = r#"
music(0)
def update; $x = 1; end
def draw; end
__END__
@MUSIC 0
ch0 T120 L4 O4 c d e f
@MUSIC 1
ch0 T140 L4 O4 g a b c5
"#;
    let v3_switch_bgm = r#"
music(1)
def update; end
def draw; end
__END__
@MUSIC 0
ch0 T120 L4 O4 c d e f
@MUSIC 1
ch0 T140 L4 O4 g a b c5
"#;
    let (t1, m1) = cli::compile_ruby_script_str(v1).unwrap();
    let (t2, m2) = cli::compile_ruby_script_str(v2_same_bgm).unwrap();
    let (t3, m3) = cli::compile_ruby_script_str(v3_switch_bgm).unwrap();

    let mut runtime = GameRuntime::new(&t1, &m1, true).unwrap();
    runtime.sound_bank.borrow_mut().pending_commands.clear();

    // 同じ BGM ID かつ定義不変 -> SFX 全停止のみ積まれ、BGM は途切れず継続
    runtime.hot_reload(&t2, &m2).unwrap();
    {
        let bank = runtime.sound_bank.borrow();
        assert_eq!(bank.current_music_key, Some(sound::SoundKey::Id(0)));
        assert!(bank.pending_commands.iter().any(|c| matches!(c, sound::AudioCommand::StopSfx { channel: -1 })));
        assert!(!bank.pending_commands.iter().any(|c| matches!(c, sound::AudioCommand::PlayMusic { .. })));
    }

    // トップレベルの BGM ID を 1 に変更 -> 新しい BGM へ差し替え
    runtime.sound_bank.borrow_mut().pending_commands.clear();
    runtime.hot_reload(&t3, &m3).unwrap();
    {
        let bank = runtime.sound_bank.borrow();
        assert_eq!(bank.current_music_key, Some(sound::SoundKey::Id(1)));
        assert!(bank.pending_commands.iter().any(|c| matches!(
            c,
            sound::AudioCommand::PlayMusic { key: sound::SoundKey::Id(1), .. }
        )));
    }
}

#[test]
fn test_sound_pcm_helpers() {
    assert!(sound::synthesize_tone_pcm(0.0, 0.1, sound::Waveform::Square, 0.0).is_empty());
    assert!(sound::synthesize_tone_pcm(440.0, 0.0, sound::Waveform::Square, 0.0).is_empty());

    let pcm = sound::synthesize_tone_pcm(440.0, 0.1, sound::Waveform::Sine, 220.0);
    assert_eq!(pcm.len(), (sound::SAMPLE_RATE as f32 * 0.1).round() as usize);

    let same = sound::apply_pitch_to_pcm(&pcm, 1.0);
    assert_eq!(same, pcm);

    let up = sound::apply_pitch_to_pcm(&pcm, 2.0);
    assert!((up.len() as i32 - (pcm.len() as i32 / 2)).abs() <= 2);

    let down = sound::apply_pitch_to_pcm(&pcm, 0.5);
    assert!((down.len() as i32 - (pcm.len() as i32 * 2)).abs() <= 2);
}

#[test]
fn test_named_sfx_music_and_preset_override() {
    let src = r#"
$SFX = { custom_hit: "wave:saw freq:220->90 dur:0.1 env:punch" }
$MUSIC = { stage1: "ch0 T130 L8 O4 c e g c5" }
def update
  sfx(:explode)
  sfx(:jump)
  sfx(:custom_hit)
  sfx(:confirm)
  music(:boss_theme)
  music(:stage1)
end
def draw; end
__END__
@SFX :explode
wave:noise freq:240->60 dur:0.3 env:decay

@SFX :jump
wave:triangle freq:300->700 dur:0.12 env:decay

@SFX :kick
wave:noise freq:160->50 dur:0.08 env:punch

@MUSIC :boss_theme
:kick . :kick .

@MUSIC :melody_theme
ch0 T140 L8 O4 e g b > e
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(src).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();
    {
        let bank = runtime.sound_bank.borrow();
        assert!(bank.sfx.contains_key(&sound::SoundKey::Name("explode".to_string())));
        assert!(bank.sfx.contains_key(&sound::SoundKey::Name("jump".to_string())));
        assert!(bank.sfx.contains_key(&sound::SoundKey::Name("custom_hit".to_string())));
        assert!(bank.music.contains_key(&sound::SoundKey::Name("boss_theme".to_string())));
        assert!(bank.music.contains_key(&sound::SoundKey::Name("stage1".to_string())));
        assert!(bank.music.contains_key(&sound::SoundKey::Name("melody_theme".to_string())));
        assert!(!bank.music[&sound::SoundKey::Name("boss_theme".to_string())].pcm.is_empty());
    }

    runtime.call_update();
    let bank = runtime.sound_bank.borrow();
    use sound::AudioCommand::*;
    assert_eq!(bank.pending_commands.len(), 6);
    assert!(matches!(
        &bank.pending_commands[0],
        PlaySfxKey { key: sound::SoundKey::Name(n), .. } if n == "explode"
    ));
    // ユーザー定義 @SFX :jump が内蔵プリセット :jump を上書きして PlaySfxKey で呼ばれること
    assert!(matches!(
        &bank.pending_commands[1],
        PlaySfxKey { key: sound::SoundKey::Name(n), .. } if n == "jump"
    ));
    assert!(matches!(
        &bank.pending_commands[2],
        PlaySfxKey { key: sound::SoundKey::Name(n), .. } if n == "custom_hit"
    ));
    // 未上書きの内蔵プリセット :confirm は PlaySfxInline で呼ばれること
    assert!(matches!(
        &bank.pending_commands[3],
        PlaySfxInline { spec, .. } if spec == "confirm"
    ));
    assert!(matches!(
        &bank.pending_commands[4],
        PlayMusic { key: sound::SoundKey::Name(n), .. } if n == "boss_theme"
    ));
    assert!(matches!(
        &bank.pending_commands[5],
        PlayMusic { key: sound::SoundKey::Name(n), .. } if n == "stage1"
    ));
}

#[test]
fn test_synth_recipe_and_expanded_presets() {
    let pcm = sound::parse_and_synthesize_sfx_pcm(
        "wave:square freq:440->880 dur:0.15 env:decay vol:0.8",
    );
    let expected_len = (sound::SAMPLE_RATE as f32 * 0.15).round() as usize;
    assert_eq!(pcm.len(), expected_len);
    assert!(pcm.iter().any(|&s| s != 0));

    let pcm_multi = sound::parse_and_synthesize_sfx_pcm(
        "wave:pulse freq:330Hz->660Hz->440Hz dur:150ms env:punch",
    );
    assert_eq!(pcm_multi.len(), expected_len);
    assert!(pcm_multi.iter().any(|&s| s != 0));

    // 全内蔵プリセットが非空 PCM を生成できること
    for &preset in sound::BUILTIN_SFX_PRESETS {
        let p = sound::synthesize_preset_pcm(preset, 1.0, 1.0, 1.0)
            .unwrap_or_else(|| panic!("Preset :{} should synthesize", preset));
        assert!(!p.is_empty(), "Preset :{} PCM should not be empty", preset);
    }
    for alias in ["ok", "back", "sword", "water", "win", "recover", "buzzer", "boost", "chime", "walk", "boom"] {
        assert!(
            sound::synthesize_preset_pcm(alias, 1.0, 1.0, 1.0).is_some(),
            "Alias :{} should synthesize",
            alias
        );
    }
}

#[test]
fn test_uk_check_sound_static_validation() {
    // 1. 正常系: 名前付き @SFX/@MUSIC, シンセレシピ, プリセット, インライン文字列, コメント内は無視
    let valid = r#"
def update
  sfx(:explode)
  sfx(:confirm)
  sfx("wave:square freq:440->880 dur:0.1 env:decay")
  music(:theme)
  # sfx(:should_be_ignored_in_comment)
  msg = "sfx(:ignored_in_string)"
end
def draw; end
__END__
@SFX :explode wave:noise freq:200->60 dur:0.2 env:decay
@MUSIC :theme
ch0 T120 L8 O4 c d e g
"#;
    verify_ruby_script_headless(valid, 5).expect("Valid sound script should pass uk check");

    // 2. 未定義シンボル sfx(:typo_name)
    let undef_sfx = r#"
def update
  sfx(:typo_name)
end
def draw; end
"#;
    let err = verify_ruby_script_headless(undef_sfx, 5).unwrap_err();
    assert!(err.contains(":typo_name"), "Expected :typo_name in error: {}", err);

    // 3. 未定義 ID sfx(99) / music(:missing_bgm)
    let undef_id_and_music = r#"
def update
  sfx(99)
  music(:missing_bgm)
end
def draw; end
"#;
    let err2 = verify_ruby_script_headless(undef_id_and_music, 5).unwrap_err();
    assert!(err2.contains("sfx(99)"), "Expected sfx(99) in error: {}", err2);
    assert!(err2.contains(":missing_bgm"), "Expected :missing_bgm in error: {}", err2);

    // 4. @SFX シンセレシピ構文エラー
    let bad_recipe = r#"
def update; end
def draw; end
__END__
@SFX :bad
wave:unknown_wave freq:440 dur:0.1
"#;
    let err3 = verify_ruby_script_headless(bad_recipe, 5).unwrap_err();
    assert!(err3.contains("Unknown waveform"), "Expected Unknown waveform in error: {}", err3);

    // 5. @MUSIC MML 構文エラー & インライン SFX 構文エラー
    let bad_mml = r#"
def update
  sfx("wave:invalid_wave freq:440")
end
def draw; end
__END__
@MUSIC :bad_bgm
ch0 xyz123
"#;
    let err4 = verify_ruby_script_headless(bad_mml, 5).unwrap_err();
    assert!(err4.contains("@MUSIC :bad_bgm"), "Expected @MUSIC :bad_bgm in error: {}", err4);
    assert!(err4.contains("Invalid inline SFX spec"), "Expected inline spec error: {}", err4);
}

#[test]
fn test_bundle_unpack_and_external_sfx_with_named_directives() {
    let tail = r#"
@SPRITE :hero
1111
@SFX :explode
wave:noise freq:200->50 dur:0.25 env:decay
@MUSIC :boss_theme
ch0 T140 L8 O4 e g b > e
"#;
    let (_spr, _map, sfx_opt) = bundle::unpack_tail_data_to_sections(tail);
    let sfx_str = sfx_opt.expect("sfx section should exist");
    assert!(sfx_str.contains("@SFX :explode"));
    assert!(sfx_str.contains("@MUSIC :boss_theme"));

    let (sfx_map, music_map) = sound::parse_tail_sounds(&sfx_str);
    assert!(sfx_map.contains_key(&sound::SoundKey::Name("explode".to_string())));
    assert!(music_map.contains_key(&sound::SoundKey::Name("boss_theme".to_string())));
}

#[test]
fn test_oval_and_ovalfill_rasterization() {
    // 負の半径は空
    assert!(rasterize_oval(10, 10, -1, 5).is_empty());
    assert!(rasterize_oval(10, 10, 5, -1).is_empty());
    assert!(rasterize_ovalfill(10, 10, -1, 5).is_empty());
    assert!(rasterize_ovalfill(10, 10, 5, -1).is_empty());

    // 半径 (0, 0) は 1x1 点
    assert_eq!(rasterize_oval(10, 20, 0, 0), vec![PixelSpan::new(10, 20, 1, 1)]);
    assert_eq!(
        rasterize_ovalfill(10, 20, 0, 0),
        vec![PixelSpan::new(10, 20, 1, 1)]
    );

    // ry = 0 は水平線分、rx = 0 は垂直線分
    assert_eq!(rasterize_oval(10, 20, 4, 0), vec![PixelSpan::new(6, 20, 9, 1)]);
    assert_eq!(
        rasterize_ovalfill(10, 20, 4, 0),
        vec![PixelSpan::new(6, 20, 9, 1)]
    );
    assert_eq!(rasterize_oval(10, 20, 0, 3), vec![PixelSpan::new(10, 17, 1, 7)]);
    assert_eq!(rasterize_ovalfill(10, 20, 0, 3).len(), 7);

    // rx == ry の場合は circ / circfill と完全一致すること
    assert_eq!(rasterize_oval(50, 60, 8, 8), rasterize_circ(50, 60, 8));
    assert_eq!(
        rasterize_ovalfill(50, 60, 8, 8),
        rasterize_circfill(50, 60, 8)
    );

    // 横長楕円 (rx = 12, ry = 6) および縦長楕円 (rx = 5, ry = 11) の対称性と包含関係
    for &(cx, cy, rx, ry) in &[(100, 120, 12, 6), (80, 90, 5, 11)] {
        let outline = rasterize_oval(cx, cy, rx, ry);
        let filled = rasterize_ovalfill(cx, cy, rx, ry);

        // 塗りつぶし楕円のスパン数は 2 * ry + 1 本（各スキャンライン1本）
        assert_eq!(filled.len(), (2 * ry + 1) as usize);

        // 四端および中心が含まれること
        assert!(outline.iter().any(|s| s.contains(cx - rx, cy)));
        assert!(outline.iter().any(|s| s.contains(cx + rx, cy)));
        assert!(outline.iter().any(|s| s.contains(cx, cy - ry)));
        assert!(outline.iter().any(|s| s.contains(cx, cy + ry)));
        assert!(!outline.iter().any(|s| s.contains(cx, cy)));
        assert!(filled.iter().any(|s| s.contains(cx, cy)));

        // 枠線上の全ピクセルが上下左右対称であり、かつ塗りつぶし領域に含まれること
        for span in &outline {
            for py in span.y..(span.y + span.h) {
                for px in span.x..(span.x + span.w) {
                    let dx = px - cx;
                    let dy = py - cy;
                    assert!(outline.iter().any(|s| s.contains(cx - dx, cy + dy)));
                    assert!(outline.iter().any(|s| s.contains(cx + dx, cy - dy)));
                    assert!(outline.iter().any(|s| s.contains(cx - dx, cy - dy)));
                    assert!(filled.iter().any(|s| s.contains(px, py)));
                }
            }
        }
    }
}

#[test]
fn test_oval_example_script() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("examples/oval.rb"))
            .expect("examples/oval.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("Example should initialize");

    for _ in 0..5 {
        runtime.call_update();
        runtime.call_draw();
    }
}

#[test]
fn test_mouse_example_script() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("examples/mouse.rb"))
            .expect("examples/mouse.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("Mouse example should initialize");

    for _ in 0..10 {
        runtime.call_update();
        runtime.call_draw();
    }
}

#[test]
fn test_sprite_editor_example_script() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("src/builtin/sprite_editor.rb"))
            .expect("src/builtin/sprite_editor.rb should compile");

    let mut runtime =
        GameRuntime::new_internal_editor(&tail_data, &mrb_bytes, true, &["game.rb".to_string()])
            .expect("Sprite editor should initialize with args");

    assert_eq!(runtime.config.borrow().resolved_text_size(), 8);
    assert!(runtime.banks.borrow().contains_key(&0), "Bank 0 should be retained in runtime right after initialization");

    for _ in 0..10 {
        runtime.call_update_result().expect("call_update should succeed");
        runtime.call_draw_result().expect("call_draw should succeed");
    }

    // スプライトエディタで出力される形式が __END__ リソースとして正常にパースできることを検証
    let sample_output = r#"
@SPRITE 0
....77....77....
...7EE7..7EE7...
...7EE7..7EE7...
...7777..7777...
...7777777777...
..888888888888..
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
"#;
    let sprites = parse_tail_resources(sample_output);
    assert!(sprites.contains_key(&0));
    let sp0 = &sprites[&0];
    assert_eq!(sp0.width, 16);
    assert_eq!(sp0.height, 16);
    // (0, 0) は '.' (透明)
    assert_eq!(sp0.rgba[3], 0);
    // (4, 0) は '7' (白 = 0xFF, 0xF1, 0xE8, 0xFF)
    let off = 4 * 4;
    assert_eq!(sp0.rgba[off + 3], 255);
}

#[test]
fn test_pal_and_palt_state_and_sprite_rgba() {
    let mut state = DrawState::default();
    assert!(state.is_default_palette());
    assert_eq!(state.map_color_index(8), 8);

    // pal(8, 12): 8 (Red) -> 12 (Blue)
    state.set_pal(8, 12);
    assert!(!state.is_default_palette());
    assert_eq!(state.map_color_index(8), 12);
    assert_eq!(state.map_color(8), PALETTE[12]);
    // 負数・16以上のインデックスも mod 16 でラップアラウンド
    state.set_pal(-8, 28); // -8 mod 16 == 8, 28 mod 16 == 12
    assert_eq!(state.map_color_index(24), 12);

    state.reset_pal();
    assert!(state.is_default_palette());
    assert_eq!(state.map_color_index(8), 8);

    // palt(1, true): 色1を透過に設定
    state.set_palt(1, true);
    assert!(!state.is_default_palette());
    assert_eq!(state.palt_mask, 1 << 1);
    state.set_palt(1, false);
    assert!(state.is_default_palette());

    // スプライトの RGBA パレット置換 & 透過マスク検証
    // (0,0)=1(Dark Blue), (1,0)=8(Red), (2,0)=0(Black), (3,0)='.'(Transparent)
    let sp = SpriteData::from_lines(&["180."]);
    let mut pal_map = DEFAULT_PAL_MAP;
    pal_map[8] = 12; // Red -> Blue
    let palt_mask = 1 << 1; // Dark Blue を透明化
    let transformed = sp.apply_palette(&pal_map, palt_mask, &PALETTE_RGBA);

    // (0,0): Dark Blue (1) -> palt により透明 [0, 0, 0, 0]
    assert_eq!(&transformed[0..4], &[0, 0, 0, 0]);
    // (1,0): Red (8) -> Blue (12)
    assert_eq!(&transformed[4..8], &PALETTE_RGBA[12]);
    // (2,0): Black (0) -> 不透明の黒のまま
    assert_eq!(&transformed[8..12], &PALETTE_RGBA[0]);
    // (3,0): 元から透明 '.' -> 透明のまま
    assert_eq!(&transformed[12..16], &[0, 0, 0, 0]);
}

#[test]
fn test_pal_and_palt_in_ruby_script() {
    let ruby_code = r#"
$ok = false
def update
  pal(8, 12)
  pal([0, 1, 2, 3, 4, 5, 6, 7, 12, 9, 10, 11, 8, 13, 14, 15])
  palt(0, true)
  palt(1, true)
  palt(0, false)
  $ok = true
end
def draw
  cls(0)
  rectfill(10, 10, 20, 20, 8)
  oval(30, 30, 10, 6, 8)
  spr(0, 16, 16)
  spr("🐰", 32, 16)
  print_text("PAL", 4, 4, 8)
  pal()
  palt()
end
__END__
@SPRITE 0
180.
"#;
    let (tail, mrb) =
        cli::compile_ruby_script_str(ruby_code).expect("Ruby script should compile");
    let mut runtime = GameRuntime::new(&tail, &mrb, true).expect("Runtime should init");
    runtime.call_update();
    runtime.call_draw();
    let ok_obj = runtime.vm.globals.get("$ok").expect("$ok should exist");
    assert_eq!(
        bool::try_from(ok_obj.as_ref()).expect("$ok should be bool"),
        true
    );
    assert!(runtime.draw_state.borrow().is_default_palette());
}

#[test]
fn test_pal_example_script() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("examples/pal.rb"))
            .expect("examples/pal.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("Example should initialize");

    for _ in 0..5 {
        runtime.call_update();
        runtime.call_draw();
    }
}

#[test]
fn test_tilemap_parse_and_mget_mset() {
    let data = r#"
@SPRITE 1 🌲
@SPRITE 2 🍎
@MAP 0 0
1.2a
1 0 12 0x1F
@MAP 10 5
3,4,.,7
"#;
    let sprites = parse_tail_resources(data);
    assert!(sprites.contains_key(&1));
    assert!(sprites.contains_key(&2));

    let mut tmap = parse_tail_map(data);
    // Row 0 (compact hex mode): '1'->1, '.'-> -1 (empty), '2'->2, 'a'->10
    assert_eq!(tmap.get(0, 0), 1);
    assert_eq!(tmap.get(1, 0), -1);
    assert_eq!(tmap.get(2, 0), 2);
    assert_eq!(tmap.get(3, 0), 10);
    // Row 1 (space-separated mode): 1, 0 (tile 0), 12, 31
    assert_eq!(tmap.get(0, 1), 1);
    assert_eq!(tmap.get(1, 1), 0);
    assert_eq!(tmap.get(2, 1), 12);
    assert_eq!(tmap.get(3, 1), 31);
    // Second @MAP block at offset (10, 5): 3, 4, -1, 7
    assert_eq!(tmap.get(10, 5), 3);
    assert_eq!(tmap.get(11, 5), 4);
    assert_eq!(tmap.get(12, 5), -1);
    assert_eq!(tmap.get(13, 5), 7);
    assert_eq!(tmap.width, 14);
    assert_eq!(tmap.height, 6);

    // mset で書き換え・ID=0有効保持・負数消去確認
    tmap.set(1, 0, 99);
    assert_eq!(tmap.get(1, 0), 99);
    tmap.set(1, 0, 0); // 0 は有効なタイルID
    assert_eq!(tmap.get(1, 0), 0);
    assert!(tmap.cells.contains_key(&(1, 0)));
    tmap.set(1, 0, -1); // 負数は空マス化
    assert_eq!(tmap.get(1, 0), -1);
    assert!(!tmap.cells.contains_key(&(1, 0)));
}

#[test]
fn test_map_mget_mset_in_ruby_script_and_hot_reload() {
    let script_v1 = r#"
$tile_at_2_0 = 0
def update
  $tile_at_2_0 = mget(2, 0)
  mdel(2, 0)
  mset(5, 3, 2)
end
def draw
  cls(0)
  map(0, 0, 0, 0, 8, 4)
end
__END__
@SPRITE 1 🌲
@SPRITE 2 🍎
@MAP 0 0
11211111
1......1
"#;
    let (tail_v1, mrb_v1) = cli::compile_ruby_script_str(script_v1).unwrap();
    let mut runtime = GameRuntime::new(&tail_v1, &mrb_v1, true).unwrap();
    runtime.call_update();
    runtime.call_draw();

    let read_val: i32 = runtime
        .vm
        .globals
        .get("$tile_at_2_0")
        .unwrap()
        .as_ref()
        .try_into()
        .unwrap();
    assert_eq!(read_val, 2);
    assert_eq!(runtime.tilemap.borrow().get(2, 0), -1);
    assert_eq!(runtime.tilemap.borrow().get(5, 3), 2);

    // @MAP を変更せずにコードだけホットリロードした場合、実行時の mset 変更が維持されること
    let script_v2 = r#"
$tile_at_2_0 = 0
def update
  $tile_at_2_0 = mget(5, 3)
end
def draw
  map()
end
__END__
@SPRITE 1 🌲
@SPRITE 2 🍎
@MAP 0 0
11211111
1......1
"#;
    let (tail_v2, mrb_v2) = cli::compile_ruby_script_str(script_v2).unwrap();
    runtime.hot_reload(&tail_v2, &mrb_v2).unwrap();
    assert_eq!(runtime.tilemap.borrow().get(2, 0), -1);
    assert_eq!(runtime.tilemap.borrow().get(5, 3), 2);

    // @MAP 自体を編集してホットリロードした場合、新しい @MAP が反映されること
    let script_v3 = r#"
$tile_at_2_0 = 0
def update
end
def draw
  map()
end
__END__
@SPRITE 1 🌲
@SPRITE 2 🍎
@MAP 0 0
22222222
"#;
    let (tail_v3, mrb_v3) = cli::compile_ruby_script_str(script_v3).unwrap();
    runtime.hot_reload(&tail_v3, &mrb_v3).unwrap();
    assert_eq!(runtime.tilemap.borrow().get(2, 0), 2);
    assert_eq!(runtime.tilemap.borrow().get(5, 3), -1);
}

#[test]
fn test_tilemap_example_script() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("examples/tilemap.rb"))
            .expect("examples/tilemap.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("Example should initialize");

    for _ in 0..5 {
        runtime.call_update();
        runtime.call_draw();
    }
}



#[test]
fn test_parse_tail_objects_and_ruby_api() {
    let sample = r#"
@MAP 0 0
1111
1001

@OBJECTS
# type x y [properties]
player 48 48 spr="🐰" hp=100
apple 144 32 spr="🍎" score=100 sound="coin"
door 160 80 spr=13 target="stage2:16,32" key_id="gold"
enemy 208 48 spr="🦇" hp=30 speed=1.5 patrol="lr"
sign 112 112 spr=14 text="Hello world! Danger ahead."
zone 64 64 w=48 h=32 name="boss_trigger" once=true active
"#;

    let objs = parse_tail_objects(sample);
    assert_eq!(objs.len(), 6);

    // 1. player
    let p = &objs[0];
    assert_eq!(p.obj_type, "player");
    assert_eq!(p.x, 48);
    assert_eq!(p.y, 48);
    assert_eq!(p.props.get("spr"), Some(&MapPropValue::String("🐰".to_string())));
    assert_eq!(p.props.get("hp"), Some(&MapPropValue::Integer(100)));

    // 2. apple
    let a = &objs[1];
    assert_eq!(a.obj_type, "apple");
    assert_eq!(a.x, 144);
    assert_eq!(a.y, 32);
    assert_eq!(a.props.get("score"), Some(&MapPropValue::Integer(100)));
    assert_eq!(a.props.get("sound"), Some(&MapPropValue::String("coin".to_string())));

    // 3. door (spr as int)
    let d = &objs[2];
    assert_eq!(d.obj_type, "door");
    assert_eq!(d.props.get("spr"), Some(&MapPropValue::Integer(13)));
    assert_eq!(d.props.get("target"), Some(&MapPropValue::String("stage2:16,32".to_string())));

    // 4. enemy (float speed)
    let e = &objs[3];
    assert_eq!(e.obj_type, "enemy");
    assert_eq!(e.props.get("speed"), Some(&MapPropValue::Float(1.5)));

    // 5. sign (quoted space string)
    let s = &objs[4];
    assert_eq!(s.obj_type, "sign");
    assert_eq!(s.props.get("text"), Some(&MapPropValue::String("Hello world! Danger ahead.".to_string())));

    // 6. zone (flag boolean)
    let z = &objs[5];
    assert_eq!(z.obj_type, "zone");
    assert_eq!(z.props.get("w"), Some(&MapPropValue::Integer(48)));
    assert_eq!(z.props.get("h"), Some(&MapPropValue::Integer(32)));
    assert_eq!(z.props.get("once"), Some(&MapPropValue::Bool(true)));
    assert_eq!(z.props.get("active"), Some(&MapPropValue::Bool(true)));

    // Ruby API execution test
    let script = format!(r#"
$found_player = nil
$found_apples = []
$type_checks_ok = true
objects.each do |obj|
  $type_checks_ok = false unless obj[:type].is_a?(Symbol)
  if obj[:type] == :player
    $found_player = obj
    $type_checks_ok = false unless obj[:type].to_sym == :player && obj[:type].to_s == "player"
  end
end

map_objects(:player).each do |p|
  $type_checks_ok = false unless p[:type].is_a?(Symbol) && p[:type] == :player && p[:type].to_sym == :player && p[:type].to_s == "player"
end

objects(:apple).each do |a|
  $found_apples << a
end

$obj_count = objects.size

def update
end
def draw
end
__END__
{}
"#, sample);

    let (tail, mrb) = cli::compile_ruby_script_str(&script).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();
    println!("GLOBALS: {:?}", runtime.vm.globals.keys().collect::<Vec<_>>());
    runtime.call_update_result().unwrap();

    // Verify globals
    let found_p = runtime.vm.globals.get("$found_player").expect("found player");
    assert!(!found_p.is_nil());
    let type_checks_ok = runtime.vm.globals.get("$type_checks_ok").expect("type checks ok");
    assert!(matches!(type_checks_ok.value, RValue::Bool(true)), "$type_checks_ok must be true");
    let apples = runtime.vm.globals.get("$found_apples").expect("found apples");
    if let RValue::Array(ref arr) = apples.value {
        assert_eq!(arr.borrow().len(), 1);
    } else {
        panic!("$found_apples must be array");
    }
    let count_val = runtime.vm.globals.get("$obj_count").expect("obj count");
    if let RValue::Integer(cnt) = count_val.value {
        assert_eq!(cnt, 6);
    } else {
        panic!("$obj_count must be 6");
    }
}


#[test]
fn test_usakame_survivors_full_simulation() {
    let (full_src, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("game.rb"))
            .expect("game.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("game.rb should initialize");

    // 1. タイトル画面での update / draw
    for _ in 0..3 {
        runtime.call_update();
        runtime.call_draw();
    }

    // 2. ゲーム開始・全武器解禁・全敵スポーン・スキル・タッグ切替・描画の総合検証スクリプトを実行
    let (code_prefix, _) = bundle::split_ruby_source_and_tail(&full_src);
    let sim_driver = format!(
        "{}\n{}",
        code_prefix,
        r#"
def run_full_sim
  start_new_game
  # 全アップグレードを Lv2 にして全ウェポン(🥕🛡️⚡🔥🌙🧲❤️⭐)を同時稼働させる
  $upg_lv = [2, 2, 2, 2, 2, 2, 2, 2]
  # 全種類の敵(0..6)をスポーン
  spawn_enemy(0, 260, 248)
  spawn_enemy(1, 230, 248)
  spawn_enemy(2, 248, 270)
  spawn_enemy(3, 248, 220)
  spawn_enemy(4, 280, 260)
  spawn_enemy(5, 290, 248)
  spawn_enemy(6, 200, 248)

  # 60フレーム戦闘を進める
  step = 0
  while step < 60
update
draw
if step == 10
  trigger_active_skill
elsif step == 20
  $tag_gauge = 100
  trigger_tag_switch
elsif step == 30
  trigger_active_skill
elsif step == 40
  break_tile_at(3, 1)
  break_tile_at(4, 2)
end
step += 1
  end

  # 全種類のアイテム回収とレベルアップ遷移・選択の検証
  spawn_item($px, $py, 0, 5)
  spawn_item($px, $py, 1, 10)
  spawn_item($px, $py, 2, 20)
  spawn_item($px, $py, 3, 25)
  spawn_item($px, $py, 4, 1)
  spawn_item($px, $py, 5, 1)
  update_items
  if $state == STATE_LEVELUP
draw
apply_upgrade($choices[0])
$state = STATE_PLAY
  end

  # VICTORY 画面と GAMEOVER 画面の描画検証
  $state = STATE_VICTORY
  update
  draw
  $state = STATE_GAMEOVER
  update
  draw
end
"#
    );

    let (_, sim_mrb) = cli::compile_ruby_script_str(&sim_driver).unwrap();
    runtime.hot_reload(&tail_data, &sim_mrb).unwrap();
    mrb_funcall(&mut runtime.vm, None, "run_full_sim", &[])
        .expect("Full simulation of USAKAME SURVIVORS should succeed without any Ruby error");
}

#[test]
fn test_demo_example_script() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("examples/demo.rb"))
            .expect("examples/demo.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("examples/demo.rb should initialize");

    // 登場歩行 -> 全会話 -> 暗転完了まで 3500 フレーム回して完走を検証
    for _ in 0..3500 {
        runtime.call_update();
        runtime.call_draw();
    }
}

#[test]
fn test_resolution_example_script() {
    let (full_src, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("examples/resolution.rb"))
            .expect("examples/resolution.rb should compile");

    let initial_config = parse_config_from_source(&full_src);
    assert_eq!(initial_config.screen_width, 640);
    assert_eq!(initial_config.screen_height, 480);
    assert_eq!(initial_config.window_scale, 2.0);
    assert_eq!(initial_config.sprite_scale, 2.0);
    assert_eq!(initial_config.text_size, 16);

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("examples/resolution.rb should initialize");

    assert_eq!(runtime.config.borrow().screen_width, 640);
    assert_eq!(runtime.config.borrow().screen_height, 480);
    assert_eq!(runtime.config.borrow().sprite_scale, 2.0);
    assert_eq!(runtime.config.borrow().text_size, 16);

    assert!(runtime.sprites.borrow().contains_key(&1), "Sprite 1 should be loaded");
    assert!(runtime.sprites.borrow().contains_key(&2), "Sprite 2 should be loaded");
    assert!(runtime.sprites.borrow().contains_key(&3), "Sprite 3 should be loaded");
    assert_eq!(runtime.tilemap.borrow().get(0, 0), 3, "Tilemap at (0, 0) should be 3");

    for _ in 0..60 {
        runtime.call_update();
        runtime.call_draw();
    }
}



#[test]
fn test_split_game_example_script() {
    // examples/split_game.rb の自動コンパイル・リソース結合をテスト
    let split_script = std::path::Path::new("examples/split_game.rb");
    assert!(split_script.exists());

    // 外部リソース (.spr, .map, .sfx) が自動検出され、マージされていること
    let (_full_src, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(split_script).expect("split_game.rb should compile");

    assert!(tail_data.contains("@SPRITE 0"), "Should contain @SPRITE from split_game.spr");
    assert!(tail_data.contains("@MAP 0 0"), "Should contain @MAP from split_game.map");
    assert!(tail_data.contains("@SFX 0"), "Should contain @SFX from split_game.sfx");
    assert!(tail_data.contains("@MUSIC 0"), "Should contain @MUSIC from split_game.sfx");

    // ランタイム起動
    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("split_game.rb should initialize");

    // スプライトとマップが正常に初期化されていること
    assert!(runtime.sprites.borrow().contains_key(&0));
    assert!(runtime.sprites.borrow().contains_key(&1));
    assert_eq!(runtime.tilemap.borrow().get(0, 0), 3, "Outer tile should be water (3)");

    // update と draw を複数フレーム回す
    for _ in 0..10 {
        runtime.call_update_result().expect("split_game update should succeed");
        runtime.call_draw_result().expect("split_game draw should succeed");
    }

    // uk pack でスタンドアロンスクリプトにパックできることのテスト
    let temp_packed = std::env::temp_dir().join("test_split_packed.rb");
    let packed_content = bundle::pack_script_to_standalone_source(split_script).unwrap();
    std::fs::write(&temp_packed, &packed_content).unwrap();

    assert!(packed_content.contains("__END__"));
    assert!(packed_content.contains("@SPRITE 0"));
    assert!(packed_content.contains("@MAP 0 0"));
    assert!(packed_content.contains("@SFX 0"));

    let _ = std::fs::remove_file(&temp_packed);
}

#[test]
fn test_rabbit_knight_example_script() {
    let script = std::path::Path::new("examples/rabbit_knight.rb");
    assert!(script.exists());

    let (_full_src, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(script).expect("rabbit_knight.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("rabbit_knight.rb should initialize");

    // スプライト 0〜5 (うさぎ剣士) と 6〜8 (タイル) が存在すること
    for id in 0..=8 {
        assert!(
            runtime.sprites.borrow().contains_key(&id),
            "Sprite {} should be defined",
            id
        );
    }

    // 複数フレーム実行 (update と draw)
    for _ in 0..15 {
        runtime
            .call_update_result()
            .expect("rabbit_knight update should succeed");
        runtime
            .call_draw_result()
            .expect("rabbit_knight draw should succeed");
    }

    // can_move_to? (移動判定) が正常に動作することを検証
    let can_move = mrb_funcall(
        &mut runtime.vm,
        None,
        "can_move_to?",
        &[Rc::new(RObject::integer(32)), Rc::new(RObject::integer(32))],
    )
    .expect("can_move_to? should succeed");
    assert_eq!(can_move.as_ref(), &RObject::boolean(true));

    // @OBJECTS から初期位置 ($px, $py) とリンゴ ($apples) が初期化されていること
    let px = runtime.vm.globals.get("$px").expect("$px should exist");
    assert!(matches!(px.value, RValue::Integer(32)));
    let py = runtime.vm.globals.get("$py").expect("$py should exist");
    assert!(matches!(py.value, RValue::Integer(32)));

    let apples = runtime.vm.globals.get("$apples").expect("$apples should exist");
    if let RValue::Array(ref arr) = apples.value {
        assert_eq!(arr.borrow().len(), 5, "apples should have 5 items selected from candidate objects");
    } else {
        panic!("$apples must be an array");
    }

    // タイルマップエディタのロード互換性: load_resource_objects で 15 個のオブジェクトが読み取れること
    let tail_objs = parse_tail_objects(&tail_data);
    assert_eq!(tail_objs.len(), 15, "rabbit_knight.rb should have 1 player + 14 apples");
    assert_eq!(tail_objs[0].obj_type, "player");
    assert_eq!(tail_objs[0].x, 32);
    assert_eq!(tail_objs[0].y, 32);
}

#[test]
fn test_bank_parse_and_sprite_sync() {
    let tail = "@SPRITE 0\n7777\n7777\n@SPRITE 1\n8888\n8888\n";
    let (sprites, banks, _, _) = parse_tail_resources_full(tail, None);

    assert!(sprites.contains_key(&0));
    assert!(sprites.contains_key(&1));
    assert!(banks.contains_key(&0));

    let bank0 = &banks[&0];
    assert_eq!(bank0.width, 256);
    assert_eq!(bank0.height, 256);

    // Bank 0 の (0, 0) にスプライト 0 (色 7 = 白) が反映されていること
    let off0 = 0;
    assert_eq!(&bank0.rgba[off0..off0 + 4], &PALETTE_RGBA[7]);

    // Bank 0 の (16, 0) にスプライト 1 (色 8 = 赤) が反映されていること
    let off1 = 16 * 4;
    assert_eq!(&bank0.rgba[off1..off1 + 4], &PALETTE_RGBA[8]);

    // PNG エンコードとデコードの往復
    let png_bytes = bank0.to_png_bytes().expect("Should encode bank to PNG");
    let decoded_bank = BankData::from_png_bytes(0, &png_bytes).expect("Should decode bank from PNG");
    assert_eq!(bank0.rgba, decoded_bank.rgba);
}

#[test]
fn test_bank_api_and_blt_in_ruby_script() {
    let src = r#"
spr_bank(0)
map_bank(0)

def update
end

def draw
  cls(0)
  # 基本スプライト (16x16)
  spr(0, 10, 20)
  # 左右反転
  spr(0, 30, 20, true, false)
  # PICO-8 スタイル: 2x2タイル (32x32) 描画
  spr(0, 50, 20, 2, 2)
  # PICO-8 スタイル: 2x2タイル + 左右反転
  spr(0, 90, 20, 2, 2, true, false)

  # blt: バンク0の (0, 0) から 18x16 px を描画
  blt(10, 60, 0, 0, 0, 18, 16)
  # blt: 負数フリップ (左右反転)
  blt(40, 60, 0, 0, 0, -18, 16)
  # blt: 回転と拡大
  blt(80, 60, 0, 0, 0, 18, 16, 45, 1.5)

  # マップ描画 (第7引数でバンク指定も可能)
  map(0, 0, 0, 100, 4, 4, 0)
end
__END__
@SPRITE 0
7777777777777777
7777777777777777
"#;
    let (tail_data, mrb_bytes) = cli::compile_ruby_script_str(src).unwrap();
    let mut runtime = GameRuntime::new(&tail_data, &mrb_bytes, true).unwrap();

    // update, draw が正常に動作すること
    runtime.call_update_result().unwrap();
    runtime.call_draw_result().unwrap();

    assert_eq!(*runtime.active_spr_bank.borrow(), 0);
    assert_eq!(*runtime.active_map_bank.borrow(), 0);
}




#[test]
fn test_exception_stacktrace_reporting() {
    let script = r#"
def helper_func
  raise "sample custom error"
end

def update
  helper_func
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(script, Some("my_game.rb")).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();
    let res = runtime.call_update_result();
    assert!(res.is_err());
    let err = res.unwrap_err();

    assert_eq!(err.title, "RuntimeError: sample custom error");
    assert!(err.backtrace.iter().any(|f| f.contains("my_game.rb:3") && f.contains("helper_func")));
    assert!(err.backtrace.iter().any(|f| f.contains("my_game.rb:7") && f.contains("update")));
    assert!(err.full_message.contains("[Ruby Exception in `update`] RuntimeError: sample custom error"));
    assert!(err.full_message.contains("my_game.rb:3:in helper_func"));
    assert!(err.full_message.contains("my_game.rb:7:in update"));
}

#[test]
fn test_syntax_error_message_with_line_and_col() {
    let script = "def foo
";
    let res = cli::compile_ruby_script_str_with_filename(script, Some("broken.rb"));
    assert!(res.is_err());
    let err = res.unwrap_err();
    assert!(err.contains("broken.rb:1:8: syntax error"));
}

#[test]
fn test_error_recovery_and_restart() {
    // 1. 最初は例外が発生するスクリプト
    let bug_script = r#"
def update
  undefined_variable_or_method
end
"#;
    let (tail1, mrb1) = cli::compile_ruby_script_str_with_filename(bug_script, Some("game.rb")).unwrap();
    let mut runtime = GameRuntime::new(&tail1, &mrb1, true).unwrap();
    let res1 = runtime.call_update_result();
    assert!(res1.is_err());
    let err1 = res1.unwrap_err();
    assert!(err1.full_message.contains("game.rb"));

    // 2. 修正したスクリプトで再スタート（新規 GameRuntime の初期化）
    let fixed_script = r#"
$count = 0
def update
  $count += 1
end
"#;
    let (tail2, mrb2) = cli::compile_ruby_script_str_with_filename(fixed_script, Some("game.rb")).unwrap();
    let mut restarted_runtime = GameRuntime::new(&tail2, &mrb2, true).expect("Restart should succeed");
    let res2 = restarted_runtime.call_update_result();
    assert!(res2.is_ok());

    let count_val = restarted_runtime.vm.globals.get("$count").unwrap();
    assert!(matches!(count_val.value, RValue::Integer(1)));
}

#[test]
fn test_script_error_overlay_non_blocking_behavior() {
    // 実行時に例外が発生しても GameRuntime がパニックせず、エラー情報を保持して後続フレームを実行できる
    let script = r#"
$frame = 0

def update
  $frame += 1
  undefined_variable_or_method
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(script, Some("nomethod.rb")).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();

    // 1フレーム目: NoMethodError でエラーが返る
    let err1 = runtime.call_update_result().unwrap_err();
    assert!(err1.full_message.contains("nomethod.rb") || err1.title.contains("undefined"));

    // ゲームは強制終了せず、ランタイムは生きておりグローバル変数も更新されている
    let f1 = runtime.vm.globals.get("$frame").unwrap();
    assert!(matches!(f1.value, RValue::Integer(1)));

    // 2. ホットリロードでバグを修正したスクリプトを適用
    let fixed_script = r#"
def update
  $frame += 1
end
"#;
    let (tail_v2, mrb_v2) = cli::compile_ruby_script_str_with_filename(fixed_script, Some("nomethod.rb")).unwrap();
    runtime.hot_reload(&tail_v2, &mrb_v2).expect("Hot reload should succeed");

    // 2フレーム目: 状態（$frame = 1）を維持したまま正常に復旧して完了
    let res2 = runtime.call_update_result();
    assert!(res2.is_ok());

    let f2 = runtime.vm.globals.get("$frame").unwrap();
    assert!(matches!(f2.value, RValue::Integer(2)));
}

#[test]
fn test_game_restart_resets_globals_and_state() {
    let script = r#"
$score = 100
$x = 10

def update
  $score += 50
  $x += 20
end

def draw
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();

    // 初期状態の確認
    let s0: i32 = runtime.vm.globals.get("$score").unwrap().as_ref().try_into().unwrap();
    let x0: i32 = runtime.vm.globals.get("$x").unwrap().as_ref().try_into().unwrap();
    assert_eq!(s0, 100);
    assert_eq!(x0, 10);

    // 1フレーム実行
    runtime.call_update();
    let s1: i32 = runtime.vm.globals.get("$score").unwrap().as_ref().try_into().unwrap();
    let x1: i32 = runtime.vm.globals.get("$x").unwrap().as_ref().try_into().unwrap();
    assert_eq!(s1, 150);
    assert_eq!(x1, 30);

    // ホットリロード時は状態が継続される（普段の動作）
    runtime.hot_reload(&tail, &mrb).expect("Hot reload should succeed");
    let s_reloaded: i32 = runtime.vm.globals.get("$score").unwrap().as_ref().try_into().unwrap();
    let x_reloaded: i32 = runtime.vm.globals.get("$x").unwrap().as_ref().try_into().unwrap();
    assert_eq!(s_reloaded, 150);
    assert_eq!(x_reloaded, 30);

    // リスタート時は先頭からやり直される（初期値にリセットされる）
    runtime.restart(&tail, &mrb).expect("Restart should succeed");
    let s_restarted: i32 = runtime.vm.globals.get("$score").unwrap().as_ref().try_into().unwrap();
    let x_restarted: i32 = runtime.vm.globals.get("$x").unwrap().as_ref().try_into().unwrap();
    assert_eq!(s_restarted, 100);
    assert_eq!(x_restarted, 10);
}

#[test]
fn test_ruby_restart_api() {
    let script = r#"
def update
  restart
end

def draw
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut runtime = GameRuntime::new(&tail, &mrb, true).unwrap();

    assert!(!runtime.is_restart_requested());

    // update 内で restart を呼び出す
    runtime.call_update();
    assert!(runtime.is_restart_requested());

    runtime.reset_restart_request();
    assert!(!runtime.is_restart_requested());

    // reset エイリアスのテスト
    let script_reset = r#"
def update
  reset
end

def draw
end
"#;
    let (tail2, mrb2) = cli::compile_ruby_script_str(script_reset).unwrap();
    let mut runtime2 = GameRuntime::new(&tail2, &mrb2, true).unwrap();
    assert!(!runtime2.is_restart_requested());
    runtime2.call_update();
    assert!(runtime2.is_restart_requested());
}

#[test]
fn test_tiny_dungeon_example_script() {
    let script = std::path::Path::new("examples/tiny_dungeon.rb");
    assert!(script.exists());

    let (_full_src, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(script).expect("tiny_dungeon.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("tiny_dungeon.rb should initialize");

    // @SHEET から 0〜131 の全132タイルがロードされていること
    assert!(
        runtime.sprites.borrow().len() >= 132,
        "Should load at least 132 sprites from @SHEET"
    );
    for id in 0..132 {
        assert!(
            runtime.sprites.borrow().contains_key(&id),
            "Sprite {} should be loaded",
            id
        );
    }

    // 複数フレーム実行 (update と draw)
    for _ in 0..15 {
        runtime
            .call_update_result()
            .expect("tiny_dungeon update should succeed");
        runtime
            .call_draw_result()
            .expect("tiny_dungeon draw should succeed");
    }

    // can_walk? の呼び出しテスト (移動判定が正常に動作し、例外が出ないこと)
    let can_walk = mrb_funcall(
        &mut runtime.vm,
        None,
        "can_walk?",
        &[Rc::new(RObject::integer(64)), Rc::new(RObject::integer(64))],
    )
    .expect("can_walk? should succeed");
    assert_eq!(can_walk.as_ref(), &RObject::boolean(true));

    // 画面端スクロールのテスト (プレイヤーが右下へ移動するとカメラがスクロールすること)
    runtime.vm.globals.insert("$px".to_string(), Rc::new(RObject::integer(300)));
    runtime.vm.globals.insert("$py".to_string(), Rc::new(RObject::integer(300)));
    runtime.call_update_result().expect("update should succeed");
    runtime.call_draw_result().expect("draw should succeed");

    let cam_x: i32 = runtime.vm.globals.get("$cam_x").unwrap().as_ref().try_into().unwrap();
    let cam_y: i32 = runtime.vm.globals.get("$cam_y").unwrap().as_ref().try_into().unwrap();
    assert!(cam_x > 0, "cam_x should scroll when player moves right");
    assert!(cam_y > 0, "cam_y should scroll when player moves down");

    // @OBJECTS から player, chests, monsters が正しく読み込まれていること
    let px = runtime.vm.globals.get("$px").expect("$px should exist");
    assert!(matches!(px.value, RValue::Integer(300))); // 上記テストで 300 に変更済み
    let chests = runtime.vm.globals.get("$chests").expect("$chests should exist");
    if let RValue::Array(ref arr) = chests.value {
        assert_eq!(arr.borrow().len(), 9, "$chests should have 9 items");
    } else {
        panic!("$chests must be an array");
    }

    let monsters = runtime.vm.globals.get("$monsters").expect("$monsters should exist");
    if let RValue::Array(ref arr) = monsters.value {
        assert_eq!(arr.borrow().len(), 6, "$monsters should have 6 items");
    } else {
        panic!("$monsters must be an array");
    }
}

#[test]
fn test_png_backed_resource_read_only_in_sprite_editor() {
    // 外部 PNG 参照リソースの判定テスト
    assert!(check_resource_read_only("examples/tiny_dungeon.spr"));
    assert!(check_resource_read_only("examples/tiny_dungeon.rb"));
    assert!(check_resource_read_only("examples/tiny_dungeon.png"));
    assert!(!check_resource_read_only("game.rb"));

    // スプライトエディタで tiny_dungeon.rb を開いて正常に読み込み専用として起動・描画できること
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("src/builtin/sprite_editor.rb"))
            .expect("src/builtin/sprite_editor.rb should compile");

    let mut runtime =
        GameRuntime::new_internal_editor(&tail_data, &mrb_bytes, true, &["examples/tiny_dungeon.rb".to_string()])
            .expect("Sprite editor should initialize with tiny_dungeon.rb");

    for _ in 0..10 {
        runtime.call_update_result().expect("call_update should succeed");
        runtime.call_draw_result().expect("call_draw should succeed");
    }

    // $is_read_only グローバル変数が true であること
    let is_ro = runtime.vm.globals.get("$is_read_only");
    assert_eq!(is_ro.map(|v| v.as_ref().clone()), Some(RObject::boolean(true)));

    // フルカラーPNGのテクスチャが16色に減色されずにそのままバンク0に保持されていること
    let original_png_bytes = std::fs::read("examples/tiny_dungeon.png").expect("Read tiny_dungeon.png");
    let original_img = Image::from_file_with_format(&original_png_bytes, Some(ImageFormat::Png)).unwrap();
    let banks = runtime.banks.borrow();
    let bank0 = banks.get(&0).expect("Bank 0 should be loaded");
    // 左上タイルの不透明ピクセル（例: 0, 0 や 4, 4 等）の色を検証
    // tiny_dungeon.png のタイルの色は PALETTE_RGBA 16色以外のフルカラー色
    let orig_px = &original_img.bytes[0..4];
    assert_eq!(&bank0.rgba[0..4], orig_px, "Original full-color pixels should be preserved without palette reduction");
}





#[test]
fn test_sheet_dimensions_auto_detect_and_bank_size() {
    let script = std::path::Path::new("examples/tiny_dungeon.rb");
    assert!(script.exists());

    let (_full_src, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(script).expect("tiny_dungeon.rb should compile");

    let runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("tiny_dungeon.rb should initialize");

    let banks = runtime.banks.borrow();
    let bank0 = banks.get(&0).expect("Bank 0 should be present");
    // tiny_dungeon.png は 192x176 (12列 x 11行)
    assert_eq!(bank0.sheet_width, 192, "Auto-detected sheet width should be 192");
    assert_eq!(bank0.sheet_height, 176, "Auto-detected sheet height should be 176");
}



#[test]
fn test_screenshot_png_encoding_and_flip() {
    // 2x2 のテスト画像（上段: 赤, 緑 / 下段: 青, 白）
    // OpenGL 仮想画面は上下反転して格納されている想定なので
    // 生のバッファで先頭行（y=0）が青・白、次行（y=1）が赤・緑
    let mut raw_rgba = Vec::new();
    // y=0 (OpenGLの下段): 青 [0, 0, 255, 255], 白 [255, 255, 255, 255]
    raw_rgba.extend_from_slice(&[0, 0, 255, 255]);
    raw_rgba.extend_from_slice(&[255, 255, 255, 255]);
    // y=1 (OpenGLの上段): 赤 [255, 0, 0, 255], 緑 [0, 255, 0, 255]
    raw_rgba.extend_from_slice(&[255, 0, 0, 255]);
    raw_rgba.extend_from_slice(&[0, 255, 0, 255]);

    let (png_bytes, w, h) =
        encode_screenshot_png(&raw_rgba, 2, 2, 1).expect("PNG encode should succeed");
    assert!(!png_bytes.is_empty());
    assert_eq!(w, 2);
    assert_eq!(h, 2);

    // デコードして上下反転（正立）されているか検証
    let decoder = png::Decoder::new(&png_bytes[..]);
    let mut reader = decoder.read_info().expect("PNG read info should succeed");
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).expect("PNG decode should succeed");

    assert_eq!(info.width, 2);
    assert_eq!(info.height, 2);
    // 反転後: 1行目が 赤, 緑
    assert_eq!(&buf[0..4], &[255, 0, 0, 255], "Top-left should be red");
    assert_eq!(&buf[4..8], &[0, 255, 0, 255], "Top-right should be green");
    // 反転後: 2行目が 青, 白
    assert_eq!(&buf[8..12], &[0, 0, 255, 255], "Bottom-left should be blue");
    assert_eq!(&buf[12..16], &[255, 255, 255, 255], "Bottom-right should be white");

    // 2倍スケーリングのテスト
    let (scaled_png_bytes, sw, sh) =
        encode_screenshot_png(&raw_rgba, 2, 2, 2).expect("Scaled PNG encode should succeed");
    assert_eq!(sw, 4);
    assert_eq!(sh, 4);
    let s_decoder = png::Decoder::new(&scaled_png_bytes[..]);
    let mut s_reader = s_decoder.read_info().expect("PNG read info should succeed");
    let mut s_buf = vec![0u8; s_reader.output_buffer_size()];
    let s_info = s_reader.next_frame(&mut s_buf).expect("PNG decode should succeed");
    assert_eq!(s_info.width, 4);
    assert_eq!(s_info.height, 4);
    // 2倍なので (0,0) と (1,1) は赤、(2,0) と (3,1) は緑
    assert_eq!(&s_buf[0..4], &[255, 0, 0, 255]);
    assert_eq!(&s_buf[(1 * 4 + 1) * 4..(1 * 4 + 1) * 4 + 4], &[255, 0, 0, 255]);
    assert_eq!(&s_buf[(0 * 4 + 2) * 4..(0 * 4 + 2) * 4 + 4], &[0, 255, 0, 255]);
}

#[test]
fn test_parse_tail_palettes_and_sprite_binding() {
    let tail = r#"
# @PALETTE 0 はシステム予約のため無視され、パレット0は標準色のままとなる
@PALETTE 0
3: #008840
B: #58F878

@PALETTE 1
0: #000000
B: #78F878
8: #F83800

@SPRITE 0
...3...
...B...

@SPRITE 1 pal:1
...8...
...B...
"#;

    let (sprites, banks, palettes, _) = parse_tail_resources_full(tail, None);

    // パレットのパース検証
    // パレット0は @PALETTE 0 で上書きされず標準 PALETTE_RGBA を維持
    assert!(palettes.contains_key(&0));
    assert!(palettes.contains_key(&1));
    let pal0 = &palettes[&0];
    assert_eq!(*pal0, PALETTE_RGBA);

    let pal1 = &palettes[&1];
    assert_eq!(pal1[8], [248, 56, 0, 255]);
    assert_eq!(pal1[11], [120, 248, 120, 255]);

    // スプライト0（パレット0）のレンダリング結果検証（標準 PALETTE_RGBA の色3）
    let sp0 = &sprites[&0];
    assert_eq!(sp0.palette_id, 0);
    // (3, 0) は色3
    let p0_off = (0 * sp0.width as usize + 3) * 4;
    assert_eq!(&sp0.rgba[p0_off..p0_off + 4], &PALETTE_RGBA[3]);

    // スプライト1（パレット1）のレンダリング結果検証
    let sp1 = &sprites[&1];
    assert_eq!(sp1.palette_id, 1);
    // (3, 0) は色8
    let p1_off = (0 * sp1.width as usize + 3) * 4;
    assert_eq!(&sp1.rgba[p1_off..p1_off + 4], &[248, 56, 0, 255]);

    // Bank 0 への書き込み同期検証
    let bank0 = &banks[&0];
    let bank_sp0_px = bank0.get_pixel(3, 0);
    assert_eq!(bank_sp0_px, Some(3));
    let bank_sp1_px = bank0.get_pixel(16 + 3, 0);
    assert_eq!(bank_sp1_px, Some(8));
}

#[test]
fn test_ruby_pal_bank_and_pal_rgb_apis() {
    let script = r##"
def update
  # パレットバンク切り替え
  pal_bank(1)

  # pal(c0, hex) での動的RGB変更
  pal(3, "#123456")

  # pal(c0, r, g, b) でのRGB変更
  pal(4, 100, 150, 200)

  # pal() でリセット
  pal()
end

def draw
  cls(0)
end

__END__
@PALETTE 1
0: #001122
3: #334455
"##;

    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(script, Some("test.rb")).expect("compile should succeed");
    let mut rt = GameRuntime::new(&tail, &mrb, true).expect("Runtime creation should succeed");

    // 初期状態ではパレット0
    assert_eq!(rt.draw_state.borrow().active_pal_bank, 0);

    // 1フレーム実行
    rt.call_update();

    // pal_bank(1) が実行されたことを確認
    assert_eq!(rt.draw_state.borrow().active_pal_bank, 1);
    // pal() リセット後も、選択中バンク1の定義値（色0 = #001122）に戻る
    let ds = *rt.draw_state.borrow();
    assert_eq!(ds.palette_rgba[0], [0, 17, 34, 255]);
}

#[test]
fn test_ruby_blt_palette_override() {
    let script = r##"
def update
end

def draw
  # パレット指定なしで blt
  blt(0, 0, 0, 0, 0, 16, 16)

  # パレット1（上書き）を指定して blt
  blt(16, 0, 0, 0, 0, 16, 16, 0, 1.0, 1)
end

__END__
@PALETTE 1
3: #FF1122

@SPRITE 0
...3...
"##;

    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(script, Some("test.rb")).expect("compile should succeed");
    let mut rt = GameRuntime::new(&tail, &mrb, true).expect("Runtime creation should succeed");

    // パレット1が登録されているか確認
    assert!(rt.palettes.borrow().contains_key(&1));
    assert_eq!(rt.palettes.borrow()[&1][3], [255, 17, 34, 255]);

    // draw 実行
    rt.call_draw();

    // blt にパレット引数を渡しても、グローバルの draw_state.palette_rgba は汚染されず PALETTE_RGBA のまま
    assert_eq!(rt.draw_state.borrow().palette_rgba, PALETTE_RGBA);
}

#[test]
fn test_palette_0_is_system_reserved_and_config_palette() {
    let script = r##"
config(
  palette: 1
)

def update
  # pal_bank(0) でシステムパレットに戻す
  pal_bank(0)
end

__END__
# 0番の上書きを試みるが無視される
@PALETTE 0
0: #FF0000
5: #00FF00

@PALETTE 1
0: #112233
"##;

    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(script, Some("test_sys_pal.rb")).expect("compile should succeed");
    let mut rt = GameRuntime::new(&tail, &mrb, true).expect("Runtime creation should succeed");

    // config(palette: 1) により初期パレットバンクは 1
    assert_eq!(rt.draw_state.borrow().active_pal_bank, 1);
    assert_eq!(rt.draw_state.borrow().palette_rgba[0], [17, 34, 51, 255]);

    // update 実行で pal_bank(0) が呼ばれる
    rt.call_update();

    // パレット0はシステムパレット PALETTE_RGBA であり、@PALETTE 0 で上書きされていないこと
    assert_eq!(rt.draw_state.borrow().active_pal_bank, 0);
    assert_eq!(rt.draw_state.borrow().palette_rgba, PALETTE_RGBA);
    assert_eq!(rt.draw_state.borrow().palette_rgba[0], PALETTE_RGBA[0]);
}

#[test]
fn test_sprite_variable_size_32x32() {
    let mut tail = String::from("@SPRITE 0 32x32\n");
    for y in 0..32 {
        let row = format!("{:X}", y % 16).repeat(32);
        tail.push_str(&row);
        tail.push('\n');
    }

    let (sprites, banks, _, _) = parse_tail_resources_full(&tail, None);
    let sp = sprites.get(&0).expect("Sprite 0 should exist");
    assert_eq!(sp.width, 32);
    assert_eq!(sp.height, 32);

    let bank0 = banks.get(&0).expect("Bank 0 should exist");
    // (0, 0) は行0（色0）
    assert_eq!(bank0.get_pixel(0, 0), Some(0));
    // (31, 0) は行0（色0）
    assert_eq!(bank0.get_pixel(31, 0), Some(0));
    // (0, 15) は行15（色15）
    assert_eq!(bank0.get_pixel(0, 15), Some(15));
    // (31, 31) は行31 (31 % 16 = 15)
    assert_eq!(bank0.get_pixel(31, 31), Some(15));

    // Ruby スクリプトで spr(0, 10, 20) を呼び出しても正常に描画できる
    let script = format!(r##"
def update; end
def draw
  spr(0, 10, 20)
  # 明示指定でも描画できる
  spr(0, 50, 20, 2, 2)
end

__END__
{}
"##, tail);

    let (parsed_tail, mrb) = cli::compile_ruby_script_str_with_filename(&script, Some("test_32.rb")).unwrap();
    let mut rt = GameRuntime::new(&parsed_tail, &mrb, true).unwrap();
    rt.call_draw();
}

#[test]
fn test_sprite_variable_size_16x32_and_auto_detection() {
    // 16x32 の明示指定
    let mut tail = String::from("@SPRITE 4 16x32\n");
    for _ in 0..32 {
        tail.push_str("7777777777777777\n");
    }

    // 24x24 の自動サイズ判定（ヘッダにサイズ指定なし）
    tail.push_str("@SPRITE 8\n");
    for _ in 0..24 {
        tail.push_str("........................\n");
    }

    let (sprites, banks, _, _) = parse_tail_resources_full(&tail, None);

    let sp4 = sprites.get(&4).expect("Sprite 4 should exist");
    assert_eq!(sp4.width, 16);
    assert_eq!(sp4.height, 32);

    let sp8 = sprites.get(&8).expect("Sprite 8 should exist");
    assert_eq!(sp8.width, 24);
    assert_eq!(sp8.height, 24);

    let bank0 = banks.get(&0).expect("Bank 0 should exist");
    // スロット4の原点は ( (4 % 16)*16, (4 / 16)*16 ) = (64, 0)
    assert_eq!(bank0.get_pixel(64, 0), Some(7));
    assert_eq!(bank0.get_pixel(64, 31), Some(7));
}

#[test]
fn test_sprite_overlap_behavior() {
    // ID 0 に 32x32 を配置し、ID 1 (16x16) を重ねて定義
    let mut tail = String::from("@SPRITE 0 32x32\n");
    for _ in 0..32 {
        tail.push_str(&"1".repeat(32));
        tail.push('\n');
    }
    tail.push_str("@SPRITE 1 16x16\n");
    for _ in 0..16 {
        tail.push_str(&"2".repeat(16));
        tail.push('\n');
    }

    let (sprites, banks, _, _) = parse_tail_resources_full(&tail, None);
    let bank0 = banks.get(&0).unwrap();

    // スロット1の原点 (16, 0) は ID 1 (色2) で上書きされている
    assert_eq!(bank0.get_pixel(16, 0), Some(2));
    // スロット0の原点 (0, 0) は ID 0 のまま (色1)
    assert_eq!(bank0.get_pixel(0, 0), Some(1));
    // スロット16の原点 (0, 16) は ID 0 の下半分 (色1)
    assert_eq!(bank0.get_pixel(0, 16), Some(1));

    // sprites マップには両方が正しく格納されている
    assert_eq!(sprites[&0].width, 32);
    assert_eq!(sprites[&1].width, 16);
}

#[test]
fn test_platformer_example_script() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("examples/platformer.rb"))
            .expect("examples/platformer.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("examples/platformer.rb should initialize");

    // 120 フレーム実行してエラーなく動作することを検証
    for _ in 0..120 {
        runtime
            .call_update_result()
            .expect("platformer update should succeed");
        runtime
            .call_draw_result()
            .expect("platformer draw should succeed");
    }

    // spawn_stars (Math::PI, Math.cos, Math.sin) を直接呼び出して動作検証
    mrb_funcall(
        &mut runtime.vm,
        None,
        "spawn_stars",
        &[Rc::new(RObject::float(100.0)), Rc::new(RObject::float(100.0))],
    )
    .expect("spawn_stars should succeed with Math");
}

#[test]
fn test_sprite_editor_palette_switching() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("src/builtin/sprite_editor.rb"))
            .expect("src/builtin/sprite_editor.rb should compile");

    // examples/platformer.rb には @PALETTE 1, 2, 3, 4 が定義されている
    let mut runtime =
        GameRuntime::new_internal_editor(&tail_data, &mrb_bytes, true, &["examples/platformer.rb".to_string()])
            .expect("Sprite editor should initialize with platformer.rb");

    for _ in 0..10 {
        runtime.call_update_result().expect("call_update should succeed");
        runtime.call_draw_result().expect("call_draw should succeed");
    }

    // load_resource_palettes でパレットがランタイムに読み込まれていることを検証
    assert!(runtime.palettes.borrow().contains_key(&0));
    assert!(runtime.palettes.borrow().contains_key(&1));
    assert!(runtime.palettes.borrow().contains_key(&2));
    assert!(runtime.palettes.borrow().contains_key(&3));
    assert!(runtime.palettes.borrow().contains_key(&4));
}

#[test]
fn test_sprite_editor_run_button_launches_app() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("src/builtin/sprite_editor.rb"))
            .expect("src/builtin/sprite_editor.rb should compile");

    // 1. .rb ターゲット時
    let mut rt_rb = GameRuntime::new_internal_editor(
        &tail_data,
        &mrb_bytes,
        true,
        &["examples/platformer.rb".to_string()],
    )
    .expect("Sprite editor should initialize with platformer.rb");

    rt_rb.call_update_result().expect("call_update should succeed");
    rt_rb.call_draw_result().expect("call_draw should succeed");

    let resolved_rb = mrb_funcall(&mut rt_rb.vm, None, "resolve_run_target_path", &[])
        .expect("resolve_run_target_path should succeed");
    assert_eq!(
        String::try_from(resolved_rb.as_ref()).ok(),
        Some("examples/platformer.rb".to_string())
    );
    let launched_rb = mrb_funcall(&mut rt_rb.vm, None, "launch_target_app", &[])
        .expect("launch_target_app should succeed");
    assert_eq!(launched_rb.as_ref(), &RObject::boolean(true));

    // 2. .spr ターゲット時は対応する .rb を解決すること
    let mut rt_spr = GameRuntime::new_internal_editor(
        &tail_data,
        &mrb_bytes,
        true,
        &["examples/split_game.spr".to_string()],
    )
    .expect("Sprite editor should initialize with split_game.spr");

    let resolved_spr = mrb_funcall(&mut rt_spr.vm, None, "resolve_run_target_path", &[])
        .expect("resolve_run_target_path should succeed for .spr");
    assert_eq!(
        String::try_from(resolved_spr.as_ref()).ok(),
        Some("examples/split_game.rb".to_string())
    );
    let launched_spr = mrb_funcall(&mut rt_spr.vm, None, "launch_target_app", &[])
        .expect("launch_target_app should succeed for .spr");
    assert_eq!(launched_spr.as_ref(), &RObject::boolean(true));
}

#[test]
fn test_math_numeric_and_format_extensions() {
    let script = r#"
    # 1. Float#%
    f_mod1 = 12.5 % 5
    f_mod2 = (100.0 * 0.2) % 300
    raise "Float#% failed: #{f_mod1}" unless (f_mod1 - 2.5).abs < 0.001
    raise "Float#% failed: #{f_mod2}" unless (f_mod2 - 20.0).abs < 0.001

    # 2. Float#floor, ceil, round
    raise "Float#floor failed" unless 3.7.floor == 3
    raise "Float#ceil failed" unless 3.2.ceil == 4
    raise "Float#round failed" unless 3.5.round == 4

    # 3. Integer#% with Float
    raise "Integer#% with Float failed" unless (10 % 2.5).abs < 0.001

    # 4. Math::PI and Math trigonometric functions
    raise "Math::PI failed" unless (Math::PI - 3.14159265).abs < 0.001
    raise "Math.cos failed" unless (Math.cos(0.0) - 1.0).abs < 0.001
    raise "Math.sin failed" unless Math.sin(0.0).abs < 0.001
    raise "Math.sqrt failed" unless (Math.sqrt(16.0) - 4.0).abs < 0.001
    raise "top-level cos failed" unless (cos(0.0) - 1.0).abs < 0.001

    # 5. format / sprintf / String#%
    s1 = format("%06d", 500)
    raise "format %06d failed: #{s1}" unless s1 == "000500"

    s2 = format("*%02d", 7)
    raise "format *%02d failed: #{s2}" unless s2 == "*07"

    s3 = sprintf("SCORE: %d, NAME: %s", 100, "rabbit")
    raise "sprintf failed: #{s3}" unless s3 == "SCORE: 100, NAME: rabbit"

    s4 = "%04d" % 42
    raise "String#% failed: #{s4}" unless s4 == "0042"

    # 6. rand(Range), rand(Integer), rand()
    r1 = rand(15..35)
    raise "rand(15..35) out of range: #{r1}" unless r1 >= 15 && r1 <= 35
    r2 = rand(10)
    raise "rand(10) out of range: #{r2}" unless r2 >= 0 && r2 < 10

    $test_ok = true
    "#;
    let (t, m) = cli::compile_ruby_script_str_with_filename(script, Some("test_math.rb")).unwrap();
    let rt = GameRuntime::new(&t, &m, true).expect("Runtime init should succeed");
    let ok = rt.vm.globals.get("$test_ok").cloned();
    assert_eq!(ok.map(|o| o.as_ref().clone()), Some(RObject::boolean(true)));
}

#[test]
fn test_mget_nil_and_mset_mdel_api() {
    let script = r#"
    # 1. 未設定セルは nil を返す
    raise "Empty cell should return nil" unless mget(0, 0).nil?

    # 2. mset(x, y, 0) で 0番タイル配置
    mset(0, 0, 0)
    raise "Tile 0 should be 0" unless mget(0, 0) == 0

    # 3. mset(x, y, nil) で消去
    mset(0, 0, nil)
    raise "Erased cell should return nil" unless mget(0, 0).nil?

    # 4. mdel(x, y) で消去
    mset(1, 1, 5)
    raise "Tile 5 should be 5" unless mget(1, 1) == 5
    mdel(1, 1)
    raise "mdel cell should return nil" unless mget(1, 1).nil?

    # 5. mclear(x, y) で消去
    mset(2, 2, 7)
    mclear(2, 2)
    raise "mclear cell should return nil" unless mget(2, 2).nil?

    # 6. mset に -1 を渡すと ArgumentError
    begin
      mset(3, 3, -1)
      raise "mset with -1 should raise ArgumentError"
    rescue ArgumentError
      # Expected!
    end

    $test_ok = true
    "#;
    let (t, m) = cli::compile_ruby_script_str_with_filename(script, Some("test_map_nil.rb")).unwrap();
    let rt = GameRuntime::new(&t, &m, true).expect("Runtime init should succeed");
    let ok = rt.vm.globals.get("$test_ok").cloned();
    assert_eq!(ok.map(|o| o.as_ref().clone()), Some(RObject::boolean(true)));
}






#[test]
fn test_cli_parse_new_edit_examples_and_run_with_edit() {
    // 1. uk new <dir> (default)
    let act_new = cli::parse_cli_args(["uk", "new", "my_game"].map(String::from)).unwrap();
    assert_eq!(
        act_new,
        cli::CliAction::New(cli::NewProjectOptions {
            project_dir: std::path::PathBuf::from("my_game"),
            minimal: false,
            split: false,
            with_refs: false,
            template: "default".to_string(),
            prompt: None,
            model: None,
            api_key: None,
        })
    );

    // 2. uk new <dir> --minimal --split --with-refs -t minimal -p "rabbit game" -m gemini-2.5-pro --api-key testkey
    let act_new_opts = cli::parse_cli_args(
        [
            "uk",
            "new",
            "my_game",
            "--minimal",
            "--split",
            "--with-refs",
            "-t",
            "minimal",
            "-p",
            "rabbit game",
            "-m",
            "gemini-2.5-pro",
            "--api-key",
            "testkey",
        ]
        .map(String::from),
    )
    .unwrap();
    assert_eq!(
        act_new_opts,
        cli::CliAction::New(cli::NewProjectOptions {
            project_dir: std::path::PathBuf::from("my_game"),
            minimal: true,
            split: true,
            with_refs: true,
            template: "minimal".to_string(),
            prompt: Some("rabbit game".to_string()),
            model: Some("gemini-2.5-pro".to_string()),
            api_key: Some("testkey".to_string()),
        })
    );

    // 2.5 uk generate "<prompt>" -o stage2.rb
    let act_gen = cli::parse_cli_args(
        ["uk", "generate", "space shooter", "-o", "stage2.rb", "-m", "gpt-4o"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        act_gen,
        cli::CliAction::Generate {
            prompt: "space shooter".to_string(),
            output_path: Some(std::path::PathBuf::from("stage2.rb")),
            model: Some("gpt-4o".to_string()),
            api_key: None,
        }
    );

    // 2.6 uk generate "<prompt>" (without -o)
    let act_gen_auto = cli::parse_cli_args(
        ["uk", "generate", "space shooter"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        act_gen_auto,
        cli::CliAction::Generate {
            prompt: "space shooter".to_string(),
            output_path: None,
            model: None,
            api_key: None,
        }
    );

    // 3. uk init (defaults to ".")
    let act_init = cli::parse_cli_args(["uk", "init"].map(String::from)).unwrap();
    assert_eq!(
        act_init,
        cli::CliAction::New(cli::NewProjectOptions {
            project_dir: std::path::PathBuf::from("."),
            minimal: false,
            split: false,
            with_refs: false,
            template: "default".to_string(),
            prompt: None,
            model: None,
            api_key: None,
        })
    );

    // 4. uk examples [dest]
    let act_ex_default = cli::parse_cli_args(["uk", "examples"].map(String::from)).unwrap();
    assert_eq!(
        act_ex_default,
        cli::CliAction::Examples {
            dest_dir: std::path::PathBuf::from("examples"),
        }
    );
    let act_ex_custom = cli::parse_cli_args(["uk", "examples", "refs/samples"].map(String::from)).unwrap();
    assert_eq!(
        act_ex_custom,
        cli::CliAction::Examples {
            dest_dir: std::path::PathBuf::from("refs/samples"),
        }
    );

    // 5. uk edit [spr] [target.rb] (tilemap/all removed in v1.0)
    let act_edit_default = cli::parse_cli_args(["uk", "edit"].map(String::from)).unwrap();
    assert_eq!(
        act_edit_default,
        cli::CliAction::Edit {
            target_path: std::path::PathBuf::from("game.rb"),
        }
    );
    let act_edit_spr = cli::parse_cli_args(["uk", "edit", "spr", "stage1.rb"].map(String::from)).unwrap();
    assert_eq!(
        act_edit_spr,
        cli::CliAction::Edit {
            target_path: std::path::PathBuf::from("stage1.rb"),
        }
    );
    let err_edit_map = cli::parse_cli_args(["uk", "edit", "map", "stage1.rb"].map(String::from)).unwrap_err();
    assert!(err_edit_map.contains("uk preview map"), "Unexpected error: {}", err_edit_map);
    let err_edit_all = cli::parse_cli_args(["uk", "edit", "--all", "stage1.rb"].map(String::from)).unwrap_err();
    assert!(err_edit_all.contains("uk preview map"), "Unexpected error: {}", err_edit_all);

    // 6. uk run-with-edit & uk run --edit are removed in v1.0
    assert!(cli::parse_cli_args(["uk", "run-with-edit", "my_app.rb"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "run_with_edit", "my_app.rb"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "run", "my_app.rb", "--edit"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "run", "my_app.rb", "-e"].map(String::from)).is_err());

    // 7. uk update-docs & uk update_docs
    let act_ud_default = cli::parse_cli_args(["uk", "update-docs"].map(String::from)).unwrap();
    assert_eq!(
        act_ud_default,
        cli::CliAction::UpdateDocs {
            dir: std::path::PathBuf::from("."),
        }
    );
    let act_ud_target = cli::parse_cli_args(["uk", "update-docs", "my_sketchbook"].map(String::from)).unwrap();
    assert_eq!(
        act_ud_target,
        cli::CliAction::UpdateDocs {
            dir: std::path::PathBuf::from("my_sketchbook"),
        }
    );
    let act_ud_snake = cli::parse_cli_args(["uk", "update_docs", "my_sketchbook"].map(String::from)).unwrap();
    assert_eq!(
        act_ud_snake,
        cli::CliAction::UpdateDocs {
            dir: std::path::PathBuf::from("my_sketchbook"),
        }
    );

    // 8. uk viewer / uk view は廃止されエラーになること、代わりに uk preview <kind> がライブモードになること
    assert!(cli::parse_cli_args(["uk", "viewer"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "view", "game.rb"].map(String::from)).is_err());
    let live_spr = cli::parse_cli_args(["uk", "preview", "spr"].map(String::from)).unwrap();
    assert!(live_spr.is_live_preview());
}

#[test]
fn test_cmd_new_and_examples_archive_workflow() {
    let base_temp = std::env::temp_dir().join("uk_test_new_project_workflow");
    let _ = std::fs::remove_dir_all(&base_temp);
    std::fs::create_dir_all(&base_temp).unwrap();

    // 1. Default `uk new app_default` (AI docs ON, single-file starter template)
    let dir_default = base_temp.join("app_default");
    let opts_default = cli::NewProjectOptions {
        project_dir: dir_default.clone(),
        minimal: false,
        split: false,
        with_refs: false,
        template: "default".to_string(),
        prompt: None,
        model: None,
        api_key: None,
    };
    cli::cmd_new(&opts_default).expect("cmd_new default should succeed");

    assert!(dir_default.join(".gitignore").exists());
    assert!(dir_default.join("game.rb").exists());
    assert!(dir_default.join("AGENTS.md").exists());
    assert!(dir_default.join("docs/api.md").exists());
    assert!(dir_default.join("docs/mrubyedge_api.md").exists());
    assert!(dir_default.join(".agents/skills/usakame-sprite/SKILL.md").exists());
    assert!(dir_default.join(".agents/skills/usakame-sprite-fast/SKILL.md").exists());

    // Compile and run generated game.rb for 30 frames
    let (_, tail_def, mrb_def) =
        cli::compile_ruby_script_file(&dir_default.join("game.rb")).expect("Generated game.rb should compile");
    let mut rt_def = GameRuntime::new(&tail_def, &mrb_def, true).expect("Generated game.rb should init");
    for _ in 0..30 {
        rt_def.call_update_result().expect("Generated update should succeed");
        rt_def.call_draw_result().expect("Generated draw should succeed");
    }

    // Re-running cmd_new on existing directory with game.rb should error safely
    assert!(cli::cmd_new(&opts_default).is_err());

    // 2. `--minimal` mode (no AGENTS.md or docs/)
    let dir_min = base_temp.join("app_minimal");
    let opts_min = cli::NewProjectOptions {
        project_dir: dir_min.clone(),
        minimal: true,
        split: false,
        with_refs: false,
        template: "minimal".to_string(),
        prompt: None,
        model: None,
        api_key: None,
    };
    cli::cmd_new(&opts_min).expect("cmd_new --minimal should succeed");
    assert!(dir_min.join(".gitignore").exists());
    assert!(dir_min.join("game.rb").exists());
    assert!(!dir_min.join("AGENTS.md").exists());
    assert!(!dir_min.join("docs").exists());
    assert!(!dir_min.join(".agents").exists());

    let (_, tail_min, mrb_min) =
        cli::compile_ruby_script_file(&dir_min.join("game.rb")).expect("Minimal game.rb should compile");
    let mut rt_min = GameRuntime::new(&tail_min, &mrb_min, true).expect("Minimal game.rb should init");
    for _ in 0..10 {
        rt_min.call_update_result().unwrap();
        rt_min.call_draw_result().unwrap();
    }

    // 3. `--split --with-refs` mode
    let dir_split = base_temp.join("app_split");
    let opts_split = cli::NewProjectOptions {
        project_dir: dir_split.clone(),
        minimal: false,
        split: true,
        with_refs: true,
        template: "default".to_string(),
        prompt: None,
        model: None,
        api_key: None,
    };
    cli::cmd_new(&opts_split).expect("cmd_new --split --with-refs should succeed");
    assert!(dir_split.join("game.rb").exists());
    assert!(dir_split.join("game.spr").exists());
    assert!(dir_split.join("game.map").exists());
    assert!(dir_split.join("game.sfx").exists());
    // examples/PROJECT_EXAMPLES に記載されたファイルのみが同梱・展開されることを検証
    let mut expected_examples: Vec<String> =
        cli::parse_project_examples_manifest(cli::EMBEDDED_PROJECT_EXAMPLES_MANIFEST)
            .into_iter()
            .map(String::from)
            .collect();
    expected_examples.sort();
    expected_examples.dedup();
    let mut actual_examples: Vec<String> = std::fs::read_dir(dir_split.join("refs/examples"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    actual_examples.sort();
    assert_eq!(actual_examples, expected_examples);

    let (_, tail_split, mrb_split) =
        cli::compile_ruby_script_file(&dir_split.join("game.rb")).expect("Split game.rb should compile");
    assert!(tail_split.contains("@SPRITE 0"));
    assert!(tail_split.contains("@MAP 0 0"));
    assert!(tail_split.contains("@SFX 0"));
    let mut rt_split = GameRuntime::new(&tail_split, &mrb_split, true).expect("Split game.rb should init");
    for _ in 0..10 {
        rt_split.call_update_result().unwrap();
        rt_split.call_draw_result().unwrap();
    }

    // 4. Verify `spawn_app` Ruby API works in internal editor headless mode
    let spawn_script = r#"
    $spawn_app_ok = spawn_app("game.rb")
    "#;
    let (t_sp, m_sp) = cli::compile_ruby_script_str_with_filename(spawn_script, Some("test_spawn.rb")).unwrap();
    let rt_sp = GameRuntime::new_internal_editor(&t_sp, &m_sp, true, &[]).unwrap();
    assert_eq!(
        rt_sp.vm.globals.get("$spawn_app_ok").map(|o| o.as_ref().clone()),
        Some(RObject::boolean(true))
    );

    let _ = std::fs::remove_dir_all(&base_temp);
}

#[test]
fn test_cmd_update_docs_workflow() {
    let base_temp = std::env::temp_dir().join("uk_test_update_docs_workflow");
    let _ = std::fs::remove_dir_all(&base_temp);
    std::fs::create_dir_all(&base_temp).unwrap();

    let project_dir = base_temp.join("my_existing_sketchbook");
    std::fs::create_dir_all(&project_dir).unwrap();

    // 既存のゲームスクリプトが存在する場合
    let existing_game_rb = "# Custom Game\ndef update; end\ndef draw; end\n";
    let game_rb_path = project_dir.join("game.rb");
    std::fs::write(&game_rb_path, existing_game_rb).unwrap();

    // cmd_update_docs を実行
    let updated_files = cli::cmd_update_docs(&project_dir).expect("cmd_update_docs should succeed");

    // game.rb はそのまま維持されていること
    assert_eq!(
        std::fs::read_to_string(&game_rb_path).unwrap(),
        existing_game_rb
    );

    // AGENTS.md, docs/api.md, docs/mrubyedge_api.md, および許可された .agents/skills/ が生成されていること
    let agents_path = project_dir.join("AGENTS.md");
    let api_path = project_dir.join("docs").join("api.md");
    let mruby_path = project_dir.join("docs").join("mrubyedge_api.md");
    let sprite_skill_path = project_dir
        .join(".agents")
        .join("skills")
        .join("usakame-sprite")
        .join("SKILL.md");
    let sprite_fast_skill_path = project_dir
        .join(".agents")
        .join("skills")
        .join("usakame-sprite-fast")
        .join("SKILL.md");

    assert!(agents_path.exists());
    assert!(api_path.exists());
    assert!(mruby_path.exists());
    assert!(sprite_skill_path.exists());
    assert!(sprite_fast_skill_path.exists());

    // .agents/skills/PROJECT_SKILLS に記載されたスキルのみがコピーされることを検証
    let skill_names = cli::parse_project_skills_manifest(cli::EMBEDDED_PROJECT_SKILLS_MANIFEST);
    assert_eq!(
        skill_names,
        vec!["usakame-sprite", "usakame-sprite-fast", "usakame-gamedev"]
    );
    let skill_dirs: Vec<_> = std::fs::read_dir(project_dir.join(".agents").join("skills"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(skill_dirs.len(), 3);

    let agents_text = std::fs::read_to_string(&agents_path).unwrap();
    assert!(agents_text.contains("MY_EXISTING_SKETCHBOOK"));
    assert!(agents_text.contains("docs/mrubyedge_api.md"));
    assert!(agents_text.contains("docs/api.md"));
    assert!(agents_text.contains(".agents/skills/usakame-sprite/SKILL.md"));
    assert!(agents_text.contains(".agents/skills/usakame-gamedev/SKILL.md"));

    assert_eq!(updated_files.len(), 10);

    // 再度実行してもエラーにならず上書き更新できること
    let updated_files2 = cli::cmd_update_docs(&project_dir).expect("second cmd_update_docs should succeed");
    assert_eq!(updated_files2.len(), 10);
    assert_eq!(
        std::fs::read_to_string(&game_rb_path).unwrap(),
        existing_game_rb
    );

    let _ = std::fs::remove_dir_all(&base_temp);
}

#[test]
fn test_llm_json_parser_and_request_response_builders() {
    // 1. JSON string escaping and parsing (including surrogate pair for emoji 🐰 = \uD83D\uDC30)
    let raw_str = "Hello \"Usakame\"\nLine2\t🐰";
    let json_lit = llm::to_json_string_literal(raw_str);
    let parsed_str = llm::parse_json(&json_lit).unwrap();
    assert_eq!(parsed_str.as_str(), Some(raw_str));

    let surrogate_json = r#"{"emoji": "\uD83D\uDC30", "ok": true, "count": 42}"#;
    let parsed_obj = llm::parse_json(surrogate_json).unwrap();
    assert_eq!(parsed_obj.get("emoji").and_then(|v| v.as_str()), Some("🐰"));
    assert_eq!(parsed_obj.get("ok"), Some(&llm::JsonValue::Bool(true)));

    // 2. Gemini request & response
    let gemini_prov = llm::LlmProvider::Gemini {
        api_key: "k1".to_string(),
        model: "gemini-2.5-flash".to_string(),
    };
    let req_g = llm::build_api_request_json(
        &gemini_prov,
        "SYS_PROMPT",
        &[("user".to_string(), "Make a game".to_string())],
    );
    let parsed_req_g = llm::parse_json(&req_g).unwrap();
    assert_eq!(
        parsed_req_g
            .get("system_instruction")
            .and_then(|s| s.get("parts"))
            .and_then(|p| p.index(0))
            .and_then(|p0| p0.get("text"))
            .and_then(|t| t.as_str()),
        Some("SYS_PROMPT")
    );

    let mock_gemini_resp = r#"{
        "candidates": [
            {
                "content": {
                    "parts": [
                        { "text": "```ruby\ndef update; end\ndef draw; cls(1); end\n```" }
                    ]
                }
            }
        ]
    }"#;
    let extracted_g = llm::parse_api_response_json(&gemini_prov, mock_gemini_resp).unwrap();
    let code_g = llm::extract_ruby_code_from_response(&extracted_g);
    assert_eq!(code_g, "def update; end\ndef draw; cls(1); end\n");

    // 3. OpenAI & Anthropic response parsing
    let oa_prov = llm::LlmProvider::OpenAi {
        api_key: "k2".to_string(),
        model: "gpt-4o".to_string(),
    };
    let mock_oa_resp = r#"{"choices":[{"message":{"content":"```ruby\ncls(0)\n```"}}]}"#;
    let extracted_oa = llm::parse_api_response_json(&oa_prov, mock_oa_resp).unwrap();
    assert_eq!(llm::extract_ruby_code_from_response(&extracted_oa), "cls(0)\n");

    let anth_prov = llm::LlmProvider::Anthropic {
        api_key: "k3".to_string(),
        model: "claude-sonnet-4-20250514".to_string(),
    };
    let mock_anth_resp = r#"{"content":[{"type":"text","text":"```ruby\ncls(2)\n```"}]}"#;
    let extracted_anth = llm::parse_api_response_json(&anth_prov, mock_anth_resp).unwrap();
    assert_eq!(llm::extract_ruby_code_from_response(&extracted_anth), "cls(2)\n");
}

#[test]
fn test_llm_self_healing_compile_and_headless_runtime_verification() {
    let mut call_count = 0;

    let (verified_code, attempts) = llm::generate_verified_game_rb_with_backend(
        "A rabbit dodging falling meteors",
        "METEOR RABBIT",
        |conversation| {
            call_count += 1;
            match call_count {
                1 => {
                    // Attempt 1: Syntax error (missing `end`)
                    Ok("```ruby\ndef update\n  $x = 10\n```".to_string())
                }
                2 => {
                    // Attempt 2: Compiles, but calls a nonexistent method inside `update`!
                    // Verify that Attempt 1's syntax error was fed back in the conversation
                    let last_msg = &conversation.last().unwrap().1;
                    assert!(
                        last_msg.contains("syntax error"),
                        "Attempt 2 should receive syntax error feedback, got: {}",
                        last_msg
                    );
                    Ok(r#"```ruby
$items = [10, 20, 30]
def update
  $picked = $items.nonexistent_method_xyz
end
def draw
  cls(0)
end
```"#
                    .to_string())
                }
                _ => {
                    // Attempt 3: Receives `NoMethodError` feedback from headless 60-frame verification and fixes it!
                    let last_msg = &conversation.last().unwrap().1;
                    assert!(
                        last_msg.contains("NoMethodError") && last_msg.contains("nonexistent_method_xyz"),
                        "Attempt 3 should receive NoMethodError feedback for .nonexistent_method_xyz, got: {}",
                        last_msg
                    );
                    Ok(r#"```ruby
$items = [10, 20, 30]
$frame = 0
def update
  $frame += 1
  $picked = $items[rand($items.size)]
end
def draw
  cls(1)
  spr(0, 100, 100)
  print_text("METEOR RABBIT", 10, 10, 7)
end
__END__
@SPRITE 0
7777777777777777
@SFX 0
square c5 e5 g5
```"#
                    .to_string())
                }
            }
        },
    )
    .expect("Self-healing loop should succeed on attempt 3");

    assert_eq!(attempts, 3);
    assert_eq!(call_count, 3);
    assert!(verified_code.contains("$items[rand($items.size)]"));
    assert!(verified_code.contains("@SPRITE 0"));
}

#[test]
fn test_cmd_new_with_prompt_and_genre_templates() {
    let base_temp = std::env::temp_dir().join("uk_test_phase2_prompt_and_templates");
    let _ = std::fs::remove_dir_all(&base_temp);
    std::fs::create_dir_all(&base_temp).unwrap();

    // 1. `uk new moon_rabbit --prompt "..." --split` using mock generator
    let dir_prompt = base_temp.join("moon_rabbit");
    let opts_prompt = cli::NewProjectOptions {
        project_dir: dir_prompt.clone(),
        minimal: false,
        split: true,
        with_refs: false,
        template: "default".to_string(),
        prompt: Some("Moon rabbit pounding mochi".to_string()),
        model: None,
        api_key: None,
    };

    cli::cmd_new_with_generator(&opts_prompt, |_prompt, title| {
        let mock_rb = format!(
            r#"# {}
def update
end
def draw
  cls(1)
  map(0, 0, 0, 0, 4, 4)
  spr(0, 64, 64)
end
__END__
@SPRITE 0
7777777777777777
@MAP 0 0
0000
@SFX 0
square c4 e4 g4
"#,
            title
        );
        Ok((mock_rb, 1))
    })
    .expect("cmd_new with --prompt and --split should succeed");

    assert!(dir_prompt.join("game.rb").exists());
    assert!(dir_prompt.join("game.spr").exists());
    assert!(dir_prompt.join("game.map").exists());
    assert!(dir_prompt.join("game.sfx").exists());
    assert!(dir_prompt.join("AGENTS.md").exists());

    // Verify unpacked game.rb + .spr + .map + .sfx compiles and runs
    let (_, tail_p, mrb_p) = cli::compile_ruby_script_file(&dir_prompt.join("game.rb")).unwrap();
    assert!(tail_p.contains("@SPRITE 0"));
    assert!(tail_p.contains("@MAP 0 0"));
    assert!(tail_p.contains("@SFX 0"));
    let mut rt_p = GameRuntime::new(&tail_p, &mrb_p, true).unwrap();
    rt_p.call_update_result().unwrap();
    rt_p.call_draw_result().unwrap();

    // 2. `uk new my_demo -t demo` (extracts bundled example by stem)
    let dir_demo = base_temp.join("my_demo");
    let opts_demo = cli::NewProjectOptions {
        project_dir: dir_demo.clone(),
        minimal: true,
        split: false,
        with_refs: false,
        template: "demo".to_string(),
        prompt: None,
        model: None,
        api_key: None,
    };
    cli::cmd_new(&opts_demo).expect("cmd_new -t demo should succeed");
    assert!(dir_demo.join("game.rb").exists());
    let (_, tail_demo, mrb_demo) = cli::compile_ruby_script_file(&dir_demo.join("game.rb")).unwrap();
    let mut rt_demo = GameRuntime::new(&tail_demo, &mrb_demo, true).unwrap();
    rt_demo.call_update_result().unwrap();
    rt_demo.call_draw_result().unwrap();

    // 3. `uk new my_sound -t sound.rb` (extracts bundled example by filename)
    let dir_sound = base_temp.join("my_sound");
    let opts_sound = cli::NewProjectOptions {
        project_dir: dir_sound.clone(),
        minimal: true,
        split: false,
        with_refs: false,
        template: "sound.rb".to_string(),
        prompt: None,
        model: None,
        api_key: None,
    };
    cli::cmd_new(&opts_sound).expect("cmd_new -t sound.rb should succeed");
    assert!(dir_sound.join("game.rb").exists());
    let (_, tail_snd, mrb_snd) = cli::compile_ruby_script_file(&dir_sound.join("game.rb")).unwrap();
    let mut rt_snd = GameRuntime::new(&tail_snd, &mrb_snd, true).unwrap();
    rt_snd.call_update_result().unwrap();
    rt_snd.call_draw_result().unwrap();

    // 4. Legacy genre templates (e.g. `rpg`) are removed and should return an error
    let dir_rpg = base_temp.join("my_rpg");
    let opts_rpg = cli::NewProjectOptions {
        project_dir: dir_rpg,
        minimal: true,
        split: false,
        with_refs: false,
        template: "rpg".to_string(),
        prompt: None,
        model: None,
        api_key: None,
    };
    assert!(cli::cmd_new(&opts_rpg).is_err());

    let _ = std::fs::remove_dir_all(&base_temp);
}

#[test]
fn test_cmd_check_cli_parsing_and_headless_verification() {
    // 1. CLI parsing verification
    let act1 = cli::parse_cli_args(vec!["uk".to_string(), "check".to_string()]).unwrap();
    assert_eq!(
        act1,
        cli::CliAction::Check {
            script_path: std::path::PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: std::collections::BTreeMap::new(),
            frames: 60,
            gacha: false,
            strict: false,
            stats: false,
            no_draw: false,
            quiet: false,
            inputs_path: None,
            seed: None,
            seeds: None,
            jobs: None,
            trace_output: None,
            trace_vars: Vec::new(),
            stop_on_event: Vec::new(),
        }
    );

    let act2 = cli::parse_cli_args(vec![
        "uk".to_string(),
        "check".to_string(),
        "custom.rb".to_string(),
        "--frames".to_string(),
        "100".to_string(),
        "-g".to_string(),
    ])
    .unwrap();
    assert_eq!(
        act2,
        cli::CliAction::Check {
            script_path: std::path::PathBuf::from("custom.rb"),
            script_args: Vec::new(),
            named_args: std::collections::BTreeMap::new(),
            frames: 100,
            gacha: true,
            strict: false,
            stats: false,
            no_draw: false,
            quiet: false,
            inputs_path: None,
            seed: None,
            seeds: None,
            jobs: None,
            trace_output: None,
            trace_vars: Vec::new(),
            stop_on_event: Vec::new(),
        }
    );

    let act3 = cli::parse_cli_args(vec![
        "uk".to_string(),
        "check".to_string(),
        "--mash".to_string(),
    ])
    .unwrap();
    assert_eq!(
        act3,
        cli::CliAction::Check {
            script_path: std::path::PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: std::collections::BTreeMap::new(),
            frames: 60,
            gacha: true,
            strict: false,
            stats: false,
            no_draw: false,
            quiet: false,
            inputs_path: None,
            seed: None,
            seeds: None,
            jobs: None,
            trace_output: None,
            trace_vars: Vec::new(),
            stop_on_event: Vec::new(),
        }
    );

    // 2. Headless verification tests
    let temp_dir = std::env::temp_dir().join(format!("uk_check_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    // Valid script
    let valid_path = temp_dir.join("valid.rb");
    std::fs::write(
        &valid_path,
        r#"def update
  @x ||= 0
  @x += 1
end

def draw
  cls(0)
  rect(10, 10, 20, 20, 7)
end
"#,
    )
    .unwrap();
    assert!(verify_ruby_script_file_headless(&valid_path, 30, false).is_ok());

    // Non-existent script
    let missing_path = temp_dir.join("missing.rb");
    let missing_res = verify_ruby_script_file_headless(&missing_path, 30, false);
    assert!(missing_res.is_err());
    assert!(missing_res.unwrap_err().contains("not found"));

    // Syntax error script
    let syntax_err_path = temp_dir.join("syntax_err.rb");
    std::fs::write(&syntax_err_path, "def update\n  if true\nend").unwrap();
    let syntax_res = verify_ruby_script_file_headless(&syntax_err_path, 30, false);
    assert!(syntax_res.is_err());

    // Runtime error script (calling a nonexistent method)
    let runtime_err_path = temp_dir.join("runtime_err.rb");
    std::fs::write(
        &runtime_err_path,
        r#"def update
  arr = [1, 2, 3]
  arr.nonexistent_method_xyz
end
def draw
end
"#,
    )
    .unwrap();
    let runtime_res = verify_ruby_script_file_headless(&runtime_err_path, 30, false);
    assert!(runtime_res.is_err());
    let err_msg = runtime_res.unwrap_err();
    assert!(err_msg.contains("Runtime error at frame 1"));

    // 3. Gacha key mode test: script that only crashes when a button is pressed
    let gacha_test_path = temp_dir.join("gacha_test.rb");
    std::fs::write(
        &gacha_test_path,
        r#"def update
  if btn(:left) || btn(1)
    [1, 2].nonexistent_method_xyz
  end
end
def draw
end
"#,
    )
    .unwrap();
    // Without gacha, it succeeds because buttons are never pressed
    assert!(verify_ruby_script_file_headless(&gacha_test_path, 30, false).is_ok());
    // With gacha, it will hit the button press and catch the crash!
    let gacha_res = verify_ruby_script_file_headless(&gacha_test_path, 60, true);
    assert!(gacha_res.is_err());
    let gacha_err = gacha_res.unwrap_err();
    assert!(gacha_err.contains("inputs:"));
    assert!(gacha_err.contains("NoMethodError"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}






#[test]
fn test_sprite_auto_packing_and_animation_parsing() {
    let tail = r#"
@SPRITE 0
0123012301230123
0123012301230123
0123012301230123
0123012301230123
0123012301230123
0123012301230123
0123012301230123
0123012301230123
0123012301230123
0123012301230123
0123012301230123
0123012301230123
0123012301230123
0123012301230123
0123012301230123
0123012301230123

# 名前指定・絵文字
@SPRITE :wall 🧱

# 8x8 小型スプライト（自動検出）
@SPRITE :small
11111111
1......1
1......1
1......1
1......1
1......1
1......1
11111111

# 絵文字アニメーション（2フレーム）
@SPRITE :enemy 👾 💣

# テキストアニメーション（2フレーム・サイズ不揃いのパディング）
@SPRITE :anim
3333
3333
---
44444444
44444444
44444444

@MAP 0 0
# @MAP セクション内で1文字エイリアス宣言
W = :wall
E = :enemy
S = :small

W . W
E S

# 2つ目の @MAP セクション: E と S は引き継ぎ、W だけ :anim (スロット5) に上書き
@MAP 10 0
W = :anim
W E S
"#;

    let (sprites, _banks, _palettes, name_table) = parse_tail_resources_full(tail, None);

    // 1. スロット0は明示指定の 0
    assert!(sprites.contains_key(&0));

    // 2. 自動配置はスロット1から探索
    // :wall は絵文字 🧱 で 16x16 -> スロット1
    let wall_ids = name_table.get("wall").expect("name_table should have wall");
    assert_eq!(wall_ids, &[1]);

    // 3. :small は 8x8 (スロット2)
    let small_ids = name_table.get("small").expect("name_table should have small");
    assert_eq!(small_ids, &[2]);
    let sp_small = sprites.get(&2).expect("sprite 2 should exist");
    assert_eq!(sp_small.width, 8);
    assert_eq!(sp_small.height, 8);

    // 4. :enemy は絵文字2フレーム -> スロット3, 4
    let enemy_ids = name_table.get("enemy").expect("name_table should have enemy");
    assert_eq!(enemy_ids, &[3, 4]);

    // 5. :anim はテキスト2フレーム -> スロット5, 6
    let anim_ids = name_table.get("anim").expect("name_table should have anim");
    assert_eq!(anim_ids, &[5, 6]);
    let sp_anim0 = sprites.get(&5).expect("sprite 5 should exist");
    let sp_anim1 = sprites.get(&6).expect("sprite 6 should exist");
    // フレーム0は幅4x高さ2、フレーム1は幅8x高さ3 => 最大幅8x最大高さ3にパディング統一される
    assert_eq!(sp_anim0.width, 8);
    assert_eq!(sp_anim0.height, 3);
    assert_eq!(sp_anim1.width, 8);
    assert_eq!(sp_anim1.height, 3);

    // 6. @MAP のパース
    static EMPTY_ALIASES: std::sync::LazyLock<HashMap<char, i32>> = std::sync::LazyLock::new(HashMap::new);
    let (tilemap, map_aliases) = parse_tail_map_with_symbols(tail, &EMPTY_ALIASES, &name_table);
    // (0, 0) は最初のマップの 'W' -> スロット1
    assert_eq!(tilemap.get(0, 0), 1);
    // (1, 0) は '.' -> 空セル (-1)
    assert_eq!(tilemap.get(1, 0), -1);
    // (2, 0) は 'W' -> スロット1
    assert_eq!(tilemap.get(2, 0), 1);
    // (0, 1) は 'E' -> 0フレーム目 スロット3
    assert_eq!(tilemap.get(0, 1), 3);
    // (1, 1) は 'S' -> スロット2
    assert_eq!(tilemap.get(1, 1), 2);

    // 2つ目のマップ (offset_x = 10, y = 0)
    // (10, 0) は再定義された 'W' -> :anim のスロット5
    assert_eq!(tilemap.get(10, 0), 5);
    // (11, 0) は引き継がれた 'E' -> スロット3
    assert_eq!(tilemap.get(11, 0), 3);
    // (12, 0) は引き継がれた 'S' -> スロット2
    assert_eq!(tilemap.get(12, 0), 2);

    // 最終的な map_aliases でも 'W' がスロット5に更新されていること
    assert_eq!(map_aliases.get(&'W'), Some(&5));
    assert_eq!(map_aliases.get(&'E'), Some(&3));
    assert_eq!(map_aliases.get(&'S'), Some(&2));
}

#[test]
fn test_declarative_sprites_and_new_draw_apis_in_ruby() {
    let script = r##"
# 1. spr_id のテスト
id_wall = spr_id(:wall)
raise "wall id should be 1" unless id_wall == 1
raise "hero frame 0 should be 2" unless spr_id(:hero, 0) == 2
raise "hero frame 1 should be 3" unless spr_id(:hero, 1) == 3
# loop = true (デフォルト)
raise "hero loop frame 2 should be 2" unless spr_id(:hero, 2) == 2
# loop = false (クランプ)
raise "hero clamp frame 2 should be 3" unless spr_id(:hero, 2, false) == 3
# Float フレーム番号
raise "hero float frame 1.2 should be 3" unless spr_id(:hero, 1.2) == 3
# 数値そのものを渡した場合
raise "number passthrough" unless spr_id(99) == 99

# 2. spr の描画呼び出し（headless でも例外なく実行できること）
spr(:wall, 10, 20)
spr(:hero, 10, 20, true) # flip_x
spr(:hero, 10, 20, false, 1) # pal = 1
spr(id_wall, 10, 20, false, false, 45, 1.5) # 旧互換シグネチャ
spr("🧱", 10, 20)

# 3. spr_ext / spr_ex / spr_rot のテスト
spr_ext(:hero, 10, 20, 45, 1.5, 0.8) # Squash & Stretch
spr_ex(:wall, 0, 0)
spr_rot(:wall, 0, 0, 90)

# 4. spr_clip のテスト
spr_clip(:hero, 10, 20, 0, 0, 8, 8)

# 5. blt での Symbol 指定
blt(10, 20, :wall, 0, 0, 16, 16)

# 6. @MAP と mget / mset の連携
raise "mget(0, 0) should be wall id" unless mget(0, 0) == id_wall
raise "mget(1, 0) should be nil" unless mget(1, 0).nil?

# Symbol で mset
mset(5, 5, :wall)
raise "mset with symbol failed" unless mget(5, 5) == id_wall

# 1文字エイリアスで mset
mset(6, 6, "W")
raise "mset with alias 'W' failed" unless mget(6, 6) == id_wall

# 空白セル消去
mset(5, 5, nil)
raise "mset with nil should clear" unless mget(5, 5).nil?

$test_ok = true

__END__
@PALETTE 1
# 1番パレット差分定義
0: #000000
1: #ffffff

@SPRITE :wall 🧱
@SPRITE :hero 16x16 pal:1
0000000000000000
0111111111111110
0111111111111110
0111111111111110
0000000000000000
---
0000000000000000
0222222222222220
0222222222222220
0222222222222220
0000000000000000

@MAP
W = :wall
W . W
"##;

    let (t, m) = cli::compile_ruby_script_str_with_filename(script, Some("test_decl_sprites.rb")).unwrap();
    let rt = GameRuntime::new(&t, &m, true).expect("Runtime init should succeed");
    let ok = rt.vm.globals.get("$test_ok").cloned();
    assert_eq!(ok.map(|o| o.as_ref().clone()), Some(RObject::boolean(true)));
}

#[test]
fn test_declarative_sprites_example_script() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("examples/declarative_sprites.rb"))
            .expect("examples/declarative_sprites.rb should compile");
    let mut rt = GameRuntime::new(&tail_data, &mrb_bytes, true)
        .expect("examples/declarative_sprites.rb should initialize");
    // 1文字エイリアス行 ("WWWWWWWWWWWWWWWW") が y=1 の壁タイル (ID 1) として正しくパースされていること
    assert_eq!(rt.tilemap.borrow().get(0, 1), 1);
    assert_eq!(rt.tilemap.borrow().get(15, 1), 1);
    for _ in 0..60 {
        rt.call_update_result().expect("declarative_sprites update should succeed");
        rt.call_draw_result().expect("declarative_sprites draw should succeed");
    }
}

fn get_global_i64(vm: &VM, name: &str) -> Option<i64> {
    match &vm.globals.get(name)?.value {
        RValue::Integer(n) => Some(*n),
        _ => None,
    }
}

fn get_global_bool(vm: &VM, name: &str) -> Option<bool> {
    match &vm.globals.get(name)?.value {
        RValue::Bool(b) => Some(*b),
        _ => None,
    }
}

#[test]
fn test_btnp_edge_trigger_behavior() {
    let script = r#"
$down = []
$pressed = []
$default_pressed = []

def update
  $down << btn(1)
  $pressed << btnp(1)
  $default_pressed << btnp(:left)
end

def draw
end
"#;
    let (t, m) = cli::compile_ruby_script_str_with_filename(script, Some("test_btnp.rb")).unwrap();
    let mut rt = GameRuntime::new(&t, &m, true).expect("init should succeed");

    // Frame 1: Button 1 pressed
    rt.input_state.borrow_mut().set_frame_buttons(vec![ButtonId::B1]);
    rt.call_update_result().unwrap();

    // Frame 2: Button 1 held down
    rt.input_state.borrow_mut().set_frame_buttons(vec![ButtonId::B1]);
    rt.call_update_result().unwrap();

    // Frame 3: Button 1 released
    rt.input_state.borrow_mut().set_frame_buttons(vec![]);
    rt.call_update_result().unwrap();

    // Frame 4: Button 1 pressed again, plus Button Left pressed
    rt.input_state.borrow_mut().set_frame_buttons(vec![ButtonId::B1, ButtonId::Left]);
    rt.call_update_result().unwrap();

    let down_arr = match &rt.vm.globals.get("$down").unwrap().value {
        RValue::Array(a) => a.borrow().iter().map(|o| o.as_ref() == &RObject::boolean(true)).collect::<Vec<_>>(),
        _ => panic!("$down should be array"),
    };
    let pressed_arr = match &rt.vm.globals.get("$pressed").unwrap().value {
        RValue::Array(a) => a.borrow().iter().map(|o| o.as_ref() == &RObject::boolean(true)).collect::<Vec<_>>(),
        _ => panic!("$pressed should be array"),
    };
    let def_pressed_arr = match &rt.vm.globals.get("$default_pressed").unwrap().value {
        RValue::Array(a) => a.borrow().iter().map(|o| o.as_ref() == &RObject::boolean(true)).collect::<Vec<_>>(),
        _ => panic!("$default_pressed should be array"),
    };

    assert_eq!(down_arr, vec![true, true, false, true]);
    assert_eq!(pressed_arr, vec![true, false, false, true]);
    assert_eq!(def_pressed_arr, vec![false, false, false, true]);
}

#[test]
fn test_scene_single_class_and_duck_typing() {
    let script = r#"
class App
  def initialize
    @count = 0
  end

  def update
    @count += 1
    $count = @count
  end

  def draw
    cls(1)
  end
end

run App.new
"#;
    let (t, m) = cli::compile_ruby_script_str_with_filename(script, Some("test_scene_app.rb")).unwrap();
    let mut rt = GameRuntime::new(&t, &m, true).expect("init should succeed");

    assert!(rt.current_scene.is_none());
    assert!(rt.next_scene.borrow().is_some());

    rt.call_update_result().unwrap();
    assert!(rt.current_scene.is_some());
    assert_eq!(get_global_i64(&rt.vm, "$count"), Some(1));

    rt.call_update_result().unwrap();
    assert_eq!(get_global_i64(&rt.vm, "$count"), Some(2));

    rt.call_draw_result().unwrap();

    // Partial duck typing test: update-only and draw-only objects
    let partial_script = r#"
class UpdateOnly
  def update
    $updated = true
  end
end

class DrawOnly
  def draw
    $drawn = true
  end
end
"#;
    let (t2, m2) = cli::compile_ruby_script_str_with_filename(partial_script, Some("test_partial.rb")).unwrap();
    let mut rt2 = GameRuntime::new(&t2, &m2, true).unwrap();

    // 手動で UpdateOnly をセット
    let update_only_class = rt2.vm.consts.get("UpdateOnly").unwrap().clone();
    let u_obj = mrb_funcall(&mut rt2.vm, Some(update_only_class), "new", &[]).unwrap();
    *rt2.next_scene.borrow_mut() = Some(NextSceneRequest { scene: u_obj, reset_state: true });

    // update のみ定義されたオブジェクトでも draw でクラッシュしない
    rt2.call_update_result().unwrap();
    rt2.call_draw_result().unwrap();
    assert_eq!(get_global_bool(&rt2.vm, "$updated"), Some(true));

    // DrawOnly をセット
    let draw_only_class = rt2.vm.consts.get("DrawOnly").unwrap().clone();
    let d_obj = mrb_funcall(&mut rt2.vm, Some(draw_only_class), "new", &[]).unwrap();
    *rt2.next_scene.borrow_mut() = Some(NextSceneRequest { scene: d_obj, reset_state: true });

    // draw のみ定義されたオブジェクトでも update でクラッシュしない
    rt2.call_update_result().unwrap();
    rt2.call_draw_result().unwrap();
    assert_eq!(get_global_bool(&rt2.vm, "$drawn"), Some(true));
}

#[test]
fn test_scene_transitions_and_pause_screen_state_preservation() {
    let script = r#"
class PauseScene
  def initialize(prev_scene)
    @prev_scene = prev_scene
  end

  def update
    if btnp(1) # ボタン1で復帰
      run @prev_scene, reset_state: false
    end
  end

  def draw
    # ポーズ中は背景を描画した上にオーバーレイを描画可能
    @prev_scene.draw
    print_text("PAUSE", 100, 100, 7)
  end
end

class GameScene
  def initialize
    @x = 100
    @score = 50
  end

  def update
    @x += 1
    if btnp(1) # ボタン1でポーズ
      run PauseScene.new(self)
    end
    $game_x = @x
    $game_score = @score
  end

  def draw
    cls(3)
    print_text("GAME", @x, 50, 7)
  end
end

run GameScene.new
"#;
    let (t, m) = cli::compile_ruby_script_str_with_filename(script, Some("test_pause.rb")).unwrap();
    let mut rt = GameRuntime::new(&t, &m, true).expect("init should succeed");

    // 1フレーム目: GameScene 開始 (x=101)
    rt.input_state.borrow_mut().set_frame_buttons(vec![]);
    rt.call_update_result().unwrap();
    assert_eq!(get_global_i64(&rt.vm, "$game_x"), Some(101));

    // 2フレーム目: ボタン1 押下 -> PauseScene へ遷移予約
    rt.input_state.borrow_mut().set_frame_buttons(vec![ButtonId::B1]);
    rt.call_update_result().unwrap();
    assert_eq!(get_global_i64(&rt.vm, "$game_x"), Some(102));
    assert!(rt.next_scene.borrow().is_some());

    // 3フレーム目: ボタン1 押しっぱなし -> PauseScene に昇格するが btnp(1) は false なのでポーズ維持
    rt.input_state.borrow_mut().set_frame_buttons(vec![ButtonId::B1]);
    rt.call_update_result().unwrap();
    // ポーズ中なので GameScene の update は走らず $game_x は 102 のまま
    assert_eq!(get_global_i64(&rt.vm, "$game_x"), Some(102));

    // 4フレーム目: ボタン1 離す
    rt.input_state.borrow_mut().set_frame_buttons(vec![]);
    rt.call_update_result().unwrap();
    assert_eq!(get_global_i64(&rt.vm, "$game_x"), Some(102));

    // 5フレーム目: ボタン1 再押下 -> GameScene へ復帰予約
    rt.input_state.borrow_mut().set_frame_buttons(vec![ButtonId::B1]);
    rt.call_update_result().unwrap();

    // 6フレーム目: ボタンA 離して GameScene 復帰確認 (x が 103 に進む、score 50 も保持)
    rt.input_state.borrow_mut().set_frame_buttons(vec![]);
    rt.call_update_result().unwrap();
    assert_eq!(get_global_i64(&rt.vm, "$game_x"), Some(103));
    assert_eq!(get_global_i64(&rt.vm, "$game_score"), Some(50));
}

#[test]
fn test_scene_delayed_transition_and_reset_state() {
    let script = r#"
class SceneB
  def update
    $scene = :b
  end
  def draw
  end
end

class SceneA
  def update
    $scene = :a
    camera(20, 30)
    clip(5, 5, 50, 50)
    pal(1, 2)
    if $to_b_no_reset
      run SceneB.new, reset_state: false
    elsif $to_b_with_reset
      run SceneB.new # default reset_state: true
    end
  end
  def draw
  end
end

run SceneA.new
"#;
    let (t, m) = cli::compile_ruby_script_str_with_filename(script, Some("test_reset_state.rb")).unwrap();
    let mut rt = GameRuntime::new(&t, &m, true).expect("init should succeed");

    // Frame 1: SceneA enters
    rt.call_update_result().unwrap();
    assert_eq!(rt.draw_state.borrow().cam_x, 20.0);
    assert_eq!(rt.draw_state.borrow().cam_y, 30.0);
    assert!(rt.draw_state.borrow().clip.is_some());
    assert_eq!(rt.draw_state.borrow().pal_map[1], 2);

    // Frame 2: transition to SceneB with reset_state: false
    rt.vm.globals.insert("$to_b_no_reset".to_string(), Rc::new(RObject::boolean(true)));
    rt.call_update_result().unwrap();
    // 遅延遷移なのでこのフレーム終了時点では next_scene にあり、ステートはまだ保持されている
    assert!(rt.next_scene.borrow().is_some());

    // Frame 3: SceneB に昇格。reset_state: false なのでステートが引き継がれている
    rt.call_update_result().unwrap();
    let sym_name = match &rt.vm.globals.get("$scene").unwrap().value {
        RValue::Symbol(s) => s.name.to_string(),
        _ => String::new(),
    };
    assert_eq!(sym_name, "b");
    assert_eq!(rt.draw_state.borrow().cam_x, 20.0);
    assert_eq!(rt.draw_state.borrow().cam_y, 30.0);
    assert!(rt.draw_state.borrow().clip.is_some());
    assert_eq!(rt.draw_state.borrow().pal_map[1], 2);

    // 次に reset_state: true での遷移テスト
    let scene_b_class = rt.vm.consts.get("SceneB").unwrap().clone();
    let b_obj = mrb_funcall(&mut rt.vm, Some(scene_b_class), "new", &[]).unwrap();
    *rt.next_scene.borrow_mut() = Some(NextSceneRequest { scene: b_obj, reset_state: true });

    // フレーム昇格時に reset_scene_draw_state が呼ばれる
    rt.call_update_result().unwrap();
    assert_eq!(rt.draw_state.borrow().cam_x, 0.0);
    assert_eq!(rt.draw_state.borrow().cam_y, 0.0);
    assert!(rt.draw_state.borrow().clip.is_none());
    assert_eq!(rt.draw_state.borrow().pal_map[1], 1); // デフォルトに戻る
}

#[test]
fn test_scene_hot_reload_preserves_instance_variables_and_updates_methods() {
    let script_v1 = r#"
class PlayerScene
  def initialize
    @x = 10
  end

  def update
    @x += 1
    $x = @x
  end

  def draw
  end
end

run PlayerScene.new
"#;
    let (t1, m1) = cli::compile_ruby_script_str_with_filename(script_v1, Some("test_hr_scene.rb")).unwrap();
    let mut rt = GameRuntime::new(&t1, &m1, true).expect("init should succeed");

    // 3フレーム実行: @x は 10 -> 11 -> 12 -> 13
    rt.call_update_result().unwrap();
    rt.call_update_result().unwrap();
    rt.call_update_result().unwrap();
    assert_eq!(get_global_i64(&rt.vm, "$x"), Some(13));

    // v2: update のロジックを @x += 100 に変更、initialize の初期値は @x = 999 に変更
    let script_v2 = r#"
class PlayerScene
  def initialize
    @x = 999
  end

  def update
    @x += 100
    $x = @x
  end

  def draw
  end
end

run PlayerScene.new
"#;
    let (t2, m2) = cli::compile_ruby_script_str_with_filename(script_v2, Some("test_hr_scene.rb")).unwrap();
    rt.hot_reload(&t2, &m2).expect("hot reload should succeed");

    // ホットリロード後、既存の @x (13) が維持され、新しい update ロジック (+100) が反映される
    rt.call_update_result().unwrap();
    assert_eq!(get_global_i64(&rt.vm, "$x"), Some(113));

    // リスタート（restart）時は完全に先頭からやり直し (@x = 999 -> 1フレームで 1099)
    rt.restart(&t2, &m2).expect("restart should succeed");
    rt.call_update_result().unwrap();
    assert_eq!(get_global_i64(&rt.vm, "$x"), Some(1099));
}

#[test]
fn test_fallback_top_level_update_and_draw() {
    let script = r#"
$count = 0
def update
  $count += 1
end

def draw
  cls(2)
end
"#;
    let (t, m) = cli::compile_ruby_script_str_with_filename(script, Some("test_fallback.rb")).unwrap();
    let mut rt = GameRuntime::new(&t, &m, true).expect("init should succeed");

    // run が呼ばれなかった場合、current_scene も next_scene も None
    assert!(rt.current_scene.is_none());
    assert!(rt.next_scene.borrow().is_none());

    rt.call_update_result().unwrap();
    assert_eq!(get_global_i64(&rt.vm, "$count"), Some(1));
    rt.call_draw_result().unwrap();
}

#[test]
fn test_scene_manager_example_script() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("examples/scene_manager.rb"))
            .expect("examples/scene_manager.rb should compile");

    let mut runtime =
        GameRuntime::new(&tail_data, &mrb_bytes, true).expect("scene_manager example should initialize");

    for _ in 0..20 {
        runtime.call_update_result().expect("call_update should succeed");
        runtime.call_draw_result().expect("call_draw should succeed");
    }
}

#[test]
fn test_gif_recorder_ring_buffer_and_reset() {
    let mut rec = GifRecorder::new(4, 2, 3);
    assert!(rec.is_empty());

    // 4x2 = 8px * 4bytes = 32bytes
    // push_rgba_flipped は上下反転を正立化して格納する
    for step in 1u8..=5u8 {
        let mut frame = vec![0u8; 32];
        // 下段 (OpenGL 座標で上側になる行: y=1) に step の値を入れる
        for x in 0..4 {
            let p = (1 * 4 + x) * 4;
            frame[p] = step;
            frame[p + 3] = 255;
        }
        rec.push_rgba_flipped(&frame, 4, 2);
    }

    // max_frames = 3 のため最新の 3, 4, 5 が残っているはず
    assert_eq!(rec.len(), 3);
    assert_eq!(rec.frames[0][0], 3); // 正立化により y=1 が先頭行 (y=0) へ移動している
    assert_eq!(rec.frames[1][0], 4);
    assert_eq!(rec.frames[2][0], 5);

    // F8 相当の reset でバッファがクリアされ manual_recording が立つ
    rec.reset(4, 2);
    assert!(rec.is_empty());
    assert!(rec.manual_recording);
}

#[test]
fn test_encode_gif_frames_and_diff_optimization() {
    let w = 16usize;
    let h = 16usize;
    let mut base_frame = vec![0u8; w * h * 4];
    for px in base_frame.chunks_exact_mut(4) {
        px.copy_from_slice(&[29, 43, 83, 255]); // パレット1番風の紺色背景
    }

    // 10フレーム分用意し、中央の 2x2 ピクセルだけが移動するアニメーションを作る
    let mut anim_frames = Vec::new();
    for i in 0..10 {
        let mut f = base_frame.clone();
        let dot_x = 2 + (i % 5) * 2;
        let dot_y = 6;
        for dy in 0..2 {
            for dx in 0..2 {
                let p = ((dot_y + dy) * w + (dot_x + dx)) * 4;
                f[p..p + 4].copy_from_slice(&[255, 0, 77, 255]);
            }
        }
        anim_frames.push(f);
    }

    let (gif_bytes, out_w, out_h, count) =
        encode_gif_frames(&anim_frames, w, h, 2).expect("GIF encode should succeed");
    assert_eq!(out_w, 32);
    assert_eq!(out_h, 32);
    assert_eq!(count, 10);
    assert!(gif_bytes.starts_with(b"GIF89a"), "GIF header must be GIF89a");
    // GIF logical screen width / height (little endian at bytes 6..10)
    let hdr_w = u16::from_le_bytes([gif_bytes[6], gif_bytes[7]]);
    let hdr_h = u16::from_le_bytes([gif_bytes[8], gif_bytes[9]]);
    assert_eq!(hdr_w, 32);
    assert_eq!(hdr_h, 32);

    // 完全に静止した10フレームは1フレームに結合されるため、アニメーション版よりさらに小さくなる
    let static_frames = vec![base_frame.clone(); 10];
    let (static_gif, _, _, _) =
        encode_gif_frames(&static_frames, w, h, 2).expect("Static GIF encode should succeed");
    assert!(static_gif.starts_with(b"GIF89a"));
    assert!(
        static_gif.len() < gif_bytes.len(),
        "Static frames should be merged into a smaller GIF ({} vs {})",
        static_gif.len(),
        gif_bytes.len()
    );
}

#[test]
fn test_save_gif_from_recorder_custom_path() {
    let mut rec = GifRecorder::new(8, 8, 10);
    for i in 0..4u8 {
        let mut f = vec![0u8; 8 * 8 * 4];
        for px in f.chunks_exact_mut(4) {
            px.copy_from_slice(&[i * 40, 100, 200, 255]);
        }
        rec.push_rgba_upright(&f, 8, 8);
    }

    let tmp_path = std::env::temp_dir().join(format!(
        "usakame_test_gif_{}.gif",
        std::process::id()
    ));
    let (saved_path, out_w, out_h, num_frames, _secs) =
        save_gif_from_recorder(&mut rec, 2, Some(&tmp_path)).expect("save_gif_from_recorder should succeed");

    assert_eq!(out_w, 16);
    assert_eq!(out_h, 16);
    assert_eq!(num_frames, 4);
    let data = std::fs::read(&saved_path).expect("saved GIF file should exist");
    assert!(data.starts_with(b"GIF89a"));
    let _ = std::fs::remove_file(&tmp_path);
}

#[test]
fn test_cmd_generate_filename_from_prompt_and_non_overwriting() {
    // 1. extract_filename_from_ruby_code の抽出テスト（LLMによる命名提案）
    assert_eq!(
        cli::extract_filename_from_ruby_code("# filename: moon_rabbit.rb\nputs 'hello'"),
        Some("moon_rabbit".to_string())
    );
    assert_eq!(
        cli::extract_filename_from_ruby_code("# File: \"space_shooter.rb\"\ncls(0)"),
        Some("space_shooter".to_string())
    );
    assert_eq!(
        cli::extract_filename_from_ruby_code("// filename: `breakout`\nupdate"),
        Some("breakout".to_string())
    );
    assert_eq!(
        cli::extract_filename_from_ruby_code("# script: ninja_dash.rb\n"),
        Some("ninja_dash".to_string())
    );
    assert_eq!(
        cli::extract_filename_from_ruby_code("# Some random comment without filename\ncls(0)"),
        None
    );

    // 2. prompt_to_file_stem の変換テスト（フォールバック用）
    assert_eq!(cli::prompt_to_file_stem("space shooter"), "space_shooter");
    assert_eq!(cli::prompt_to_file_stem("Space Shooter!"), "space_shooter");
    assert_eq!(cli::prompt_to_file_stem("ブロック崩し"), "ブロック崩し");
    assert_eq!(
        cli::prompt_to_file_stem("インベーダー風 シューティング"),
        "インベーダー風_シューティング"
    );
    assert_eq!(cli::prompt_to_file_stem("rabbit-jump"), "rabbit_jump");
    assert_eq!(cli::prompt_to_file_stem(""), "game");
    assert_eq!(cli::prompt_to_file_stem("!@#$%^&*()"), "game");
    assert_eq!(cli::prompt_to_file_stem("   "), "game");

    // 3. resolve_unique_script_path の重複回避・連番テスト
    let temp_dir = std::env::temp_dir().join(format!("uk_test_generate_{}", std::process::id()));
    std::fs::create_dir_all(&temp_dir).expect("create temp_dir");

    let p1 = temp_dir.join("test_game.rb");
    assert_eq!(cli::resolve_unique_script_path(&p1), p1);

    // p1 を実際に作成すると次は _2 になる
    std::fs::write(&p1, "# original").expect("write p1");
    let p2 = cli::resolve_unique_script_path(&p1);
    assert_eq!(p2, temp_dir.join("test_game_2.rb"));

    // p2 も作成すると次は _3 になる
    std::fs::write(&p2, "# second").expect("write p2");
    let p3 = cli::resolve_unique_script_path(&p1);
    assert_eq!(p3, temp_dir.join("test_game_3.rb"));

    // 4. cmd_generate_with_generator を用いた結合動作テスト
    // (a) -o を指定しない場合: LLM の出力コード中の # filename: からファイル名が決定される
    let out_gen_llm = cli::cmd_generate_with_generator(
        "月面で餅つきをするゲーム",
        None, // -o 省略
        |_p, _title| {
            Ok((
                "# filename: moon_rabbit.rb\n# Usakame game\ncls(0)\n".to_string(),
                1,
            ))
        },
    );
    if let Ok(ref gen_path) = out_gen_llm {
        // カレントディレクトリに "moon_rabbit.rb" または既存回避名で生成されたことを確認
        let fname = gen_path.file_name().and_then(|s| s.to_str()).unwrap();
        assert!(
            fname.starts_with("moon_rabbit"),
            "Expected filename to start with moon_rabbit, got {}",
            fname
        );
        let _ = std::fs::remove_file(gen_path);
    }

    // (b) -o で明示的に指定した場合はそのパスに書き込まれる
    let explicit_path = temp_dir.join("custom_output.rb");
    let res = cli::cmd_generate_with_generator(
        "any prompt",
        Some(&explicit_path),
        |_p, title| {
            assert_eq!(title, "CUSTOM OUTPUT");
            Ok(("# custom content".to_string(), 1))
        },
    )
    .expect("cmd_generate_with_generator with -o should succeed");
    assert_eq!(res, explicit_path);
    assert_eq!(
        std::fs::read_to_string(&explicit_path).unwrap(),
        "# custom content"
    );

    // 元の p1 の内容が破壊されていないことを確認
    assert_eq!(
        std::fs::read_to_string(&p1).unwrap(),
        "# original"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}


#[test]
fn test_clipboard_set_and_get() {
    let script = r#"
        ok1 = set_clipboard("hello usakame")
        raise "set_clipboard failed" unless ok1
        t1 = get_clipboard()
        raise "clipboard text mismatch: #{t1}" unless t1 == "hello usakame"

        ok2 = clipboard_set("tweaker test")
        raise "clipboard_set failed" unless ok2
        t2 = clipboard_get()
        raise "clipboard_get text mismatch: #{t2}" unless t2 == "tweaker test"
    "#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new_internal_editor(&tail, &mrb, true, &[]).unwrap();
    rt.call_update();
}

#[test]
fn test_llm_sprite_edit_validation_and_retry() {
    let valid_8x8 = "```\n@SPRITE :test 8x8\n..8888..\n.888888.\n88aabb88\n88aabb88\n88888888\n.888888.\n..88..88\n..77..77\n```";
    let parsed = llm::extract_and_validate_sprite_grid(valid_8x8, 8, 8)
        .expect("Should parse valid 8x8 sprite grid");
    let lines: Vec<&str> = parsed.lines().collect();
    assert_eq!(lines.len(), 8);
    assert_eq!(lines[2], "88AABB88");

    // 1回目不正フォーマット -> 2回目で自己修復成功するバックエンドテスト
    let mut calls = 0usize;
    let edited = llm::edit_sprite_with_backend(
        8,
        8,
        ":test",
        "........\n........\n........\n........\n........\n........\n........\n........",
        "0:#000000 8:#FF0000",
        "draw a red box",
        |_conv| {
            calls += 1;
            if calls == 1 {
                Ok("invalid output".to_string())
            } else {
                Ok("88888888\n8......8\n8......8\n8......8\n8......8\n8......8\n8......8\n88888888".to_string())
            }
        },
    )
    .expect("Should succeed on retry");
    assert_eq!(calls, 2);
    assert_eq!(edited.lines().count(), 8);
}

#[test]
fn test_sprite_editor_ai_modal_and_non_destructive_apply() {
    let (_, tail_data, mrb_bytes) =
        cli::compile_ruby_script_file(std::path::Path::new("src/builtin/sprite_editor.rb"))
            .expect("src/builtin/sprite_editor.rb should compile");

    let target_file = "examples/platformer.rb";
    let orig_file_contents = std::fs::read_to_string(target_file).unwrap();

    let mut rt = GameRuntime::new_internal_editor(
        &tail_data,
        &mrb_bytes,
        true,
        &[target_file.to_string()],
    )
    .expect("Sprite editor should initialize");

    // モーダルを開いて draw / update がクラッシュしないことを確認
    mrb_funcall(&mut rt.vm, None, "open_ai_modal", &[]).expect("open_ai_modal should succeed");
    rt.call_update_result().expect("call_update with AI modal open should succeed");
    rt.call_draw_result().expect("call_draw with AI modal open should succeed");
    mrb_funcall(&mut rt.vm, None, "close_ai_modal", &[]).expect("close_ai_modal should succeed");

    // 現在選択中のスプライトサイズに合わせたグリッドを適用（ファイルには保存されない）
    let sp = mrb_funcall(&mut rt.vm, None, "current_sprite", &[]).unwrap();
    assert!(!sp.is_nil());
    let grid_obj = mrb_funcall(&mut rt.vm, None, "current_grid", &[]).unwrap();
    let grid_str_obj = mrb_funcall(&mut rt.vm, None, "grid_to_text", &[grid_obj]).unwrap();
    let grid_str = String::try_from(grid_str_obj.as_ref()).unwrap();
    let modified_grid = grid_str
        .lines()
        .enumerate()
        .map(|(idx, line)| {
            if idx == 0 && !line.is_empty() {
                format!("F{}", &line[1..])
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    let ok_obj = mrb_funcall(
        &mut rt.vm,
        None,
        "apply_ai_grid_to_current",
        &[Rc::new(RObject::string(modified_grid))],
    )
    .expect("apply_ai_grid_to_current should succeed");
    assert_eq!(ok_obj.as_ref(), &RObject::boolean(true));

    let dirty_obj = mrb_funcall(&mut rt.vm, None, "any_dirty?", &[]).unwrap();
    assert_eq!(dirty_obj.as_ref(), &RObject::boolean(true));

    // ファイル自体は書き換わっていないこと
    let after_file_contents = std::fs::read_to_string(target_file).unwrap();
    assert_eq!(orig_file_contents, after_file_contents);
}

#[test]
fn test_bg_presets_all_8_generate() {
    let procedural = ["training", "checker", "space", "cyber"];
    for name in procedural {
        let img = bg::generate_preset_bg(name).expect("procedural preset should generate");
        assert_eq!(img.width, 256, "preset {} width", name);
        assert_eq!(img.height, 256, "preset {} height", name);
        assert_eq!(img.rgba.len(), 256 * 256 * 4);
    }

    let jpegs = ["sky", "mountain", "forest", "cave", "city"];
    for name in jpegs {
        let img = bg::generate_preset_bg(name).expect("jpeg preset should decode");
        assert_eq!(img.width, 448, "preset {} width", name);
        assert_eq!(img.height, 256, "preset {} height", name);
        assert_eq!(img.rgba.len(), 448 * 256 * 4);
    }

    assert!(bg::generate_preset_bg("nonexistent_bg").is_none());
}

#[test]
fn test_bg_api_kwargs_and_camera_f32_headless() {
    let script = r##"
def update
  camera(12.5, -4.25)
end

def draw
  cls(0)
  bg(:sky, dim: 0.4, mirror_x: true, filter: :linear)
  bg(:space, scroll_y: -16, loop_y: true, mirror_y: false)
  bg(:training, { tint: "#88B8FF", alpha: 0.8 })
  bg(:cyber, 0, 0, scale: 1.0, fit: :screen)
end
"##;
    let (tail, mrb) =
        cli::compile_ruby_script_str_with_filename(script, Some("test_bg_kwargs.rb")).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).expect("init should succeed");
    rt.call_update_result().unwrap();
    assert!((rt.draw_state.borrow().cam_x - 12.5).abs() < 1e-5);
    assert!((rt.draw_state.borrow().cam_y - (-4.25)).abs() < 1e-5);

    rt.call_draw_result().unwrap();
    let bgs = rt.bgs.borrow();
    assert!(bgs.contains_key("sky"));
    assert!(bgs.contains_key("space"));
    assert!(bgs.contains_key("training"));
    assert!(bgs.contains_key("cyber"));
}

#[test]
fn test_bg_auto_fit_and_fit_modes() {
    let default_opts = BgDrawOptions {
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

    // 256x256 仮想解像度では自動スケーリングしない（後方互換）
    assert!((compute_bg_scale(256, 256, 256.0, 256.0, &default_opts) - 1.0).abs() < 1e-5);
    assert!((compute_bg_scale(448, 256, 256.0, 256.0, &default_opts) - 1.0).abs() < 1e-5);
    assert!((compute_bg_scale(64, 64, 256.0, 256.0, &default_opts) - 1.0).abs() < 1e-5);

    // 640x480 などの高解像度ではデフォルトで画面全体を覆う（cover）
    // 448x256 (:city 等): max(640/448, 480/256) = 1.875
    assert!((compute_bg_scale(448, 256, 640.0, 480.0, &default_opts) - 1.875).abs() < 1e-5);
    // 256x256 (:space, :cyber 等): max(640/256, 480/256) = 2.5
    assert!((compute_bg_scale(256, 256, 640.0, 480.0, &default_opts) - 2.5).abs() < 1e-5);

    // 横ループ併用時は高さ基準（480/256 = 1.875）
    let mut loop_x_opts = BgDrawOptions {
        loop_x: true,
        ..default_opts
    };
    assert!((compute_bg_scale(256, 256, 640.0, 480.0, &loop_x_opts) - 1.875).abs() < 1e-5);
    loop_x_opts.loop_x = false;
    loop_x_opts.mirror_x = true;
    assert!((compute_bg_scale(256, 256, 640.0, 480.0, &loop_x_opts) - 1.875).abs() < 1e-5);

    // scale 明示指定時は自動フィットを無効化し、指定値を尊重
    let scale_opts = BgDrawOptions {
        scale: 1.0,
        scale_specified: true,
        ..default_opts
    };
    assert!((compute_bg_scale(448, 256, 640.0, 480.0, &scale_opts) - 1.0).abs() < 1e-5);

    // fit: :none 明示指定時は scale の値を使用
    let none_opts = BgDrawOptions {
        scale: 1.5,
        fit_mode: BgFitMode::None,
        ..default_opts
    };
    assert!((compute_bg_scale(448, 256, 640.0, 480.0, &none_opts) - 1.5).abs() < 1e-5);

    // fit: :contain / :width / :height / :cover
    let contain_opts = BgDrawOptions {
        fit_mode: BgFitMode::Contain,
        ..default_opts
    };
    assert!((compute_bg_scale(448, 256, 640.0, 480.0, &contain_opts) - (640.0 / 448.0)).abs() < 1e-5);

    let width_opts = BgDrawOptions {
        fit_mode: BgFitMode::Width,
        ..default_opts
    };
    assert!((compute_bg_scale(448, 256, 640.0, 480.0, &width_opts) - (640.0 / 448.0)).abs() < 1e-5);

    let height_opts = BgDrawOptions {
        fit_mode: BgFitMode::Height,
        ..default_opts
    };
    assert!((compute_bg_scale(256, 256, 640.0, 480.0, &height_opts) - 1.875).abs() < 1e-5);

    let cover_opts = BgDrawOptions {
        fit_mode: BgFitMode::Cover,
        loop_x: true,
        ..default_opts
    };
    assert!((compute_bg_scale(256, 256, 640.0, 480.0, &cover_opts) - 2.5).abs() < 1e-5);
}

#[test]
fn test_bg_directive_file_and_bundle_inline() {
    let temp_dir = std::env::temp_dir().join("usakame_test_bg_inline");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    // 既存の 448x256 JPEG を一時ディレクトリにコピーして @BG 外部参照をテスト
    let jpg_bytes = include_bytes!("../assets/bg/sky.jpg");
    std::fs::write(temp_dir.join("custom_sky.jpg"), jpg_bytes).unwrap();

    let tail = "@BG :custom custom_sky.jpg\n";
    let bgs_direct = bg::parse_tail_bgs(tail, Some(&temp_dir));
    let img_direct = bgs_direct.get("custom").expect("should load @BG from file");
    assert_eq!(img_direct.width, 448);
    assert_eq!(img_direct.height, 256);

    // bundle::inline_bank_file_paths_in_tail で Base64 埋め込みに変換しても読み込めること
    let inlined = bundle::inline_bank_file_paths_in_tail(tail, &temp_dir);
    assert!(inlined.contains("@BG :custom"));
    assert!(!inlined.contains("custom_sky.jpg"));

    let bgs_inlined = bg::parse_tail_bgs(&inlined, None);
    let img_inlined = bgs_inlined
        .get("custom")
        .expect("should load @BG from inlined base64");
    assert_eq!(img_inlined.width, 448);
    assert_eq!(img_inlined.height, 256);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_float_sub_and_add_integer_literal() {
    let script = r#"
@hook_y = 120.5
@res_sub = @hook_y - 10
@res_add = @hook_y + 10
@res_neg = -10.5 - 3
@res_zero = 0.0 - 1

raise "sub failed" unless @res_sub == 110.5
raise "add failed" unless @res_add == 130.5
raise "neg failed" unless @res_neg == -13.5
raise "zero failed" unless @res_zero == -1.0

def update
  @hook_y = @hook_y - 1
  @res_sub = @hook_y - 10
  @res_add = @hook_y + 10
end

def draw
  cls(0)
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    for _ in 0..5 {
        rt.call_update_result().unwrap();
        rt.call_draw_result().unwrap();
    }
}

#[test]
fn test_alpha_argument_and_draw_state_color_alpha() {
    let state = DrawState::default();
    let base = state.map_color(7);
    assert!((base.a - 1.0).abs() < 1e-6);

    let half = state.map_color_with_alpha(7, 0.5);
    assert!((half.r - base.r).abs() < 1e-6);
    assert!((half.g - base.g).abs() < 1e-6);
    assert!((half.b - base.b).abs() < 1e-6);
    assert!((half.a - 0.5).abs() < 1e-6);

    let zero = state.map_color_with_alpha(7, -0.5);
    assert!((zero.a - 0.0).abs() < 1e-6);

    let clamped = state.map_color_with_alpha(7, 2.0);
    assert!((clamped.a - 1.0).abs() < 1e-6);

    let script = r##"
def update
end

def draw
  cls(0)
  pset(1, 2, 7, 0.5)
  line(0, 0, 10, 10, 8, 1, 0.4)
  rect(4, 4, 20, 12, 9, 1, 0.6)
  rectfill(10, 10, 32, 24, 12, 0.5)
  rectfill(10, 10, 32, 24, 12, 0.0)
  circ(64, 64, 12, 10, 0.3)
  circfill(64, 64, 10, 11, 0.7)
  oval(100, 100, 12, 6, 13, 0.5)
  ovalfill(100, 100, 10, 5, 14, 0.25)
  tri(10, 10, 20, 10, 15, 20, 7, 1, 0.8)
  trifill(30, 10, 40, 10, 35, 20, 8, 0.4)
  print_text("FADE", 20, 20, 7, 8, 0.5)

  spr(:hero, 50, 50)
  spr(:hero, 50, 50, true, 1, 45.0, 1.5, 0.5)
  spr(:hero, 50, 50, false, nil, 0.0, 1.0, 0.0)
  spr("✨", 80, 80, false, nil, 15.0, 1.2, 0.6)
  spr_ex(:hero, 90, 90, 30.0, 1.2, 0.8, true, true, 1, 0.5)
  spr_ext(:hero, 90, 90, 0.0, 1.0, nil, false, false, nil, 0.25)
  spr_rot(:hero, 90, 90, 90.0, 1.0, nil, false, false, nil, 0.75)
  spr_clip(:hero, 120, 120, 0, 0, 8, 8, false, false, 1, 0.5)
  blt(140, 140, :hero, 0, 0, 16, 16, 0.0, 1.0, 1, 0.5)
  $alpha_test_ok = true
end

__END__
@PALETTE 1
0: #000000
1: #ffffff

@SPRITE :hero 16x16 pal:1
0000000000000000
0111111111111110
0000000000000000
"##;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    rt.call_update_result().unwrap();
    rt.call_draw_result().unwrap();
}

#[test]
fn test_blend_mode_state_and_ruby_api() {
    let mut state = DrawState::default();
    assert_eq!(state.blend, BlendMode::Normal);
    state.set_blend(BlendMode::Add);
    assert_eq!(state.blend, BlendMode::Add);
    state.set_blend(BlendMode::Mul);
    assert_eq!(state.blend, BlendMode::Mul);
    state.reset_blend();
    assert_eq!(state.blend, BlendMode::Normal);

    let script = r#"
class SceneA
  def update
    blend(:mul)
    run SceneB.new
  end

  def draw
    cls(0)
    blend(:add)
    circfill(128, 128, 24, 10, 0.5)
    blend(:mul)
    rectfill(0, 0, 256, 256, 1, 0.6)
    blend(:multiply)
    rectfill(0, 0, 64, 64, 7, 0.5)
    blend("add")
    spr("✨", 100, 100, false, nil, 0.0, 1.0, 0.8)
    blend()
  end
end

class SceneB
  def draw
    cls(0)
  end
end

run SceneA.new
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    rt.apply_pending_scene_transition();
    rt.call_draw_result().unwrap();
    assert_eq!(rt.draw_state.borrow().blend, BlendMode::Normal);

    // update 内で blend(:mul) 後に run SceneB.new（reset_state: true）を呼ぶと次フレーム先頭で :normal に戻る
    rt.call_update_result().unwrap();
    assert_eq!(rt.draw_state.borrow().blend, BlendMode::Mul);
    rt.call_update_result().unwrap();
    assert_eq!(rt.draw_state.borrow().blend, BlendMode::Normal);
}

#[test]
fn test_rasterize_thick_line_and_overdraw_free() {
    use std::collections::HashSet;

    fn collect_pixels(spans: &[PixelSpan]) -> Vec<(i32, i32)> {
        let mut pts = Vec::new();
        for s in spans {
            for dy in 0..s.h {
                for dx in 0..s.w {
                    pts.push((s.x + dx, s.y + dy));
                }
            }
        }
        pts
    }

    // width <= 1 は rasterize_line と完全一致
    assert_eq!(rasterize_thick_line(2, 3, 12, 9, 1), rasterize_line(2, 3, 12, 9));
    assert_eq!(rasterize_thick_line(2, 3, 12, 9, 0), rasterize_line(2, 3, 12, 9));

    // 水平線の太さ確認 (width=2, 3, 4) と重複ピクセルなし検証
    for w in [2, 3, 4, 5] {
        let spans = rasterize_thick_line(10, 20, 30, 20, w);
        let pts = collect_pixels(&spans);
        let uniq: HashSet<_> = pts.iter().copied().collect();
        assert_eq!(pts.len(), uniq.len(), "width={w} should have no overdraw");
        // 中心線付近の y 範囲がちょうど w 本あること
        let ys_at_mid: Vec<_> = uniq.iter().filter(|&&(x, _)| x == 20).map(|&(_, y)| y).collect();
        assert_eq!(ys_at_mid.len(), w as usize, "width={w} should have thickness {w} at x=20");
    }

    // 長さ 0 の線分は円形キャップとして描画される
    let dot3 = collect_pixels(&rasterize_thick_line(50, 50, 50, 50, 3));
    assert!(dot3.contains(&(50, 50)));
    assert!(dot3.contains(&(49, 50)));
    assert!(dot3.contains(&(51, 50)));
    assert!(dot3.contains(&(50, 49)));
    assert!(dot3.contains(&(50, 51)));

    // 斜め太線の重複なし検証
    let diag = collect_pixels(&rasterize_thick_line(10, 10, 40, 30, 6));
    let diag_uniq: HashSet<_> = diag.iter().copied().collect();
    assert_eq!(diag.len(), diag_uniq.len());
}

#[test]
fn test_rasterize_polyline_and_polyfill() {
    use std::collections::HashSet;

    fn collect_pixels(spans: &[PixelSpan]) -> Vec<(i32, i32)> {
        let mut pts = Vec::new();
        for s in spans {
            for dy in 0..s.h {
                for dx in 0..s.w {
                    pts.push((s.x + dx, s.y + dy));
                }
            }
        }
        pts
    }

    // 太線ポリラインの接続部で重複がないこと
    let pl = collect_pixels(&rasterize_polyline(&[(10, 10), (30, 10), (30, 30)], 4, false));
    let pl_uniq: HashSet<_> = pl.iter().copied().collect();
    assert_eq!(pl.len(), pl_uniq.len());
    assert!(pl_uniq.contains(&(30, 10)));

    // 矩形ポリゴン塗りつぶし: 10..=19 x 20..=29 -> 10x10 = 100px
    let rect_poly = collect_pixels(&rasterize_polyfill(&[(10, 20), (19, 20), (19, 29), (10, 29)]));
    let rect_uniq: HashSet<_> = rect_poly.iter().copied().collect();
    assert_eq!(rect_poly.len(), 100);
    assert_eq!(rect_uniq.len(), 100);

    // 凹 L 字型多角形: 凹み部分 (18, 12) は塗られず、L 字内部 (12, 12), (18, 18) は塗られる
    let l_shape = &[(10, 10), (15, 10), (15, 15), (20, 15), (20, 20), (10, 20)];
    let l_pts = collect_pixels(&rasterize_polyfill(l_shape));
    let l_uniq: HashSet<_> = l_pts.iter().copied().collect();
    assert_eq!(l_pts.len(), l_uniq.len());
    assert!(l_uniq.contains(&(12, 12)));
    assert!(l_uniq.contains(&(18, 18)));
    assert!(!l_uniq.contains(&(18, 12)));
}

#[test]
fn test_polygon_and_thick_line_apis_headless() {
    let script = r#"
def draw
  cls(0)
  line(10, 10, 50, 30, 7, 3, 0.8)
  rect(10, 180, 40, 20, 8, 3, 0.7)
  tri(60, 180, 90, 180, 75, 205, 9, 3, 0.6)
  polyline([[10, 50], [40, 60], [70, 50]], 11, 4, 0.7)
  polyline([10, 80, 40, 90, 70, 80], 12, 2)
  quad(100, 10, 140, 15, 135, 45, 95, 40, 8, 2, 0.9)
  quadfill(100, 60, 140, 65, 135, 95, 95, 90, 9, 0.6)
  poly([[160, 20], [180, 10], [200, 20], [190, 40], [170, 40]], 10, 2, 0.5)
  polygon([160, 60, 180, 50, 200, 60, 190, 80, 170, 80], 13)
  polyfill([[160, 100], [180, 90], [200, 100], [190, 120], [170, 120]], 14, 0.75)
  polygonfill([160, 140, 180, 130, 200, 140, 190, 160, 170, 160], 15)
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    rt.call_draw_result().unwrap();
}

#[test]
fn test_rasterize_rect_with_width() {
    assert_eq!(rasterize_rect_with_width(10, 20, 16, 12, 1), rasterize_rect(10, 20, 16, 12));
    let spans = rasterize_rect_with_width(10, 20, 16, 12, 3);
    let pixel_count: usize = spans.iter().map(|s| s.pixel_count()).sum();
    // 16*12 - 10*6 = 192 - 60 = 132 ピクセル（重複なし）
    assert_eq!(pixel_count, 132);
    // width*2 >= h の場合は全塗りつぶしになる
    assert_eq!(rasterize_rect_with_width(0, 0, 10, 6, 3), rasterize_rectfill(0, 0, 10, 6));
}

#[test]
fn test_array_index_and_find_index_in_ruby() {
    let script = r#"
$res = [
  [10, 20, 30, 20].index(20),
  [:a, :b, :c].index(:c),
  ["x", "y"].index("z"),
  [1, nil, 3].index(nil),
  [10, 20, 30].find_index(30),
  [].index(1)
]
def update; end
def draw; end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    let res = rt.vm.globals.get("$res").expect("$res should be set");
    let RValue::Array(arr) = &res.value else {
        panic!("expected array");
    };
    let items = arr.borrow();
    assert_eq!(robject_to_i32(&items[0]), Some(1));
    assert_eq!(robject_to_i32(&items[1]), Some(2));
    assert!(items[2].is_nil());
    assert_eq!(robject_to_i32(&items[3]), Some(1));
    assert_eq!(robject_to_i32(&items[4]), Some(2));
    assert!(items[5].is_nil());
}

#[test]
fn test_mrubyedge_v2_2_ruby_compat_features() {
    let script = r#"
    # 1. Float -= Integer (OP_SUBI for Float receiver in v2.2.0)
    f = 10.5
    f -= 1
    raise "Float -= 1 failed: #{f}" unless (f - 9.5).abs < 0.001

    # 2. Array ruby-compat methods & deterministic RNG via srand
    srand(12345)
    s1 = [10, 20, 30, 40, 50].sample
    sh1 = [1, 2, 3, 4, 5].shuffle
    srand(12345)
    s2 = [10, 20, 30, 40, 50].sample
    sh2 = [1, 2, 3, 4, 5].shuffle
    raise "deterministic sample failed" unless s1 == s2
    raise "deterministic shuffle failed" unless sh1 == sh2
    raise "reverse failed" unless [1, 2, 3].reverse == [3, 2, 1]
    a = [1, 2, 3, 2]
    a.delete(2)
    raise "delete failed: #{a}" unless a == [1, 3]

    # 3. Hash ruby-compat methods
    h = { a: { b: 42 } }
    raise "Hash#key? failed" unless h.key?(:a) && !h.key?(:z)
    raise "Hash#fetch failed" unless h.fetch(:z, 99) == 99
    raise "Hash#dig failed" unless h.dig(:a, :b) == 42

    # 4. String / Integer ruby-compat methods
    raise "String#gsub failed" unless "a-b-c".gsub("-", "_") == "a_b_c"
    raise "Integer#even?/odd? failed" unless 4.even? && 5.odd?
    acc = []
    1.upto(3) { |i| acc << i }
    raise "Integer#upto failed" unless acc == [1, 2, 3]

    # 5. Object reflection via ruby-compat
    class Foo
      def initialize
        @hp = 77
      end
    end
    foo = Foo.new
    raise "instance_variable_get failed" unless foo.instance_variable_get(:@hp) == 77
    raise "instance_variables failed" unless foo.instance_variables.include?(:@hp)

    $v22_ok = true
    "#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    let ok = rt.vm.globals.get("$v22_ok").cloned();
    assert_eq!(ok.map(|o| o.as_ref().clone()), Some(RObject::boolean(true)));
}








#[test]
fn test_save_json_roundtrip() {
    use crate::save::SaveValue;
    use std::collections::BTreeMap;

    let mut nested = BTreeMap::new();
    nested.insert("stars".to_string(), SaveValue::Int(3));
    nested.insert("cleared".to_string(), SaveValue::Bool(true));
    nested.insert("ratio".to_string(), SaveValue::Float(1.5));
    nested.insert("note".to_string(), SaveValue::String("日本語\"OK\"\n次の行".to_string()));
    nested.insert("empty".to_string(), SaveValue::Null);
    nested.insert(
        "ghost".to_string(),
        SaveValue::Array(vec![
            SaveValue::Array(vec![SaveValue::Int(10), SaveValue::Int(20)]),
            SaveValue::Array(vec![SaveValue::Int(15), SaveValue::Int(22)]),
        ]),
    );
    let root = SaveValue::Object(nested);
    let json = root.to_json_string();
    let parsed = SaveValue::from_json_str(&json).expect("JSON parse should succeed");
    assert_eq!(root, parsed);
}

#[test]
fn test_save_api_requires_config() {
    let script = r#"
config(title: "No Save Config")
def update
  save_set(:score, 100)
end
def draw; end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    let err = rt.call_update_result().expect_err("Should error without save_id/save_salt");
    assert!(
        err.full_message.contains("save_id") && err.full_message.contains("save_salt"),
        "Error message should mention save_id and save_salt: {}",
        err.full_message
    );
}

#[test]
fn test_save_api_persistence_roundtrip() {
    let temp_dir = std::env::temp_dir().join(format!("usakame_test_save_api_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let script_write = r#"
config(title: "Save Test", save_id: "test_game", save_salt: "deadbeef")
def update
  if !$done
    save_set(:high_score, 12345)
    save_set("player_name", "Usakame")
    save_set(:unlocked, true)
    save_set(:best_time, 42.5)
    save_set(:stars, [3, 2, 1])
    save_set(:meta, { "stage" => 4, "rank" => "S" })
    $done = true
  end
end
def draw; end
"#;
    let (tail_w, mrb_w) = cli::compile_ruby_script_str(script_write).unwrap();
    {
        let mut rt = GameRuntime::new(&tail_w, &mrb_w, true).unwrap();
        rt.save_store.borrow_mut().custom_dir = Some(temp_dir.clone());
        rt.call_update_result().unwrap();
    }

    let expected_file = temp_dir.join("test_game_deadbeef.json");
    assert!(expected_file.exists(), "Save JSON file should be created on disk");

    let script_read = r#"
config(title: "Save Test", save_id: "test_game", save_salt: "deadbeef")
$loaded = false
def update
  if !$loaded
    $hs = save_get(:high_score, 0)
    $pn = save_get("player_name")
    $ul = save_get(:unlocked, false)
    $bt = save_get(:best_time, 0.0)
    $st = save_get(:stars, [])
    $mt = save_get(:meta, {})
    $missing = save_get(:not_exist, 99)
    $has_hs = save_has?(:high_score)
    $keys_before = save_keys()
    $del_ok = save_del("player_name")
    $has_pn_after = save_has?("player_name")
    $loaded = true
  end
end
def draw; end
"#;
    let (tail_r, mrb_r) = cli::compile_ruby_script_str(script_read).unwrap();
    {
        let mut rt2 = GameRuntime::new(&tail_r, &mrb_r, true).unwrap();
        rt2.save_store.borrow_mut().custom_dir = Some(temp_dir.clone());
        rt2.call_update_result().unwrap();

        assert_eq!(robject_to_i32(rt2.vm.globals.get("$hs").unwrap()), Some(12345));
        assert_eq!(
            String::try_from(rt2.vm.globals.get("$pn").unwrap().as_ref()).ok().as_deref(),
            Some("Usakame")
        );
        assert_eq!(robject_to_bool(rt2.vm.globals.get("$ul").unwrap()), Some(true));
        assert!((robject_to_f32(rt2.vm.globals.get("$bt").unwrap()).unwrap() - 42.5).abs() < 0.01);
        assert_eq!(robject_to_i32(rt2.vm.globals.get("$missing").unwrap()), Some(99));
        assert_eq!(robject_to_bool(rt2.vm.globals.get("$has_hs").unwrap()), Some(true));
        assert_eq!(robject_to_bool(rt2.vm.globals.get("$del_ok").unwrap()), Some(true));
        assert_eq!(robject_to_bool(rt2.vm.globals.get("$has_pn_after").unwrap()), Some(false));
    }

    // 削除が永続化されていることと save_clear の確認
    let script_clear = r#"
config(title: "Save Test", save_id: "test_game", save_salt: "deadbeef")
def update
  $has_pn = save_has?("player_name")
  save_clear()
end
def draw; end
"#;
    let (tail_c, mrb_c) = cli::compile_ruby_script_str(script_clear).unwrap();
    {
        let mut rt3 = GameRuntime::new(&tail_c, &mrb_c, true).unwrap();
        rt3.save_store.borrow_mut().custom_dir = Some(temp_dir.clone());
        rt3.call_update_result().unwrap();
        assert_eq!(robject_to_bool(rt3.vm.globals.get("$has_pn").unwrap()), Some(false));
    }
    assert!(!expected_file.exists(), "Save JSON file should be removed after save_clear");
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_ephemeral_save_flag_propagates_across_init_and_restart() {
    let script = r#"
config(title: "Ephemeral Save", save_id: "ephem_game", save_salt: "cafebabe")
save_set(:top_level_key, 123)
def update; end
def draw; end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new_with_options(&tail, &mrb, true, &[], None, true).unwrap();
    assert!(rt.save_store.borrow().ephemeral_unless_env);
    assert_eq!(
        rt.save_store.borrow_mut().get("top_level_key").unwrap(),
        Some(save::SaveValue::Int(123))
    );

    // restart 後も ephemeral_unless_env が引き継がれること
    rt.restart(&tail, &mrb).unwrap();
    assert!(rt.save_store.borrow().ephemeral_unless_env);
    assert_eq!(
        rt.save_store.borrow_mut().resolve_native_path_with_env(None).unwrap(),
        None
    );
}

#[test]
fn test_cli_save_init() {
    let src_with_paren = "config(title: \"Demo\", width: 320)\ndef update; end\n";
    let (out1, id1, salt1) = cli::apply_save_init_to_source(src_with_paren, "demo", None, "11223344", false);
    assert_eq!(id1, "demo");
    assert_eq!(salt1, "11223344");
    assert!(out1.contains("save_id: \"demo\""));
    assert!(out1.contains("save_salt: \"11223344\""));

    // 冪等性チェック（rotate=false なら既存の save_salt を維持）
    let (out2, id2, salt2) = cli::apply_save_init_to_source(&out1, "demo", None, "99887766", false);
    assert_eq!(id2, "demo");
    assert_eq!(salt2, "11223344");
    assert_eq!(out1, out2);

    // rotate=true なら新しい save_salt に更新
    let (out3, _, salt3) = cli::apply_save_init_to_source(&out1, "demo", Some("custom_id"), "99887766", true);
    assert_eq!(salt3, "99887766");
    assert!(out3.contains("save_id: \"custom_id\""));
    assert!(out3.contains("save_salt: \"99887766\""));

    // config 無しスクリプトへの挿入
    let src_no_cfg = "# header comment\ndef update; end\n";
    let (out4, _, _) = cli::apply_save_init_to_source(src_no_cfg, "my_app", None, "abcdef01", false);
    assert!(out4.starts_with("# header comment\nconfig(save_id: \"my_app\", save_salt: \"abcdef01\")\n"));
}

#[test]
fn test_surface_store_and_stack_lifecycle() {
    let mut store = surface::SurfaceStore::new(true);
    let mut ds = DrawState::default();
    ds.set_camera(12.0, 34.0);
    ds.set_clip(4, 5, 100, 80);
    ds.set_blend(BlendMode::Add);
    ds.set_pal(1, 9);

    let s1 = store.create_surface(128, 64, surface::SurfaceMode::Gpu).unwrap();
    let s2 = store.create_surface(32, 32, surface::SurfaceMode::Pixel).unwrap();
    assert_eq!(store.surface_size(s1), Some((128, 64)));
    assert_eq!(store.surface_size(s2), Some((32, 32)));
    assert_eq!(store.surface_size(999), None);

    // 範囲外サイズ・上限チェック
    assert!(store.create_surface(0, 10, surface::SurfaceMode::Gpu).is_err());
    assert!(store.create_surface(surface::MAX_SURFACE_DIM + 1, 10, surface::SurfaceMode::Gpu).is_err());

    // ネストされた push_target / pop_target でカメラ・クリップ・ブレンド・画面サイズが退避＆復元され、pal は引き継がれる
    store.push_target(s1, &mut ds).unwrap();
    assert_eq!(store.active_target(), surface::DrawTarget::Surface(s1));
    assert_eq!(ds.cam_x, 0.0);
    assert_eq!(ds.cam_y, 0.0);
    assert_eq!(ds.clip, None);
    assert_eq!(ds.blend, BlendMode::Normal);
    assert_eq!(ds.screen_w, 128);
    assert_eq!(ds.screen_h, 64);
    assert_eq!(ds.map_color_index(1), 9);

    ds.set_camera(5.0, 6.0);
    ds.set_blend(BlendMode::Erase);
    store.push_target(s2, &mut ds).unwrap();
    assert_eq!(store.active_target(), surface::DrawTarget::Surface(s2));
    assert_eq!(ds.screen_w, 32);
    assert_eq!(ds.screen_h, 32);
    assert_eq!(ds.blend, BlendMode::Normal);

    assert!(store.pop_target(&mut ds));
    assert_eq!(store.active_target(), surface::DrawTarget::Surface(s1));
    assert_eq!(ds.cam_x, 5.0);
    assert_eq!(ds.blend, BlendMode::Erase);

    assert!(store.pop_target(&mut ds));
    assert_eq!(store.active_target(), surface::DrawTarget::Screen);
    assert_eq!(ds.cam_x, 12.0);
    assert_eq!(ds.cam_y, 34.0);
    assert_eq!(ds.blend, BlendMode::Add);
    assert!(ds.clip.is_some());

    assert!(store.free_surface(s1, &mut ds, 256, 256));
    assert!(!store.free_surface(s1, &mut ds, 256, 256));
    assert!(store.free_surface(s2, &mut ds, 256, 256));
}

#[test]
fn test_gpu_surface_and_erase_ruby_api_headless() {
    let script = r#"
class SurfaceTestGame
  def initialize
    @light = create_surface
    @sub = create_surface(64, 48, :gpu)
    $sz1 = surface_size(@light)
    $sz2 = surface_size(@sub)
    $sz_invalid = surface_size(9999)
  end

  def draw
    cls(0)
    camera(10, 20)
    clip(5, 5, 100, 100)
    blend(:add)
    pal(2, 8)

    render_to(@light) do
      cls(1, 0.85)
      blend(:erase)
      circfill(50, 50, 20, 7, 0.5)
      # 自己参照 draw_surface は安全にスキップされる
      draw_surface(@light, 0, 0)

      render_to(@sub) do
        cls(nil)
        rectfill(0, 0, 16, 16, 2)
      end
      draw_surface(@sub, 10, 10, alpha: 0.75, blend: :mul, u: 0, v: 0, w: 16, h: 16, scale: 1.5, rot: 45.0, flip_x: true)
    end

    # render_to 後は元の camera / blend が復元されている
    draw_surface(@light, 0, 0, 1.0, :mul)

    # break で抜けてもターゲットが復元される
    render_to(@sub) do
      cls(0)
      break
    end

    # set_target のみ残してもフレーム終端で自動リセットされる
    set_target(@sub)
    cls(nil)
    $draw_ok = true
  end
end

run SurfaceTestGame.new
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    rt.apply_pending_scene_transition();
    rt.call_draw_result().unwrap();

    assert_eq!(rt.surfaces.borrow().active_target(), surface::DrawTarget::Screen);
    assert!(rt.surfaces.borrow().stack.is_empty());
    assert_eq!(robject_to_bool(rt.vm.globals.get("$draw_ok").unwrap()), Some(true));
    let to_pair = |obj: &Rc<RObject>| -> Option<(i32, i32)> {
        if let RValue::Array(ref arr) = obj.value {
            let a = arr.borrow();
            if a.len() == 2 {
                return Some((robject_to_i32(&a[0])?, robject_to_i32(&a[1])?));
            }
        }
        None
    };
    assert_eq!(to_pair(rt.vm.globals.get("$sz1").unwrap()), Some((256, 256)));
    assert_eq!(to_pair(rt.vm.globals.get("$sz2").unwrap()), Some((64, 48)));
    assert!(matches!(rt.vm.globals.get("$sz_invalid").unwrap().value, RValue::Nil));
}

#[test]
fn test_pixel_surface_queries_and_dirty_rect() {
    let mut pix = surface::PixelSurface::new(64, 64);
    assert_eq!(pix.get_pixel(10, 10), None);
    assert_eq!(pix.get_pixel(-1, 0), None);
    assert_eq!(pix.get_pixel(64, 0), None);

    pix.is_dirty = false;
    pix.set_pixel(10, 10, Some(0)); // 黒色(0)も非透明として区別される
    assert_eq!(pix.get_pixel(10, 10), Some(0));
    assert!(pix.is_dirty);
    assert_eq!((pix.dirty_min_x, pix.dirty_min_y, pix.dirty_max_x, pix.dirty_max_y), (10, 10, 11, 11));

    pix.set_pixel(15, 20, Some(6));
    pix.swap_pixels(10, 10, 10, 11);
    assert_eq!(pix.get_pixel(10, 10), None);
    assert_eq!(pix.get_pixel(10, 11), Some(0));

    assert!(pix.is_rect_solid(9, 10, 3, 3));
    assert!(!pix.is_rect_solid(0, 0, 5, 5));
    assert!(pix.is_circle_solid(15, 20, 2));
    assert!(!pix.is_circle_solid(0, 0, 3));

    assert_eq!(pix.raycast(0, 20, 30, 20), Some((15, 20, 6)));
    assert_eq!(pix.raycast(0, 0, 30, 0), None);

    assert_eq!(pix.count_pixels(None, 0, 0, None, None), 2);
    assert_eq!(pix.count_pixels(Some(0), 0, 0, None, None), 1);
    assert_eq!(pix.count_pixels(Some(6), 14, 19, Some(3), Some(3)), 1);
}

#[test]
fn test_pixel_surface_destructible_terrain_ruby_headless() {
    let script = r##"
class TerrainTestGame
  def initialize
    @terrain = create_surface(128, 64, :pixel)
    @gpu = create_surface(64, 64, :gpu)

    render_to(@terrain) do
      cls(nil)
      rectfill(0, 40, 128, 24, 4)   # 茶色の地面 (色 4)
      rectfill(50, 30, 16, 10, 0)   # 黒いブロック (色 0)
      spr(:crate, 10, 24)           # スプライトも :pixel へ焼き付け可能
      print_text("HI", 2, 2, 7, 8)
      $pget_inside = pget(55, 35)
    end

    $cnt_before = surface_count(@terrain)
    $cnt_black = surface_count(@terrain, 0)
    $solid_ground = surface_solid?(@terrain, 20, 40, 8, 8)
    $solid_sky = surface_solid?(@terrain, 20, 10, 8, 8)
    $circle_hit = surface_circle_solid?(@terrain, 55, 28, 3)
    $ray_hit = surface_raycast(@terrain, 55, 0, 55, 63)

    # 爆破くり抜き（:erase）
    render_to(@terrain) do
      blend(:erase)
      circfill(55, 35, 8, 7, 1.0)
    end
    $pget_after_erase = surface_pget(@terrain, 55, 35)
    $cnt_after = surface_count(@terrain)

    # 落下砂の swap テスト
    surface_pset(@terrain, 90, 10, 10)
    surface_swap(@terrain, 90, 10, 90, 11)
    $sand_old = surface_pget(@terrain, 90, 10)
    $sand_new = pget(90, 11, @terrain)

    # 画面・:gpu サーフェスへの pget は RuntimeError
    begin
      pget(0, 0)
      $pget_screen_err = false
    rescue
      $pget_screen_err = true
    end
    begin
      pget(0, 0, @gpu)
      $pget_gpu_err = false
    rescue
      $pget_gpu_err = true
    end
  end

  def draw
    cls(0)
    draw_surface(@terrain, 0, 0)
  end
end

run TerrainTestGame.new

__END__
@SPRITE :crate 16x16
................
..666666666666..
..6..........6..
..666666666666..
"##;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    rt.apply_pending_scene_transition();
    rt.call_draw_result().unwrap();

    assert_eq!(robject_to_i32(rt.vm.globals.get("$pget_inside").unwrap()), Some(0));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$solid_ground").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$solid_sky").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$circle_hit").unwrap()), Some(true));

    if let RValue::Array(ref arr) = rt.vm.globals.get("$ray_hit").unwrap().value {
        let a = arr.borrow();
        assert_eq!(robject_to_i32(&a[0]), Some(55));
        assert_eq!(robject_to_i32(&a[1]), Some(30));
        assert_eq!(robject_to_i32(&a[2]), Some(0));
    } else {
        panic!("expected $ray_hit array");
    }

    assert!(matches!(rt.vm.globals.get("$pget_after_erase").unwrap().value, RValue::Nil));
    let before = robject_to_i32(rt.vm.globals.get("$cnt_before").unwrap()).unwrap();
    let after = robject_to_i32(rt.vm.globals.get("$cnt_after").unwrap()).unwrap();
    assert!(after < before);
    assert!(robject_to_i32(rt.vm.globals.get("$cnt_black").unwrap()).unwrap() >= 160);

    assert!(matches!(rt.vm.globals.get("$sand_old").unwrap().value, RValue::Nil));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$sand_new").unwrap()), Some(10));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$pget_screen_err").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$pget_gpu_err").unwrap()), Some(true));
}

#[test]
fn test_text_measure_and_styled_print_text() {
    let script = r#"
$w_empty = text_width("")
$h_empty = text_height("")
$w_ascii = text_width("ABC")
$h_ascii = text_height("ABC")
$w_ja = text_width("あいう")
$w_hankaku = text_width("ｱｲ")
$w_mixed = text_width("Aあ🐰")
$w_multi = text_width("HI\nWORLD!")
$h_multi = text_height("HI\nWORLD!")
$w_16_ascii = text_width("ABC", 16)
$h_16_ascii = text_height("ABC", 16)
$w_16_ja = text_width("あいう", 16)
$w_16_multi = text_width("Aあ\n1234", 16)
$h_16_multi = text_height("Aあ\n1234", 16)

surf = create_surface(64, 64, :pixel)
render_to(surf) do
  cls(nil)
  # "I" の幅は 6px。'I' の 1行目 (0x0E) は gx=1,2,3 が点灯。
  # center at x=20 => line_x = 17 => 点灯ピクセルは x=18,19,20, y=10
  # outline=0 => (18, 9) や (17, 10) が 0 になる
  print_text("I", 20, 10, 7, 8, 1.0, :center, 0)

  # shadow=1 のみ (outline=nil) at x=20, y=30, align=:right => line_x = 14 => (15, 30) が 7, (18, 31) が 1
  print_text("I", 20, 30, 7, 8, 1.0, :right, nil, 1)
end

$c_main = surface_pget(surf, 18, 10)
$c_out_top = surface_pget(surf, 18, 9)
$c_out_left = surface_pget(surf, 17, 10)

$r_main = surface_pget(surf, 15, 30)
$r_shadow = surface_pget(surf, 18, 31)
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let rt = GameRuntime::new(&tail, &mrb, true).unwrap();

    assert_eq!(robject_to_i32(rt.vm.globals.get("$w_empty").unwrap()), Some(0));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$h_empty").unwrap()), Some(0));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$w_ascii").unwrap()), Some(18));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$h_ascii").unwrap()), Some(8));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$w_ja").unwrap()), Some(24));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$w_hankaku").unwrap()), Some(8));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$w_mixed").unwrap()), Some(22));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$w_multi").unwrap()), Some(36));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$h_multi").unwrap()), Some(16));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$w_16_ascii").unwrap()), Some(24));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$h_16_ascii").unwrap()), Some(16));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$w_16_ja").unwrap()), Some(48));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$w_16_multi").unwrap()), Some(32));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$h_16_multi").unwrap()), Some(32));

    assert_eq!(robject_to_i32(rt.vm.globals.get("$c_main").unwrap()), Some(7));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$c_out_top").unwrap()), Some(0));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$c_out_left").unwrap()), Some(0));

    assert_eq!(robject_to_i32(rt.vm.globals.get("$r_main").unwrap()), Some(7));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$r_shadow").unwrap()), Some(1));
}

#[test]
fn test_text_measure_respects_config_text_size() {
    let script = r#"
config(text_size: 16)
$w = text_width("AB")
$h = text_height("AB")
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let rt = GameRuntime::new(&tail, &mrb, true).unwrap();

    assert_eq!(robject_to_i32(rt.vm.globals.get("$w").unwrap()), Some(16));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$h").unwrap()), Some(16));
}

#[test]
fn test_2p_keyboard_and_gamepad_btn_btnp() {
    let script = r#"
show_cursor(false)
show_cursor(true)
$mw = mouse_wheel
$gp_init = gamepad_count

def update
end

def draw
  $p1_left = btn(:left, 0)
  $p2_right = btn(:right, 1)
  $p2_a = btn(1, 1)
  $p2_ap = btnp(1, 1)
  $p2_left = btn(:left, 1)
  $p3_up = btn(:up, 2)
  $p3_upp = btnp(:up, 2)
  $gp_cnt = gamepad_count
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();

    assert_eq!(robject_to_i32(rt.vm.globals.get("$gp_init").unwrap()), Some(0));

    // Frame 1: 1P Left, 2P IJKL+U/O (L=Right, U=A), Gamepad 2 Up
    {
        let mut st = rt.input_state.borrow_mut();
        st.set_frame_buttons_for_player(0, vec![ButtonId::Left]);
        st.set_frame_buttons_for_player(1, vec![ButtonId::Key(KeyCode::L), ButtonId::Key(KeyCode::U)]);
        st.gamepad
            .borrow_mut()
            .set_frame_masks([0, 0, PAD_UP, 0], 3);
    }
    rt.call_draw_result().unwrap();

    assert_eq!(robject_to_bool(rt.vm.globals.get("$p1_left").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$p2_right").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$p2_a").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$p2_ap").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$p2_left").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$p3_up").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$p3_upp").unwrap()), Some(true));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$gp_cnt").unwrap()), Some(3));

    // Frame 2: same inputs held -> btn still true, btnp becomes false
    {
        let mut st = rt.input_state.borrow_mut();
        st.set_frame_buttons_for_player(0, vec![ButtonId::Left]);
        st.set_frame_buttons_for_player(1, vec![ButtonId::Key(KeyCode::L), ButtonId::Key(KeyCode::U)]);
        st.gamepad
            .borrow_mut()
            .set_frame_masks([0, 0, PAD_UP, 0], 3);
    }
    rt.call_draw_result().unwrap();

    assert_eq!(robject_to_bool(rt.vm.globals.get("$p2_a").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$p2_ap").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$p3_up").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$p3_upp").unwrap()), Some(false));
}

#[test]
fn test_compute_surface_draw_params_scaling_and_rotation() {
    // 80x48 サーフェスを (0, 24) に scale: 4.0 で描画 -> 左上 (0, 24) 基準で 320x192
    let (dx, dy, params) =
        compute_surface_draw_params(80.0, 48.0, 0.0, 24.0, false, false, 0.0, 4.0, 4.0)
            .expect("Should compute surface draw params");
    assert!((dx - 0.0).abs() < 1e-4);
    assert!((dy - 24.0).abs() < 1e-4);
    assert_eq!(params.dest_size, Some(vec2(320.0, 192.0)));
    assert_eq!(params.pivot, Some(vec2(160.0, 120.0)));
    assert!(!params.flip_x);
    assert!(!params.flip_y);

    // scale_x / scale_y 独立指定 + 回転
    let (dx2, dy2, params2) =
        compute_surface_draw_params(64.0, 48.0, 10.0, 20.0, false, false, 45.0, 2.0, 3.0)
            .expect("Should compute surface draw params");
    assert!((dx2 - 10.0).abs() < 1e-4);
    assert!((dy2 - 20.0).abs() < 1e-4);
    assert_eq!(params2.dest_size, Some(vec2(128.0, 144.0)));
    assert_eq!(params2.pivot, Some(vec2(74.0, 92.0)));
    assert!((params2.rotation - 45.0f32.to_radians()).abs() < 1e-5);

    // 負の scale は反転として扱う
    let (_, _, neg_params) =
        compute_surface_draw_params(16.0, 16.0, 4.0, 8.0, false, true, 0.0, -2.0, -3.0).unwrap();
    assert_eq!(neg_params.dest_size, Some(vec2(32.0, 48.0)));
    assert!(neg_params.flip_x);
    assert!(!neg_params.flip_y);

    // scale = 0.0 は描画しない
    assert!(
        compute_surface_draw_params(16.0, 16.0, 0.0, 0.0, false, false, 0.0, 0.0, 1.0).is_none()
    );
}

#[test]
fn test_draw_surface_kwargs_parsing_pixel_and_gpu() {
    let captured: Rc<RefCell<Vec<DrawSurfaceOptions>>> = Rc::new(RefCell::new(Vec::new()));
    let script = r#"
def update
end

def draw
  pix = create_surface(80, 48, :pixel)
  gpu = create_surface(64, 48, :gpu)

  # 1. キーワード引数のみ（46_falling_sand_dx.rb で報告された形式）
  capture_surf_opts(pix, 0, 24, scale: 4.0)
  draw_surface(pix, 0, 24, scale: 4.0)

  # 2. 位置引数 alpha, blend_mode + キーワード引数 scale:
  capture_surf_opts(pix, 0, 24, 1.0, nil, scale: 4.0)
  draw_surface(pix, 0, 24, 1.0, nil, scale: 4.0)

  # 3. :gpu サーフェスでの scale_x / scale_y / rot / flip_x
  capture_surf_opts(gpu, 10, 20, scale_x: 2.0, scale_y: 3.0, rot: 45.0, flip_x: true)
  draw_surface(gpu, 10, 20, scale_x: 2.0, scale_y: 3.0, rot: 45.0, flip_x: true)

  # 4. 明示的 Hash リテラル引数 + scale に対する scale_x 上書き
  capture_surf_opts(gpu, 5, 6, { scale: 2.0, scale_x: 5.0, alpha: 0.5, blend: :add })
  draw_surface(gpu, 5, 6, { scale: 2.0, scale_x: 5.0, alpha: 0.5, blend: :add })
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    let cap_clone = captured.clone();
    let obj_class = rt.vm.object_class.clone();
    mrb_define_cmethod(
        &mut rt.vm,
        obj_class,
        "capture_surf_opts",
        Box::new(move |vm, args| {
            cap_clone.borrow_mut().push(parse_draw_surface_options(vm, args));
            Ok(RObject::nil_rc())
        }),
    );

    rt.call_draw_result().unwrap();

    let opts = captured.borrow();
    assert_eq!(opts.len(), 4);

    // 1. draw_surface(pix, 0, 24, scale: 4.0)
    assert_eq!(opts[0].x, 0.0);
    assert_eq!(opts[0].y, 24.0);
    assert!((opts[0].scale_x - 4.0).abs() < 1e-4);
    assert!((opts[0].scale_y - 4.0).abs() < 1e-4);

    // 2. draw_surface(pix, 0, 24, 1.0, nil, scale: 4.0)
    assert_eq!(opts[1].alpha, 1.0);
    assert_eq!(opts[1].blend_override, None);
    assert!((opts[1].scale_x - 4.0).abs() < 1e-4);
    assert!((opts[1].scale_y - 4.0).abs() < 1e-4);

    // 3. draw_surface(gpu, 10, 20, scale_x: 2.0, scale_y: 3.0, rot: 45.0, flip_x: true)
    assert_eq!(opts[2].x, 10.0);
    assert_eq!(opts[2].y, 20.0);
    assert!((opts[2].scale_x - 2.0).abs() < 1e-4);
    assert!((opts[2].scale_y - 3.0).abs() < 1e-4);
    assert!((opts[2].rot - 45.0).abs() < 1e-4);
    assert!(opts[2].flip_x);

    // 4. Hash リテラル + scale_x 上書き
    assert_eq!(opts[3].x, 5.0);
    assert_eq!(opts[3].y, 6.0);
    assert!((opts[3].scale_x - 5.0).abs() < 1e-4);
    assert!((opts[3].scale_y - 2.0).abs() < 1e-4);
    assert!((opts[3].alpha - 0.5).abs() < 1e-4);
    assert_eq!(opts[3].blend_override, Some(BlendMode::Add));
}

#[test]
fn test_cli_preview_spr_and_sfx_parsing() {
    // 1. uk preview spr / uk spr
    let act1 = cli::parse_cli_args(
        ["uk", "preview", "spr", "game.rb", "-s", "out.png", "--scale", "6"].map(String::from),
    )
    .unwrap();
    assert!(!act1.is_live_preview());
    assert_eq!(
        act1,
        cli::CliAction::PreviewSpr {
            script_path: std::path::PathBuf::from("game.rb"),
            target: None,
            output: Some(cli::OutputTarget::Path(std::path::PathBuf::from("out.png"))),
            scale: Some(6),
            check_only: false,
            quiet: false,
        }
    );

    let act2 = cli::parse_cli_args(
        ["uk", "spr", "examples/demo.rb", ":golem", "-s", "tmp/golem.png"].map(String::from),
    )
    .unwrap();
    assert!(!act2.is_live_preview());
    assert_eq!(
        act2,
        cli::CliAction::PreviewSpr {
            script_path: std::path::PathBuf::from("examples/demo.rb"),
            target: Some(":golem".to_string()),
            output: Some(cli::OutputTarget::Path(std::path::PathBuf::from(
                "tmp/golem.png"
            ))),
            scale: None,
            check_only: false,
            quiet: false,
        }
    );

    let act3 =
        cli::parse_cli_args(["uk", "spr", ":hero", "--check-only", "-q"].map(String::from))
            .unwrap();
    assert!(!act3.is_live_preview());
    assert_eq!(
        act3,
        cli::CliAction::PreviewSpr {
            script_path: std::path::PathBuf::from("game.rb"),
            target: Some(":hero".to_string()),
            output: None,
            scale: None,
            check_only: true,
            quiet: true,
        }
    );

    let act_live_spr =
        cli::parse_cli_args(["uk", "spr", ":hero"].map(String::from)).unwrap();
    assert!(act_live_spr.is_live_preview());

    // 2. uk preview sfx / uk sfx
    let sfx1 = cli::parse_cli_args(
        ["uk", "preview", "sfx", "game.rb", ":explode", "-s", "tmp/sfx.png"].map(String::from),
    )
    .unwrap();
    assert!(!sfx1.is_live_preview());
    assert_eq!(
        sfx1,
        cli::CliAction::PreviewSfx {
            script_path: Some(std::path::PathBuf::from("game.rb")),
            target: Some(":explode".to_string()),
            output: Some(cli::OutputTarget::Path(std::path::PathBuf::from(
                "tmp/sfx.png"
            ))),
            wav_output: None,
            play: None,
            watch: false,
            check_only: false,
            quiet: false,
        }
    );

    let sfx2 = cli::parse_cli_args(
        ["uk", "sfx", "wave:square freq:440->110 dur:0.2", "--no-play"].map(String::from),
    )
    .unwrap();
    assert!(!sfx2.is_live_preview());
    assert_eq!(
        sfx2,
        cli::CliAction::PreviewSfx {
            script_path: None,
            target: Some("wave:square freq:440->110 dur:0.2".to_string()),
            output: None,
            wav_output: None,
            play: Some(false),
            watch: false,
            check_only: false,
            quiet: false,
        }
    );

    let sfx3 = cli::parse_cli_args(["uk", "sfx", "game.rb", "--watch"].map(String::from)).unwrap();
    assert!(!sfx3.is_live_preview());
    assert_eq!(
        sfx3,
        cli::CliAction::PreviewSfx {
            script_path: Some(std::path::PathBuf::from("game.rb")),
            target: None,
            output: None,
            wav_output: None,
            play: None,
            watch: true,
            check_only: false,
            quiet: false,
        }
    );

    let sfx4 = cli::parse_cli_args(
        ["uk", "sfx", "game.rb", "--check-only", "--quiet"].map(String::from),
    )
    .unwrap();
    assert!(!sfx4.is_live_preview());
    assert_eq!(
        sfx4,
        cli::CliAction::PreviewSfx {
            script_path: Some(std::path::PathBuf::from("game.rb")),
            target: None,
            output: None,
            wav_output: None,
            play: None,
            watch: false,
            check_only: true,
            quiet: true,
        }
    );

    let sfx5 =
        cli::parse_cli_args(["uk", "sfx", "game.rb", "--check", "-q"].map(String::from)).unwrap();
    assert_eq!(
        sfx5,
        cli::CliAction::PreviewSfx {
            script_path: Some(std::path::PathBuf::from("game.rb")),
            target: None,
            output: None,
            wav_output: None,
            play: None,
            watch: false,
            check_only: true,
            quiet: true,
        }
    );

    let sfx_live = cli::parse_cli_args(["uk", "preview", "sfx"].map(String::from)).unwrap();
    assert!(sfx_live.is_live_preview());

    // 3. uk preview map / uk map, while uk edit stays intact
    let map_live = cli::parse_cli_args(["uk", "preview", "map"].map(String::from)).unwrap();
    assert!(map_live.is_live_preview());
    assert_eq!(
        map_live,
        cli::CliAction::PreviewMap {
            script_path: std::path::PathBuf::from("game.rb"),
            target: None,
            output: None,
            scale: None,
            grid: None,
            check_only: false,
            quiet: false,
        }
    );
    assert_eq!(
        cli::parse_cli_args(
            ["uk", "map", ":stage1", "-s", "tmp/s1.png", "--scale", "3", "--check-only", "-q"]
                .map(String::from)
        )
        .unwrap(),
        cli::CliAction::PreviewMap {
            script_path: std::path::PathBuf::from("game.rb"),
            target: Some(":stage1".to_string()),
            output: Some(cli::OutputTarget::Path(std::path::PathBuf::from(
                "tmp/s1.png"
            ))),
            scale: Some(3),
            grid: None,
            check_only: true,
            quiet: true,
        }
    );
    assert_eq!(
        cli::parse_cli_args(
            ["uk", "preview", "tilemap", "examples/demo.rb", ":stage2", "--check"]
                .map(String::from)
        )
        .unwrap(),
        cli::CliAction::PreviewMap {
            script_path: std::path::PathBuf::from("examples/demo.rb"),
            target: Some(":stage2".to_string()),
            output: None,
            scale: None,
            grid: None,
            check_only: true,
            quiet: false,
        }
    );
    assert!(cli::parse_cli_args(["uk", "map", "--scale", "0"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "map", "--scale", "17"].map(String::from)).is_err());
    assert_eq!(
        cli::parse_cli_args(["uk", "edit", "spr", "game.rb"].map(String::from)).unwrap(),
        cli::CliAction::Edit {
            target_path: std::path::PathBuf::from("game.rb"),
        }
    );

    // 4. uk preview with omitted <kind> (defaults to spr) and typo error
    let prev_default = cli::parse_cli_args(["uk", "preview"].map(String::from)).unwrap();
    assert!(prev_default.is_live_preview());
    assert_eq!(
        prev_default,
        cli::CliAction::PreviewSpr {
            script_path: std::path::PathBuf::from("game.rb"),
            target: None,
            output: None,
            scale: None,
            check_only: false,
            quiet: false,
        }
    );

    let prev_file = cli::parse_cli_args(["uk", "preview", "foo.rb"].map(String::from)).unwrap();
    assert!(prev_file.is_live_preview());
    assert_eq!(
        prev_file,
        cli::CliAction::PreviewSpr {
            script_path: std::path::PathBuf::from("foo.rb"),
            target: None,
            output: None,
            scale: None,
            check_only: false,
            quiet: false,
        }
    );

    let prev_file_s =
        cli::parse_cli_args(["uk", "preview", "foo.rb", "-s"].map(String::from)).unwrap();
    assert!(!prev_file_s.is_live_preview());
    assert_eq!(
        prev_file_s,
        cli::CliAction::PreviewSpr {
            script_path: std::path::PathBuf::from("foo.rb"),
            target: None,
            output: Some(cli::OutputTarget::Auto),
            scale: None,
            check_only: false,
            quiet: false,
        }
    );

    let prev_sfx_file =
        cli::parse_cli_args(["uk", "preview", "sfx", "foo.rb"].map(String::from)).unwrap();
    assert!(prev_sfx_file.is_live_preview());
    assert_eq!(
        prev_sfx_file,
        cli::CliAction::PreviewSfx {
            script_path: Some(std::path::PathBuf::from("foo.rb")),
            target: None,
            output: None,
            wav_output: None,
            play: None,
            watch: false,
            check_only: false,
            quiet: false,
        }
    );

    assert!(cli::parse_cli_args(["uk", "preview", "typo", "game.rb"].map(String::from)).is_err());
}

#[test]
fn test_preview_spr_png_generation() {
    let tmp_dir = std::env::temp_dir().join("uk_test_preview_spr");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let rb_path = tmp_dir.join("test_spr.rb");
    let script = r#"def draw; cls(0); end
__END__
@PALETTE 1
1: #223344
2: #FF8800

@SPRITE :golem 4x4 pal:1
1111
1221
1221
1111
---
.11.
1221
1221
.11.

@SPRITE 10 4x4
8888
8..8
8..8
8888
"#;
    std::fs::write(&rb_path, script).unwrap();

    let all_png = tmp_dir.join("all.png");
    preview::cmd_preview_spr(&rb_path, None, Some(&all_png), Some(4), false, false).unwrap();
    assert!(all_png.exists());
    let dec = png::Decoder::new(std::fs::File::open(&all_png).unwrap());
    let reader = dec.read_info().unwrap();
    assert!(reader.info().width >= 200);
    assert!(reader.info().height >= 40);

    let golem_png = tmp_dir.join("golem.png");
    preview::cmd_preview_spr(&rb_path, Some(":golem"), Some(&golem_png), Some(8), false, false).unwrap();
    assert!(golem_png.exists());
    let dec2 = png::Decoder::new(std::fs::File::open(&golem_png).unwrap());
    let reader2 = dec2.read_info().unwrap();
    assert!(reader2.info().width >= 64);
    assert!(reader2.info().height >= 48);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_preview_sfx_summary_and_waveform_png() {
    // 1. analyze_pcm stats
    let silent = preview::analyze_pcm(&[0i16; 100]);
    assert!(silent.is_silent);
    assert_eq!(silent.clipped_samples, 0);
    assert_eq!(silent.peak, 0);

    let clipped = preview::analyze_pcm(&[32767, -32767, 16384, -16384]);
    assert!(!clipped.is_silent);
    assert_eq!(clipped.clipped_samples, 2);
    assert!(clipped.peak_norm > 0.99);
    assert!(clipped.rms_norm > 0.5);

    // 2. cmd_preview_sfx waveform & piano-roll PNG
    let tmp_dir = std::env::temp_dir().join("uk_test_preview_sfx");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let rb_path = tmp_dir.join("test_sfx.rb");
    let script = r#"def draw; cls(0); end
__END__
@SFX :boom
wave:noise freq:220->60 dur:0.25 env:decay

@MUSIC :theme
ch0 wave=square vol=4 T140 L8 O4 c e g > c
ch1 wave=tri vol=6 T140 L4 O3 c g
"#;
    std::fs::write(&rb_path, script).unwrap();

    let boom_png = tmp_dir.join("boom.png");
    preview::cmd_preview_sfx(Some(&rb_path), Some(":boom"), Some(&boom_png), Some(false), false, false, false)
        .unwrap();
    assert!(boom_png.exists());
    let dec = png::Decoder::new(std::fs::File::open(&boom_png).unwrap());
    let reader = dec.read_info().unwrap();
    assert_eq!(reader.info().width, 640);

    let theme_png = tmp_dir.join("theme.png");
    preview::cmd_preview_sfx(Some(&rb_path), Some(":theme"), Some(&theme_png), None, false, false, false).unwrap();
    assert!(theme_png.exists());
    let dec2 = png::Decoder::new(std::fs::File::open(&theme_png).unwrap());
    let reader2 = dec2.read_info().unwrap();
    assert_eq!(reader2.info().width, 640);
    assert!(reader2.info().height > reader.info().height);

    // 3. inline spec headless
    let inline_png = tmp_dir.join("inline.png");
    preview::cmd_preview_sfx(
        None,
        Some("wave:square freq:440->110 dur:0.2"),
        Some(&inline_png),
        Some(false),
        false,
        false,
        false,
    )
    .unwrap();
    assert!(inline_png.exists());

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_music_channel_beats_and_length_mismatch_warning() {
    let sfx_map = std::collections::HashMap::new();

    // 1. チャンネル長が一致するケース (ch0: L8 x 4 = 2 beats, ch1: L4 x 2 = 2 beats @ T140)
    let matched_spec = "
ch0 wave=square vol=4 T140 L8 O4 c e g > c
ch1 wave=tri vol=6 T140 L4 O3 c g
";
    let matched = sound::MusicData::from_spec(matched_spec, &sfx_map);
    let ch0 = matched.channels[0].as_ref().expect("ch0 should be present");
    let ch1 = matched.channels[1].as_ref().expect("ch1 should be present");
    assert!(matched.channels[2].is_none());
    assert!((ch0.beats.unwrap() - 2.0).abs() < 0.01);
    assert!((ch1.beats.unwrap() - 2.0).abs() < 0.01);
    assert!((ch0.duration_sec - ch1.duration_sec).abs() < 0.005);
    assert!(matched.channel_length_mismatch_warning().is_none());

    // 2. チャンネル長がズレているケース (ch0: 4 beats, ch1: 2 beats @ T120)
    let mismatched_spec = "
ch0 wave=square vol=4 T120 L4 O4 c d e f
ch1 wave=tri vol=6 T120 L4 O3 c g
";
    let mismatched = sound::MusicData::from_spec(mismatched_spec, &sfx_map);
    let m_ch0 = mismatched.channels[0].as_ref().unwrap();
    let m_ch1 = mismatched.channels[1].as_ref().unwrap();
    assert!((m_ch0.beats.unwrap() - 4.0).abs() < 0.01);
    assert!((m_ch1.beats.unwrap() - 2.0).abs() < 0.01);
    assert!((m_ch0.duration_sec - 2.0).abs() < 0.01);
    assert!((m_ch1.duration_sec - 1.0).abs() < 0.01);
    let warn = mismatched
        .channel_length_mismatch_warning()
        .expect("should emit length mismatch warning");
    assert!(warn.contains("[WARNING]"));
    assert!(warn.contains("ch0"));
    assert!(warn.contains("ch1"));
}

#[test]
fn test_preview_check_only_empty_skip_and_audio_errors() {
    let tmp_dir = std::env::temp_dir().join("uk_test_preview_check_only");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    // 1. 定義 0 件のスクリプト
    let empty_rb = tmp_dir.join("empty.rb");
    std::fs::write(&empty_rb, "def draw; cls(0); end\n").unwrap();

    // 通常実行ではエラー
    assert!(preview::cmd_preview_spr(&empty_rb, None, None, None, false, false).is_err());
    assert!(preview::cmd_preview_sfx(Some(&empty_rb), None, None, Some(false), false, false, false).is_err());

    // --check-only 指定時は SKIP 扱いで正常終了 (0)
    preview::cmd_preview_spr(&empty_rb, None, None, None, true, true).unwrap();
    preview::cmd_preview_sfx(Some(&empty_rb), None, None, None, false, true, true).unwrap();

    // ターゲット明示で未定義の場合は --check-only でもエラー
    assert!(preview::cmd_preview_spr(&empty_rb, Some(":missing"), None, None, true, true).is_err());
    assert!(preview::cmd_preview_sfx(Some(&empty_rb), Some(":missing"), None, None, false, true, true).is_err());

    // 2. 無音 (@SFX) を含むスクリプト -> --check-only でエラー
    let silent_rb = tmp_dir.join("silent.rb");
    std::fs::write(
        &silent_rb,
        "def draw; cls(0); end\n__END__\n@SFX :mute\nwave:square freq:440 dur:0.2 vol:0.0\n",
    )
    .unwrap();
    let silent_err = preview::cmd_preview_sfx(Some(&silent_rb), None, None, None, false, true, true)
        .unwrap_err();
    assert!(silent_err.contains("silent"));

    // 3. クリッピング (@WAV) を含むスクリプト -> --check-only でエラー
    let clip_wav = sound::pcm_to_wav_bytes(&[32767, -32767, 32767, -32767], sound::SAMPLE_RATE);
    let clip_b64 = crate::encode_base64(&clip_wav);
    let clip_rb = tmp_dir.join("clip.rb");
    std::fs::write(
        &clip_rb,
        format!("def draw; cls(0); end\n__END__\n@WAV :loud\n{}\n", clip_b64),
    )
    .unwrap();
    let clip_err = preview::cmd_preview_sfx(Some(&clip_rb), None, None, None, false, true, true)
        .unwrap_err();
    assert!(clip_err.contains("clipping"));

    // 4. 正常な @SFX + 長さ不一致 @MUSIC -> --check-only では正常終了（WARNING のみでエラーにしない）
    let ok_rb = tmp_dir.join("ok_with_warn.rb");
    std::fs::write(
        &ok_rb,
        r#"def draw; cls(0); end
__END__
@SFX :beep
wave:square freq:440 dur:0.15 vol:0.5 env:decay

@MUSIC :bgm
ch0 wave=square vol=4 T120 L4 O4 c d e f
ch1 wave=tri vol=6 T120 L4 O3 c g
"#,
    )
    .unwrap();
    preview::cmd_preview_sfx(Some(&ok_rb), None, None, None, false, true, true).unwrap();

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_preview_map_multi_and_check_only() {
    let tmp_dir = std::env::temp_dir().join("uk_test_preview_map");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    // 1. 複数 @MAP + 1文字エイリアス + @OBJECTS からの一覧 PNG および単体ターゲット PNG 生成
    let rb_path = tmp_dir.join("maps.rb");
    let script = r#"def draw; cls(0); end
__END__
@SPRITE :wall 8x8
11111111
12222221
12222221
11111111
11111111
12222221
12222221
11111111

@SPRITE :floor 8x8
55555555
56555565
55555555
55555555
55555555
56555565
55555555
55555555

@MAP :stage1
#=:wall .=empty
####
#..#
####

@OBJECTS :stage1
player 12 12
coin 20 12

@MAP :stage2
#=:wall ,=:floor
####
#,,#
#,,#
####

@OBJECTS :stage2
boss 16 16
"#;
    std::fs::write(&rb_path, script).unwrap();

    let all_png = tmp_dir.join("all_maps.png");
    preview::cmd_preview_map(&rb_path, None, Some(&all_png), Some(2), None, false, false).unwrap();
    assert!(all_png.exists());
    let dec_all = png::Decoder::new(std::fs::File::open(&all_png).unwrap());
    let reader_all = dec_all.read_info().unwrap();
    assert!(reader_all.info().width >= 320);
    assert!(reader_all.info().height >= 180);

    let stage1_png = tmp_dir.join("stage1.png");
    preview::cmd_preview_map(&rb_path, Some(":stage1"), Some(&stage1_png), None, None, false, true).unwrap();
    assert!(stage1_png.exists());
    let dec_s1 = png::Decoder::new(std::fs::File::open(&stage1_png).unwrap());
    let reader_s1 = dec_s1.read_info().unwrap();
    assert!(reader_s1.info().height < reader_all.info().height);

    // 正常なマップでの --check-only は成功
    preview::cmd_preview_map(&rb_path, None, None, None, None, true, true).unwrap();
    // 存在しないターゲット指定はエラー
    assert!(preview::cmd_preview_map(&rb_path, Some(":missing"), None, None, None, true, true).is_err());

    // 2. @MAP 0件ファイルは通常実行でエラー、--check-only では SKIP 正常終了
    let empty_rb = tmp_dir.join("empty_map.rb");
    std::fs::write(&empty_rb, "def draw; cls(0); end\n").unwrap();
    assert!(preview::cmd_preview_map(&empty_rb, None, None, None, None, false, true).is_err());
    preview::cmd_preview_map(&empty_rb, None, None, None, None, true, true).unwrap();

    // 3. 未定義タイル ID を含むマップは PNG 生成可能だが --check-only でエラー
    let bad_rb = tmp_dir.join("bad_map.rb");
    std::fs::write(
        &bad_rb,
        r#"def draw; cls(0); end
__END__
@SPRITE 1 8x8
77777777
77777777
77777777
77777777
77777777
77777777
77777777
77777777

@MAP :broken
1 99 1
"#,
    )
    .unwrap();
    let bad_png = tmp_dir.join("broken.png");
    preview::cmd_preview_map(&bad_rb, None, Some(&bad_png), Some(2), None, false, true).unwrap();
    assert!(bad_png.exists());
    let err = preview::cmd_preview_map(&bad_rb, None, None, None, None, true, true).unwrap_err();
    assert!(err.contains("validation failed"));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_btnp_action_buttons_and_raw_keys() {
    let script = r#"
def update
end

def draw
  $b1 = btnp(1)
  $b2 = btnp(2)
  $key_z = btnp(:key_z)
  $key_x = btnp(:key_x)
  $key_a = btnp(:key_a)
  $key_b = btnp(:key_b)
  $key_1 = btnp(:key_1)
  $space = btnp(:space)
  $key_space = btnp(:key_space)
  $enter = btnp(:enter)
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();

    // Frame 1: Z (ButtonId::B1) and X (ButtonId::B2) pressed
    rt.input_state
        .borrow_mut()
        .set_frame_buttons(vec![ButtonId::Key(KeyCode::Z), ButtonId::Key(KeyCode::X)]);
    rt.call_draw_result().unwrap();

    assert_eq!(robject_to_bool(rt.vm.globals.get("$b1").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b2").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$key_z").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$key_x").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$key_a").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$key_b").unwrap()), Some(false));

    // Frame 2: WASD, Space, Enter pressed -> must NOT trigger 1P direction or action 1/2
    rt.input_state.borrow_mut().set_frame_buttons(vec![
        ButtonId::Key(KeyCode::A),
        ButtonId::Key(KeyCode::B),
        ButtonId::Key(KeyCode::Key1),
        ButtonId::Key(KeyCode::Space),
        ButtonId::Key(KeyCode::Enter),
    ]);
    rt.call_draw_result().unwrap();

    assert_eq!(robject_to_bool(rt.vm.globals.get("$b1").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b2").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$key_a").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$key_b").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$key_1").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$space").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$key_space").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$enter").unwrap()), Some(true));
}

#[test]
fn test_btn_btnp_argument_errors() {
    let invalid_calls = [
        "btn()",
        "btnp()",
        "btn(0)",
        "btn(3)",
        "btn(4)",
        "btn(6)",
        "btnp(0)",
        "btn(:a)",
        "btn(:b)",
        "btn(:btn_a)",
        "btn(:z)",
        "btn(\"1\")",
    ];

    for call in invalid_calls {
        let script = format!(
            "def update\n  {}\nend\ndef draw\nend\n",
            call
        );
        let (tail, mrb) = cli::compile_ruby_script_str(&script).unwrap();
        let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();
        let err = rt.call_update_result().expect_err(&format!("{} should raise ArgumentError", call));
        let msg = format!("{:?}", err);
        assert!(msg.contains("ArgumentError"), "{} raised unexpected error: {}", call, msg);
    }
}

#[test]
fn test_1p_ignores_wasd_space_enter() {
    let script = r#"
def update
  $l = btn(:left)
  $r = btn(:right)
  $u = btn(:up)
  $d = btn(:down)
  $b1 = btn(1)
  $b2 = btn(2)
  $kw = btn(:key_w)
  $sp = btn(:space)
  $en = btn(:enter)
end
def draw
end
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();

    rt.input_state.borrow_mut().set_frame_buttons(vec![
        ButtonId::Key(KeyCode::W),
        ButtonId::Key(KeyCode::A),
        ButtonId::Key(KeyCode::S),
        ButtonId::Key(KeyCode::D),
        ButtonId::Key(KeyCode::Space),
        ButtonId::Key(KeyCode::Enter),
    ]);
    rt.call_update_result().unwrap();

    assert_eq!(robject_to_bool(rt.vm.globals.get("$l").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$r").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$u").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$d").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b1").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b2").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$kw").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$sp").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$en").unwrap()), Some(true));
}

#[test]
fn test_single_gamepad_auto_2p_split() {
    // Case 1: 1P keyboard pressed first -> Gamepad 0 becomes player 1
    {
        let script = r#"
def update
end
def draw
  $p0_l = btn(:left, 0)
  $p0_lp = btnp(:left, 0)
  $p0_b1 = btn(1, 0)
  $p1_r = btn(:right, 1)
  $p1_rp = btnp(:right, 1)
  $p1_b1 = btn(1, 1)
end
"#;
        let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
        let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();

        // Frame 1: 1P keyboard Left pressed while 1 gamepad connected
        {
            let mut st = rt.input_state.borrow_mut();
            st.set_frame_buttons(vec![ButtonId::Key(KeyCode::Left)]);
            st.gamepad.borrow_mut().set_frame_masks([0, 0, 0, 0], 1);
        }
        rt.call_draw_result().unwrap();
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p0_l").unwrap()), Some(true));
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p0_lp").unwrap()), Some(true));
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p1_r").unwrap()), Some(false));

        // Frame 2: Gamepad 0 Right + B1 pressed -> goes to player 1
        {
            let mut st = rt.input_state.borrow_mut();
            st.set_frame_buttons(vec![ButtonId::Key(KeyCode::Left)]);
            st.gamepad
                .borrow_mut()
                .set_frame_masks([gamepad::PAD_RIGHT | gamepad::PAD_B1, 0, 0, 0], 1);
        }
        rt.call_draw_result().unwrap();
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p0_l").unwrap()), Some(true));
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p0_lp").unwrap()), Some(false));
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p0_b1").unwrap()), Some(false));
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p1_r").unwrap()), Some(true));
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p1_rp").unwrap()), Some(true));
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p1_b1").unwrap()), Some(true));
    }

    // Case 2: Gamepad 0 pressed first -> 1P keyboard becomes player 1
    {
        let script = r#"
def update
end
def draw
  $p0_b1 = btn(1, 0)
  $p0_l = btn(:left, 0)
  $p1_l = btn(:left, 1)
  $p1_lp = btnp(:left, 1)
end
"#;
        let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
        let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();

        // Frame 1: Gamepad 0 B1 pressed first
        {
            let mut st = rt.input_state.borrow_mut();
            st.set_frame_buttons(vec![]);
            st.gamepad
                .borrow_mut()
                .set_frame_masks([gamepad::PAD_B1, 0, 0, 0], 1);
        }
        rt.call_draw_result().unwrap();
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p0_b1").unwrap()), Some(true));
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p1_l").unwrap()), Some(false));

        // Frame 2: 1P keyboard Left pressed -> goes to player 1
        {
            let mut st = rt.input_state.borrow_mut();
            st.set_frame_buttons(vec![ButtonId::Key(KeyCode::Left)]);
            st.gamepad
                .borrow_mut()
                .set_frame_masks([gamepad::PAD_B1, 0, 0, 0], 1);
        }
        rt.call_draw_result().unwrap();
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p0_b1").unwrap()), Some(true));
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p0_l").unwrap()), Some(false));
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p1_l").unwrap()), Some(true));
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p1_lp").unwrap()), Some(true));
    }

    // Case 3: Single-player game (never calls player >= 1) -> both keyboard and gamepad 0 work on player 0
    {
        let script = r#"
def update
end
def draw
  $p0_l = btn(:left)
  $p0_b1 = btn(1)
end
"#;
        let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
        let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();

        // Frame 1: 1P keyboard Left
        {
            let mut st = rt.input_state.borrow_mut();
            st.set_frame_buttons(vec![ButtonId::Key(KeyCode::Left)]);
            st.gamepad.borrow_mut().set_frame_masks([0, 0, 0, 0], 1);
        }
        rt.call_draw_result().unwrap();
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p0_l").unwrap()), Some(true));

        // Frame 2: Switch to Gamepad 0 B1 -> still works on player 0
        {
            let mut st = rt.input_state.borrow_mut();
            st.set_frame_buttons(vec![]);
            st.gamepad
                .borrow_mut()
                .set_frame_masks([gamepad::PAD_B1, 0, 0, 0], 1);
        }
        rt.call_draw_result().unwrap();
        assert_eq!(robject_to_bool(rt.vm.globals.get("$p0_b1").unwrap()), Some(true));
    }
}

#[test]
fn test_named_maps_and_objects_parsing() {
    let tail = r#"
@SPRITE :wall
11
11

@SPRITE :ice
22
22

@SPRITE :coin
33
33

@MAP 0 0
W = :wall
WW
W.

@OBJECTS
hero 1 1

@MAP :stage1
C = :coin
WC
.Z

@OBJECTS
enemy 0 0 hp=3

@MAP :stage2 2 1
W = :ice
WC

@OBJECTS :stage1
boss 1 1

@MAP :stage1 0 2
WW
"#;
    let (_, _, _, names) = parse_tail_resources_full(tail, None);
    let empty_aliases = HashMap::new();
    let (store, _aliases) = parse_tail_maps_and_objects(tail, &empty_aliases, &names);

    // Order preserved: default, stage1, stage2
    assert_eq!(store.order, vec!["default", "stage1", "stage2"]);

    // Default map
    let def = store.maps.get("default").unwrap().borrow();
    assert_eq!(def.get(0, 0), 1); // :wall -> 1
    assert_eq!(def.get(1, 1), -1); // '.'

    // stage1: initial + appended at y=2 (after stage2 overrode W to :ice=2)
    let st1 = store.maps.get("stage1").unwrap().borrow();
    assert_eq!(st1.get(0, 0), 1);
    assert_eq!(st1.get(1, 0), 3);
    assert_eq!(st1.get(0, 2), 2);
    assert_eq!(st1.get(1, 2), 2);

    // stage2: offset (2, 1), W overridden to :ice (2), C inherited as :coin (3)
    let st2 = store.maps.get("stage2").unwrap().borrow();
    assert_eq!(st2.get(2, 1), 2);
    assert_eq!(st2.get(3, 1), 3);

    // Unresolved token 'Z' at stage1 (1, 1)
    assert!(
        store
            .unresolved_tokens
            .iter()
            .any(|u| u.map_name == "stage1" && u.x == 1 && u.y == 1 && u.token == "Z"),
        "Unresolved token Z should be recorded: {:?}",
        store.unresolved_tokens
    );

    // Objects bound per map
    assert_eq!(store.objects_by_map.get("default").unwrap().len(), 1);
    assert_eq!(store.objects_by_map.get("default").unwrap()[0].obj_type, "hero");
    assert_eq!(store.objects_by_map.get("stage1").unwrap().len(), 2);
    assert_eq!(store.objects_by_map.get("stage1").unwrap()[0].obj_type, "enemy");
    assert_eq!(store.objects_by_map.get("stage1").unwrap()[1].obj_type, "boss");
}

#[test]
fn test_named_maps_ruby_api_and_reset() {
    let script = r#"
$err_use = false
$err_reset = false
$err_draw = false
$err_size = false
$err_find = false
$err_obj = false

# default map checks
$def_size = map_size
$def_t0 = mget(0, 0)
$def_objs = map_objects.size

# switch to :stage1 via map_use
map_use(:stage1)
$s1_size = map_size
$s1_w = mget(0, 0)
$s1_found = mfind(:wall)
$s1_found_alias = mfind("W")
$s1_enemies = map_objects(:enemy).size

# mutate :stage1 and :stage2
mset(0, 0, :coin)
$s1_mut = mget(0, 0)

use_map(:stage2)
$s2_objs = objects(:boss, :stage2).size
mset(0, 0, :wall)
$s2_mut = mget(0, 0)

# map_reset(:stage1) resets only :stage1
map_reset(:stage1)
use_map(:stage1)
$s1_after_reset = mget(0, 0)
use_map(:stage2)
$s2_still_mut = mget(0, 0)

# map_reset(:all) resets all maps
map_reset(:all)
$s2_after_all = mget(0, 0)

# map_use(nil) switches back to :default
map_use(nil)
$back_to_def = mget(0, 0)

# error checks for unknown map names
begin
  map_use(:no_such_map)
rescue ArgumentError
  $err_use = true
end

begin
  map_reset(:no_such_map)
rescue ArgumentError
  $err_reset = true
end

begin
  map(:no_such_map)
rescue ArgumentError
  $err_draw = true
end

begin
  map_size(:no_such_map)
rescue ArgumentError
  $err_size = true
end

begin
  mfind(:wall, :no_such_map)
rescue ArgumentError
  $err_find = true
end

begin
  map_objects(nil, :no_such_map)
rescue ArgumentError
  $err_obj = true
end

def update
end

def draw
  cls
  map(:bg_layer)
  map
end
__END__
@SPRITE :wall
11
11

@SPRITE :coin
22
22

@MAP
W = :wall
C = :coin
WC

@OBJECTS
hero 0 0

@MAP :bg_layer
CC

@MAP :stage1
W.W
.W.
W..

@OBJECTS
enemy 1 1
coin 2 2

@MAP :stage2
C.

@OBJECTS :stage2
boss 0 0
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    rt.call_update_result().unwrap();
    rt.call_draw_result().unwrap();

    assert_eq!(robject_to_i32(rt.vm.globals.get("$def_t0").unwrap()), Some(1));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$def_objs").unwrap()), Some(1));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$s1_w").unwrap()), Some(1));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$s1_enemies").unwrap()), Some(1));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$s1_mut").unwrap()), Some(2));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$s2_objs").unwrap()), Some(1));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$s2_mut").unwrap()), Some(1));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$s1_after_reset").unwrap()), Some(1));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$s2_still_mut").unwrap()), Some(1));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$s2_after_all").unwrap()), Some(2));
    assert_eq!(robject_to_i32(rt.vm.globals.get("$back_to_def").unwrap()), Some(1));

    if let RValue::Array(arr) = &rt.vm.globals.get("$def_size").unwrap().value {
        let b = arr.borrow();
        assert_eq!((robject_to_i32(&b[0]), robject_to_i32(&b[1])), (Some(2), Some(1)));
    } else {
        panic!("expected array for $def_size");
    }
    if let RValue::Array(arr) = &rt.vm.globals.get("$s1_size").unwrap().value {
        let b = arr.borrow();
        assert_eq!((robject_to_i32(&b[0]), robject_to_i32(&b[1])), (Some(3), Some(3)));
    } else {
        panic!("expected array for $s1_size");
    }

    assert_eq!(robject_to_bool(rt.vm.globals.get("$err_use").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$err_reset").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$err_draw").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$err_size").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$err_find").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$err_obj").unwrap()), Some(true));

    // Check mfind result ordering (y asc -> x asc): (0,0), (2,0), (1,1), (0,2)
    let found = rt.vm.globals.get("$s1_found").unwrap();
    if let RValue::Array(arr) = &found.value {
        let coords: Vec<(i32, i32)> = arr
            .borrow()
            .iter()
            .map(|pair| {
                if let RValue::Array(p) = &pair.value {
                    let b = p.borrow();
                    (robject_to_i32(&b[0]).unwrap(), robject_to_i32(&b[1]).unwrap())
                } else {
                    panic!("expected coordinate pair");
                }
            })
            .collect();
        assert_eq!(coords, vec![(0, 0), (2, 0), (1, 1), (0, 2)]);
    } else {
        panic!("expected array from mfind");
    }
}

#[test]
fn test_named_maps_hot_reload_and_restart() {
    let script_v1 = r#"
def setup_stage1
  map_use(:stage1)
  mset(0, 0, :coin)
end
def read_cur
  $cur_val = mget(0, 0)
end
__END__
@SPRITE :wall
11
11
@SPRITE :coin
22
22
@MAP
W = :wall
C = :coin
W.
@MAP :stage1
W.
"#;
    let (tail1, mrb1) = cli::compile_ruby_script_str(script_v1).unwrap();
    let mut rt = GameRuntime::new(&tail1, &mrb1, true).unwrap();
    rt.vm.run().ok();
    // Call setup_stage1 via update-like eval: let's include a script with update
    let script_v1_run = r#"
def update
  if !$did
    $did = true
    map_use(:stage1)
    mset(0, 0, :coin)
  end
  $cur_val = mget(0, 0)
end
__END__
@SPRITE :wall
11
11
@SPRITE :coin
22
22
@MAP
W = :wall
C = :coin
W.
@MAP :stage1
W.
"#;
    let (tail1, mrb1) = cli::compile_ruby_script_str(script_v1_run).unwrap();
    let mut rt = GameRuntime::new(&tail1, &mrb1, true).unwrap();
    rt.call_update_result().unwrap();
    assert_eq!(robject_to_i32(rt.vm.globals.get("$cur_val").unwrap()), Some(2));
    assert_eq!(rt.tilemap_store.borrow().current, "stage1");

    // Hot reload with unchanged @MAP: should preserve current map (:stage1) and mset change (2)
    let script_v2 = script_v1_run.replace("$cur_val = mget(0, 0)", "$cur_val = mget(0, 0)\n  $reloaded = true");
    let (tail2, mrb2) = cli::compile_ruby_script_str(&script_v2).unwrap();
    rt.hot_reload(&tail2, &mrb2).unwrap();
    rt.call_update_result().unwrap();
    assert_eq!(rt.tilemap_store.borrow().current, "stage1");
    assert_eq!(robject_to_i32(rt.vm.globals.get("$cur_val").unwrap()), Some(2));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$reloaded").unwrap()), Some(true));

    // Restart: should reset current map to "default" and reset :stage1 back to initial (:wall = 1)
    rt.restart(&tail2, &mrb2).unwrap();
    assert_eq!(rt.tilemap_store.borrow().current, "default");
    assert_eq!(
        rt.tilemap_store
            .borrow()
            .maps
            .get("stage1")
            .unwrap()
            .borrow()
            .get(0, 0),
        1
    );
}

#[test]
fn test_map_viewport_pre_culling() {
    // 1. Direct unit test of compute_visible_map_range
    let (dx0, dx1, dy0, dy1) = compute_visible_map_range(
        1_000_000,
        1_000_000,
        0,
        0,
        16,
        16.0,
        20_000_000.0,
        20_000_000.0,
        256.0,
        240.0,
    );
    assert_eq!((dx0, dx1, dy0, dy1), (1_000_000, 1_000_000, 1_000_000, 1_000_000));

    let (dx0, dx1, dy0, dy1) = compute_visible_map_range(
        1000, 1000, 0, 0, 16, 16.0, 0.0, 0.0, 256.0, 240.0,
    );
    assert_eq!(dx0, 0);
    assert_eq!(dx1, 16);
    assert_eq!(dy0, 0);
    assert_eq!(dy1, 15);

    // 2. Headless draw with huge cel_w / cel_h and huge camera offset completes fast
    let script = r#"
def update
end
def draw
  cls
  camera(1000000, 1000000)
  map(0, 0, 0, 0, 1000000, 1000000)
end
__END__
@SPRITE :wall
11
11
@MAP
0
"#;
    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    rt.call_draw_result().unwrap();
}


#[test]
fn test_next_numbered_output_path_and_directory_resolution() {
    let tmp_dir = std::env::temp_dir().join(format!("uk_test_numbered_out_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    // 1. _001 -> _002 -> _003 衝突回避
    let p1 = preview::next_numbered_output_path(&tmp_dir, "game_sprites", "png");
    assert_eq!(p1, tmp_dir.join("game_sprites_001.png"));
    std::fs::write(&p1, b"dummy1").unwrap();

    let p2 = preview::next_numbered_output_path(&tmp_dir, "game_sprites", ".png");
    assert_eq!(p2, tmp_dir.join("game_sprites_002.png"));
    std::fs::write(&p2, b"dummy2").unwrap();

    let p3 = preview::next_numbered_output_path(&tmp_dir, "game_sprites", "png");
    assert_eq!(p3, tmp_dir.join("game_sprites_003.png"));

    // 2. ディレクトリ指定（既存ディレクトリ & 末尾スラッシュ）と明示ファイルパスの切り替え
    let from_existing_dir =
        preview::resolve_output_path(Some(&tmp_dir), std::path::Path::new("screenshots"), "game_sprites", "png");
    assert_eq!(from_existing_dir, tmp_dir.join("game_sprites_003.png"));

    let sub_slash = format!("{}/sub_out/", tmp_dir.display());
    let from_slash_dir = preview::resolve_output_path(
        Some(std::path::Path::new(&sub_slash)),
        std::path::Path::new("screenshots"),
        "game_map",
        "png",
    );
    assert!(
        from_slash_dir
            .to_string_lossy()
            .replace('\\', "/")
            .ends_with("/sub_out/game_map_001.png")
    );

    let explicit_file = tmp_dir.join("explicit_check.png");
    let resolved_explicit = preview::resolve_output_path(
        Some(&explicit_file),
        std::path::Path::new("screenshots"),
        "game_map",
        "png",
    );
    assert_eq!(resolved_explicit, explicit_file);

    // 3. ソース・リソースファイル拡張子への上書き拒否ガード
    for ext in ["rb", "spr", "map", "sfx", "res", "txt"] {
        let bad_target = tmp_dir.join(format!("precious.{}", ext));
        assert!(preview::write_rgba_png(&bad_target, &[0u8; 16], 2, 2).is_err());
        assert!(preview::write_wav_file(&bad_target, b"RIFF").is_err());
        assert!(!bad_target.exists());
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_cli_omitted_output_and_source_overwrite_guard() {
    // 1. `uk spr -s game.rb` -> game.rb を出力先にせずスクリプトパスとして解釈、出力は Auto
    let spr_guard =
        cli::parse_cli_args(["uk", "spr", "-s", "game.rb"].map(String::from)).unwrap();
    assert!(!spr_guard.is_live_preview());
    assert_eq!(
        spr_guard,
        cli::CliAction::PreviewSpr {
            script_path: std::path::PathBuf::from("game.rb"),
            target: None,
            output: Some(cli::OutputTarget::Auto),
            scale: None,
            check_only: false,
            quiet: false,
        }
    );

    // 2. `uk spr -s game.rb :item` および `uk spr -s :item`
    let spr_guard_target =
        cli::parse_cli_args(["uk", "spr", "-s", "game.rb", ":item"].map(String::from)).unwrap();
    assert_eq!(
        spr_guard_target,
        cli::CliAction::PreviewSpr {
            script_path: std::path::PathBuf::from("game.rb"),
            target: Some(":item".to_string()),
            output: Some(cli::OutputTarget::Auto),
            scale: None,
            check_only: false,
            quiet: false,
        }
    );
    let spr_sym_guard =
        cli::parse_cli_args(["uk", "preview", "spr", "-s", ":item"].map(String::from)).unwrap();
    assert_eq!(
        spr_sym_guard,
        cli::CliAction::PreviewSpr {
            script_path: std::path::PathBuf::from("game.rb"),
            target: Some(":item".to_string()),
            output: Some(cli::OutputTarget::Auto),
            scale: None,
            check_only: false,
            quiet: false,
        }
    );

    // 3. `uk map -s stage.map :stage1`
    let map_guard =
        cli::parse_cli_args(["uk", "map", "-s", "stage.map", ":stage1"].map(String::from)).unwrap();
    assert!(!map_guard.is_live_preview());
    assert_eq!(
        map_guard,
        cli::CliAction::PreviewMap {
            script_path: std::path::PathBuf::from("stage.map"),
            target: Some(":stage1".to_string()),
            output: Some(cli::OutputTarget::Auto),
            scale: None,
            grid: None,
            check_only: false,
            quiet: false,
        }
    );

    // 4. `uk sfx --wav :bgm` / `uk sfx --wav game.rb :bgm` / インライン音色
    let sfx_wav_sym =
        cli::parse_cli_args(["uk", "sfx", "--wav", ":bgm"].map(String::from)).unwrap();
    assert!(!sfx_wav_sym.is_live_preview());
    assert_eq!(
        sfx_wav_sym,
        cli::CliAction::PreviewSfx {
            script_path: None,
            target: Some(":bgm".to_string()),
            output: None,
            wav_output: Some(cli::OutputTarget::Auto),
            play: None,
            watch: false,
            check_only: false,
            quiet: false,
        }
    );

    let sfx_wav_rb =
        cli::parse_cli_args(["uk", "sfx", "--wav", "game.rb", ":bgm"].map(String::from)).unwrap();
    assert_eq!(
        sfx_wav_rb,
        cli::CliAction::PreviewSfx {
            script_path: Some(std::path::PathBuf::from("game.rb")),
            target: Some(":bgm".to_string()),
            output: None,
            wav_output: Some(cli::OutputTarget::Auto),
            play: None,
            watch: false,
            check_only: false,
            quiet: false,
        }
    );

    let sfx_wav_inline = cli::parse_cli_args(
        ["uk", "sfx", "--wav", "wave:square freq:440 dur:0.2"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        sfx_wav_inline,
        cli::CliAction::PreviewSfx {
            script_path: None,
            target: Some("wave:square freq:440 dur:0.2".to_string()),
            output: None,
            wav_output: Some(cli::OutputTarget::Auto),
            play: None,
            watch: false,
            check_only: false,
            quiet: false,
        }
    );

    // 5. `-s` / `-o` に `.wav` 拡張子が渡された場合は WAV 書き出しとして扱う
    let sfx_dash_s_wav = cli::parse_cli_args(
        ["uk", "sfx", "game.rb", ":bgm", "-s", "tmp/bgm_check.wav"].map(String::from),
    )
    .unwrap();
    assert!(!sfx_dash_s_wav.is_live_preview());
    assert_eq!(
        sfx_dash_s_wav,
        cli::CliAction::PreviewSfx {
            script_path: Some(std::path::PathBuf::from("game.rb")),
            target: Some(":bgm".to_string()),
            output: None,
            wav_output: Some(cli::OutputTarget::Path(std::path::PathBuf::from(
                "tmp/bgm_check.wav"
            ))),
            play: None,
            watch: false,
            check_only: false,
            quiet: false,
        }
    );
}

#[test]
fn test_preview_sfx_wav_single_inline_and_batch_export() {
    let tmp_dir = std::env::temp_dir().join(format!("uk_test_wav_export_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let rb_path = tmp_dir.join("demo_sfx.rb");
    let script = r#"def draw; cls(0); end
__END__
@SPRITE :wall 4x4
1111
1221
1221
1111

@MAP :stage1
#=:wall
##
##

@SFX :boom
wave:noise freq:220->60 dur:0.2 env:decay

@SFX :coin
wave:square freq:880->1320 dur:0.15 env:decay

@MUSIC :theme
ch0 wave=square vol=4 T140 L8 O4 c e g > c
ch1 wave=tri vol=6 T140 L4 O3 c g
"#;
    std::fs::write(&rb_path, script).unwrap();

    let out_dir = tmp_dir.join("exports");
    std::fs::create_dir_all(&out_dir).unwrap();
    let dir_target = cli::OutputTarget::Path(out_dir.clone());

    // 1. 単体ターゲット WAV 自動連番出力 (:boom -> _001.wav, 2回目は _002.wav)
    let w1 = preview::cmd_preview_sfx_full(
        Some(&rb_path),
        Some(":boom"),
        None,
        Some(&dir_target),
        Some(false),
        false,
        false,
        true,
    )
    .unwrap();
    assert_eq!(w1, vec![out_dir.join("demo_sfx_boom_001.wav")]);
    let bytes1 = std::fs::read(&w1[0]).unwrap();
    assert!(bytes1.len() > 44);
    assert_eq!(&bytes1[0..4], b"RIFF");
    assert_eq!(&bytes1[8..12], b"WAVE");

    let w2 = preview::cmd_preview_sfx_full(
        Some(&rb_path),
        Some(":boom"),
        None,
        Some(&dir_target),
        Some(false),
        false,
        false,
        true,
    )
    .unwrap();
    assert_eq!(w2, vec![out_dir.join("demo_sfx_boom_002.wav")]);
    assert!(w1[0].exists() && w2[0].exists());

    // 2. インライン音色 WAV 自動連番出力 (sfx_inline_001.wav)
    let w_inline = preview::cmd_preview_sfx_full(
        None,
        Some("wave:square freq:440->220 dur:0.1"),
        None,
        Some(&dir_target),
        Some(false),
        false,
        false,
        true,
    )
    .unwrap();
    assert_eq!(w_inline, vec![out_dir.join("sfx_inline_001.wav")]);
    assert_eq!(&std::fs::read(&w_inline[0]).unwrap()[0..4], b"RIFF");

    // 3. ターゲット未指定の一括 WAV 連番出力 (:boom -> _003.wav, :coin -> _001.wav, :theme -> _001.wav)
    let batch_dir = tmp_dir.join("batch_wavs");
    std::fs::create_dir_all(&batch_dir).unwrap();
    let batch_target = cli::OutputTarget::Path(batch_dir.clone());
    let w_batch = preview::cmd_preview_sfx_full(
        Some(&rb_path),
        None,
        None,
        Some(&batch_target),
        Some(false),
        false,
        false,
        true,
    )
    .unwrap();
    assert_eq!(w_batch.len(), 3);
    assert!(batch_dir.join("demo_sfx_boom_001.wav").exists());
    assert!(batch_dir.join("demo_sfx_coin_001.wav").exists());
    assert!(batch_dir.join("demo_sfx_theme_001.wav").exists());

    // 4. spr / map のディレクトリ指定時連番 PNG 保存も検証
    preview::cmd_preview_spr(&rb_path, None, Some(&out_dir), None, false, true).unwrap();
    preview::cmd_preview_spr(&rb_path, None, Some(&out_dir), None, false, true).unwrap();
    assert!(out_dir.join("demo_sfx_sprites_001.png").exists());
    assert!(out_dir.join("demo_sfx_sprites_002.png").exists());

    preview::cmd_preview_map(&rb_path, None, Some(&out_dir), None, None, false, true).unwrap();
    preview::cmd_preview_map(&rb_path, Some(":stage1"), Some(&out_dir), None, None, false, true).unwrap();
    assert!(out_dir.join("demo_sfx_map_001.png").exists());
    assert!(out_dir.join("demo_sfx_stage1_001.png").exists());

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_live_sfx_hot_reload_changed_detection() {
    let tmp_dir = std::env::temp_dir().join(format!("uk_test_sfx_diff_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let rb_path = tmp_dir.join("live_sfx.rb");
    let v1 = r#"def draw; cls(0); end
__END__
@SFX :jump
wave:square freq:300->600 dur:0.15

@MUSIC :bgm
ch0 wave=square vol=4 T120 L4 O4 c e g c
"#;
    std::fs::write(&rb_path, v1).unwrap();
    let (entries_v1, warn1) = preview::resolve_sound_preview_entries(Some(&rb_path), None).unwrap();
    assert!(warn1.is_none());
    assert_eq!(entries_v1.len(), 2);

    // 変更なし -> 自動再生対象なし
    let (changed_same, idx_same) = preview::detect_changed_sound_entries(&entries_v1, &entries_v1);
    assert!(changed_same.is_empty());
    assert_eq!(idx_same, None);

    // @SFX :jump のみ変更 -> :jump が自動選択される
    let v2 = v1.replace("freq:300->600", "freq:400->900");
    std::fs::write(&rb_path, &v2).unwrap();
    let (entries_v2, _) = preview::resolve_sound_preview_entries(Some(&rb_path), None).unwrap();
    let (changed_v2, idx_v2) = preview::detect_changed_sound_entries(&entries_v1, &entries_v2);
    assert!(changed_v2.contains("sfx:::jump"));
    assert_eq!(entries_v2[idx_v2.unwrap()].label, ":jump");

    // @SFX と @MUSIC の両方が変更された場合 -> @MUSIC が優先される
    let v3 = r#"def draw; cls(0); end
__END__
@SFX :jump
wave:saw freq:500->1000 dur:0.2

@MUSIC :bgm
ch0 wave=square vol=5 T150 L8 O4 c d e f g a b > c
"#;
    std::fs::write(&rb_path, v3).unwrap();
    let (entries_v3, _) = preview::resolve_sound_preview_entries(Some(&rb_path), None).unwrap();
    let (changed_v3, idx_v3) = preview::detect_changed_sound_entries(&entries_v2, &entries_v3);
    assert_eq!(changed_v3.len(), 2);
    assert!(entries_v3[idx_v3.unwrap()].is_music);
    assert_eq!(entries_v3[idx_v3.unwrap()].label, ":bgm");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_nil_and_symbol_extensions() {
    let script = r#"
$nil_i = (nil.to_i == 0)
$nil_f = (nil.to_f == 0.0)
$nil_a = (nil.to_a == [])
$nil_h = (nil.to_h == {})
$missing_i = ({}[:missing].to_i == 0)
$sym_to_sym = (:knight.to_sym == :knight)
$sym_intern = (:knight.intern == :knight)
$str_to_sym = ("knight_#{1}".to_sym == :knight_1)

def update
end

def draw
  cls(0)
end
"#;

    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let mut rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    rt.call_update_result().unwrap();
    rt.call_draw_result().unwrap();

    assert_eq!(robject_to_bool(rt.vm.globals.get("$nil_i").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$nil_f").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$nil_a").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$nil_h").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$missing_i").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$sym_to_sym").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$sym_intern").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$str_to_sym").unwrap()), Some(true));
}

#[test]
fn test_phase5_5_step1_cli_arg_parsing() {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    // 1. `uk run` with `-a` / `--arg` (including `=val` omitted -> "1", `--arg=k=v`) and positional `key=val`
    let act_run = cli::parse_cli_args(
        [
            "uk",
            "run",
            "game.rb",
            "stage=2",
            "--arg",
            "god",
            "-a",
            "stage=4",
            "--arg=scene=boss",
            "-a=debug",
        ]
        .map(String::from),
    )
    .unwrap();
    let mut expected_map = BTreeMap::new();
    expected_map.insert("stage".to_string(), "4".to_string());
    expected_map.insert("god".to_string(), "1".to_string());
    expected_map.insert("scene".to_string(), "boss".to_string());
    expected_map.insert("debug".to_string(), "1".to_string());
    assert_eq!(
        act_run,
        cli::CliAction::Run {
            script_path: PathBuf::from("game.rb"),
            script_args: vec!["stage=2".to_string()],
            named_args: expected_map,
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
        }
    );

    // 2. `uk run` with `-s` auto-numbered screenshot followed directly by positional `stage=4`
    let act_run_auto_shot = cli::parse_cli_args(
        ["uk", "run", "game.rb", "-s", "stage=4", "god=1"].map(String::from),
    )
    .unwrap();
    let mut expected_shot_map = BTreeMap::new();
    expected_shot_map.insert("stage".to_string(), "4".to_string());
    expected_shot_map.insert("god".to_string(), "1".to_string());
    assert_eq!(
        act_run_auto_shot,
        cli::CliAction::Run {
            script_path: PathBuf::from("game.rb"),
            script_args: vec!["stage=4".to_string(), "god=1".to_string()],
            named_args: expected_shot_map.clone(),
            screenshot_output: Some(cli::OutputTarget::Auto),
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
        }
    );

    // 3. `uk run` with omitted script_path (`uk run stage=4 god=1`)
    let act_run_default_script =
        cli::parse_cli_args(["uk", "run", "stage=4", "god=1"].map(String::from)).unwrap();
    assert_eq!(
        act_run_default_script,
        cli::CliAction::Run {
            script_path: PathBuf::from("game.rb"),
            script_args: vec!["stage=4".to_string(), "god=1".to_string()],
            named_args: expected_shot_map.clone(),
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
        }
    );

    // 4. `uk check` with `--arg`, `-a`, and positional `key=val`
    let act_check = cli::parse_cli_args(
        [
            "uk",
            "check",
            "game.rb",
            "stage=4",
            "-a",
            "god",
            "--arg",
            "hp=99",
            "-f",
            "30",
        ]
        .map(String::from),
    )
    .unwrap();
    let mut expected_check_map = BTreeMap::new();
    expected_check_map.insert("stage".to_string(), "4".to_string());
    expected_check_map.insert("god".to_string(), "1".to_string());
    expected_check_map.insert("hp".to_string(), "99".to_string());
    assert_eq!(
        act_check,
        cli::CliAction::Check {
            script_path: PathBuf::from("game.rb"),
            script_args: vec!["stage=4".to_string()],
            named_args: expected_check_map,
            frames: 30,
            gacha: false,
            strict: false,
            stats: false,
            no_draw: false,
            quiet: false,
            inputs_path: None,
            seed: None,
            seeds: None,
            jobs: None,
            trace_output: None,
            trace_vars: Vec::new(),
            stop_on_event: Vec::new(),
        }
    );

    // 5. `uk check` with omitted script_path (`uk check stage=3`)
    let act_check_default =
        cli::parse_cli_args(["uk", "check", "stage=3"].map(String::from)).unwrap();
    let mut expected_check_def = BTreeMap::new();
    expected_check_def.insert("stage".to_string(), "3".to_string());
    assert_eq!(
        act_check_default,
        cli::CliAction::Check {
            script_path: PathBuf::from("game.rb"),
            script_args: vec!["stage=3".to_string()],
            named_args: expected_check_def,
            frames: 60,
            gacha: false,
            strict: false,
            stats: false,
            no_draw: false,
            quiet: false,
            inputs_path: None,
            seed: None,
            seeds: None,
            jobs: None,
            trace_output: None,
            trace_vars: Vec::new(),
            stop_on_event: Vec::new(),
        }
    );

    // 6. Error cases
    assert!(cli::parse_cli_args(["uk", "run", "game.rb", "--arg"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "run", "game.rb", "-a", "=4"].map(String::from)).is_err());
    assert!(
        cli::parse_cli_args(["uk", "run", "game.rb", "--arg", "-g"].map(String::from)).is_err()
    );
    assert!(cli::parse_cli_args(["uk", "check", "game.rb", "--arg"].map(String::from)).is_err());
    assert!(
        cli::parse_cli_args(["uk", "check", "game.rb", "not_a_kv_arg"].map(String::from)).is_err()
    );
}

#[test]
fn test_phase5_5_step1_ruby_arg_args_env_and_reload() {
    use std::collections::BTreeMap;

    let script = r#"
$stage_sym = arg(:stage, 1)
$stage_str = arg("stage", 1)
$missing_int = arg(:missing_int, 7)
$bad_int = arg(:bad_int, 42)
$neg_int = arg(:neg_int, 0)
$underscore_int = arg(:underscore_int, 0)

$speed = arg(:speed, 1.0)
$bad_float = arg(:bad_float, 2.5)
$missing_float = arg(:missing_float, 0.75)

$scene_plain = arg(:scene, :title)
$scene_colon = arg(:scene2, :title)
$scene_empty = arg(:empty_val, :title)
$scene_missing = arg(:missing_sym, :opening)

$b_1 = arg(:b_1, false)
$b_true = arg(:b_true, false)
$b_yes = arg(:b_yes, false)
$b_on = arg(:b_on, false)
$b_0 = arg(:b_0, true)
$b_false = arg(:b_false, true)
$b_no = arg(:b_no, true)
$b_off = arg(:b_off, true)
$b_empty = arg(:empty_val, true)
$b_unknown = arg(:b_unknown, true)
$b_missing = arg(:b_missing, false)

$str_with_def = arg(:player, "guest")
$str_missing_def = arg(:missing_str, "guest")
$nil_def_present = arg(:player)
$nil_def_missing = arg(:missing_nil)

$args_is_hash = ARGS.is_a?(Hash)
$args_stage = ARGS[:stage]
$args_god = ARGS[:god]
$args_has_stage = ARGS.has_key?(:stage)
$argv0 = ARGV[0]
$gargv0 = $ARGV[0]

$err_no_args = false
begin
  arg()
rescue ArgumentError
  $err_no_args = true
end

$err_too_many = false
begin
  arg(:stage, 1, 2)
rescue ArgumentError
  $err_too_many = true
end

$err_bad_key = false
begin
  arg(123, 1)
rescue ArgumentError
  $err_bad_key = true
end

def update
  $upd_stage = arg(:stage, 1)
  $upd_god = arg(:god, false)
end

def draw
  cls(0)
end
"#;

    let (tail, mrb) = cli::compile_ruby_script_str(script).unwrap();
    let script_args = vec!["stage=4".to_string()];
    let mut named = BTreeMap::new();
    named.insert("stage".to_string(), "4".to_string());
    named.insert("god".to_string(), "1".to_string());
    named.insert("bad_int".to_string(), "abc".to_string());
    named.insert("neg_int".to_string(), "-15".to_string());
    named.insert("underscore_int".to_string(), "1_200".to_string());
    named.insert("speed".to_string(), "3.25".to_string());
    named.insert("bad_float".to_string(), "not_a_float".to_string());
    named.insert("scene".to_string(), "boss".to_string());
    named.insert("scene2".to_string(), ":ending".to_string());
    named.insert("empty_val".to_string(), "".to_string());
    named.insert("b_1".to_string(), "1".to_string());
    named.insert("b_true".to_string(), "TRUE".to_string());
    named.insert("b_yes".to_string(), "Yes".to_string());
    named.insert("b_on".to_string(), "on".to_string());
    named.insert("b_0".to_string(), "0".to_string());
    named.insert("b_false".to_string(), "FALSE".to_string());
    named.insert("b_no".to_string(), "no".to_string());
    named.insert("b_off".to_string(), "OFF".to_string());
    named.insert("b_unknown".to_string(), "maybe".to_string());
    named.insert("player".to_string(), "alice".to_string());

    let mut rt =
        GameRuntime::new_with_named_args(&tail, &mrb, true, &script_args, &named, None, false)
            .unwrap();
    rt.call_update_result().unwrap();
    rt.call_draw_result().unwrap();

    // Integer conversions
    assert_eq!(rt.vm.globals.get("$stage_sym").unwrap().as_ref(), &RObject::integer(4));
    assert_eq!(rt.vm.globals.get("$stage_str").unwrap().as_ref(), &RObject::integer(4));
    assert_eq!(rt.vm.globals.get("$missing_int").unwrap().as_ref(), &RObject::integer(7));
    assert_eq!(rt.vm.globals.get("$bad_int").unwrap().as_ref(), &RObject::integer(42));
    assert_eq!(rt.vm.globals.get("$neg_int").unwrap().as_ref(), &RObject::integer(-15));
    assert_eq!(rt.vm.globals.get("$underscore_int").unwrap().as_ref(), &RObject::integer(1200));

    // Float conversions
    assert_eq!(rt.vm.globals.get("$speed").unwrap().as_ref(), &RObject::float(3.25));
    assert_eq!(rt.vm.globals.get("$bad_float").unwrap().as_ref(), &RObject::float(2.5));
    assert_eq!(rt.vm.globals.get("$missing_float").unwrap().as_ref(), &RObject::float(0.75));

    // Symbol conversions
    assert_eq!(rt.vm.globals.get("$scene_plain").unwrap().as_ref(), &RObject::symbol("boss".into()));
    assert_eq!(rt.vm.globals.get("$scene_colon").unwrap().as_ref(), &RObject::symbol("ending".into()));
    assert_eq!(rt.vm.globals.get("$scene_empty").unwrap().as_ref(), &RObject::symbol("title".into()));
    assert_eq!(rt.vm.globals.get("$scene_missing").unwrap().as_ref(), &RObject::symbol("opening".into()));

    // Boolean conversions
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b_1").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b_true").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b_yes").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b_on").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b_0").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b_false").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b_no").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b_off").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b_empty").unwrap()), Some(false));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b_unknown").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$b_missing").unwrap()), Some(false));

    // String / nil conversions
    let as_str = |name: &str, rt: &GameRuntime| -> String {
        rt.vm.globals.get(name).unwrap().as_ref().try_into().unwrap()
    };
    assert_eq!(as_str("$str_with_def", &rt), "alice");
    assert_eq!(as_str("$str_missing_def", &rt), "guest");
    assert_eq!(as_str("$nil_def_present", &rt), "alice");
    assert!(matches!(rt.vm.globals.get("$nil_def_missing").unwrap().value, RValue::Nil));

    // ARGS, ARGV
    assert_eq!(robject_to_bool(rt.vm.globals.get("$args_is_hash").unwrap()), Some(true));
    assert_eq!(as_str("$args_stage", &rt), "4");
    assert_eq!(as_str("$args_god", &rt), "1");
    assert_eq!(robject_to_bool(rt.vm.globals.get("$args_has_stage").unwrap()), Some(true));
    assert_eq!(as_str("$argv0", &rt), "stage=4");
    assert_eq!(as_str("$gargv0", &rt), "stage=4");

    // ArgumentError validations
    assert_eq!(robject_to_bool(rt.vm.globals.get("$err_no_args").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$err_too_many").unwrap()), Some(true));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$err_bad_key").unwrap()), Some(true));

    // Update frame access
    assert_eq!(rt.vm.globals.get("$upd_stage").unwrap().as_ref(), &RObject::integer(4));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$upd_god").unwrap()), Some(true));

    // Hot-reload preserves arg(), ARGS, ARGV
    let reloaded_script = r#"
def update
  $reloaded_stage = arg(:stage, 1)
  $reloaded_scene = arg(:scene, :title)
  $reloaded_args_god = ARGS[:god]
  $reloaded_argv0 = ARGV[0]
end
def draw
  cls(0)
end
"#;
    let (tail2, mrb2) = cli::compile_ruby_script_str(reloaded_script).unwrap();
    rt.hot_reload(&tail2, &mrb2).unwrap();
    rt.call_update_result().unwrap();
    assert_eq!(rt.vm.globals.get("$reloaded_stage").unwrap().as_ref(), &RObject::integer(4));
    assert_eq!(rt.vm.globals.get("$reloaded_scene").unwrap().as_ref(), &RObject::symbol("boss".into()));
    assert_eq!(as_str("$reloaded_args_god", &rt), "1");
    assert_eq!(as_str("$reloaded_argv0", &rt), "stage=4");

    // Restart preserves arg(), ARGS, ARGV even at top-level
    let restarted_script = r#"
$boot_stage = arg(:stage, 1)
$boot_god = arg(:god, false)
$boot_args_player = ARGS[:player]
def update
end
def draw
end
"#;
    let (tail3, mrb3) = cli::compile_ruby_script_str(restarted_script).unwrap();
    rt.restart(&tail3, &mrb3).unwrap();
    assert_eq!(rt.vm.globals.get("$boot_stage").unwrap().as_ref(), &RObject::integer(4));
    assert_eq!(robject_to_bool(rt.vm.globals.get("$boot_god").unwrap()), Some(true));
    assert_eq!(as_str("$boot_args_player", &rt), "alice");

    // Headless file verification (`uk check` path) with args
    let temp_dir = std::env::temp_dir().join(format!("uk_step1_check_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let check_script_path = temp_dir.join("stage_jump.rb");
    std::fs::write(
        &check_script_path,
        r#"
$st = arg(:stage, 1)
$god = arg(:god, false)
raise "expected stage 4" unless $st == 4
raise "expected god true" unless $god == true
raise "expected ARGV[0]" unless ARGV[0] == "stage=4"

def update
  raise "lost arg in update" unless arg(:stage, 1) == 4
end

def draw
  cls(0)
end
"#,
    )
    .unwrap();

    let mut check_named = BTreeMap::new();
    check_named.insert("stage".to_string(), "4".to_string());
    check_named.insert("god".to_string(), "1".to_string());
    verify_ruby_script_file_headless_with_args(
        &check_script_path,
        10,
        false,
        &["stage=4".to_string()],
        &check_named,
    )
    .expect("uk check with stage=4 and --arg god should succeed");

    // Without args, stage defaults to 1 so the assertion fails as expected
    assert!(verify_ruby_script_file_headless(&check_script_path, 5, false).is_err());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_phase5_5_step2_cli_strict_and_check_warnings() {
    use std::collections::BTreeMap;

    // 1. CLI parsing for --strict
    let act_strict = cli::parse_cli_args(
        ["uk", "check", "game.rb", "--strict", "-g", "--frames", "10"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        act_strict,
        cli::CliAction::Check {
            script_path: PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: BTreeMap::new(),
            frames: 10,
            gacha: true,
            strict: true,
            stats: false,
            no_draw: false,
            quiet: false,
            inputs_path: None,
            seed: None,
            seeds: None,
            jobs: None,
            trace_output: None,
            trace_vars: Vec::new(),
            stop_on_event: Vec::new(),
        }
    );
    assert!(cli::parse_cli_args(["uk", "run", "game.rb", "--strict"].map(String::from)).is_err());

    // 2. print_text overflow warnings (HUD, clip, align, deduplication, world-camera exclusion)
    let overflow_script = r#"
config(width: 128, height: 128)
$frame = 0
def update
  $frame += 1
end

def draw
  cls(0)
  # Fits cleanly in screen (no warning)
  print_text("OK", 0, 0, 7)
  # Alpha 0 is not drawn (no warning)
  print_text("INVISIBLE", 120, 0, 7, 8, 0.0)
  # Exceeds right edge of 128px screen every frame (should deduplicate to 1 warning)
  print_text("OVERFLOW", 100, 10, 7)
  # Exceeds clip rect even when camera is non-zero
  camera(20, 20)
  print_text("WORLD_TEXT_OK", 200, 200, 7)
  clip(10, 10, 30, 20)
  print_text("CLIP_OUT", 20, 12, 7)
  clip()
  camera()
end
"#;
    let warnings = verify_ruby_script_headless_with_warnings(overflow_script, 15, false)
        .expect("headless check should succeed with warnings");
    assert_eq!(
        warnings.len(),
        2,
        "Expected 2 deduplicated overflow warnings, got: {:?}",
        warnings
    );
    assert!(
        warnings[0].contains("[WARNING] print_text overflow:")
            && warnings[0].contains("\"OVERFLOW\"")
            && warnings[0].contains("screen (128x128)")
            && warnings[0].contains("right +"),
        "Unexpected screen overflow warning: {}",
        warnings[0]
    );
    assert!(
        warnings[1].contains("[WARNING] print_text overflow:")
            && warnings[1].contains("\"CLIP_OUT\"")
            && warnings[1].contains("clip (10, 10, 30x20)")
            && warnings[1].contains("right +"),
        "Unexpected clip overflow warning: {}",
        warnings[1]
    );

    // 3. Unused @SPRITE :name and @OBJECTS type warnings
    let resource_script = r#"
# Comment mentioning :unused_spr and :unused_obj should NOT count as usage
$idx = 0
def update
  $idx = 0
end

def draw
  cls(0)
  spr(:hero, 10, 10)
  spr("dyn_#{$idx}", 30, 10)
  objs = map_objects(:slime)
  # numeric ID sprite (should never warn)
  spr(0, 50, 10)
end

__END__
@SPRITE 0 2x2
77
77

@SPRITE :hero 2x2
88
88

@SPRITE :wall 2x2
55
55

@SPRITE :dyn_0 2x2
AA
AA

@SPRITE :unused_spr 2x2
99
99

@MAP
W = :wall
W.
..

@OBJECTS
slime 10 10
unused_obj 20 20
"#;
    let res_warnings = verify_ruby_script_headless_with_warnings(resource_script, 5, false)
        .expect("resource check should succeed");
    assert_eq!(
        res_warnings.len(),
        2,
        "Expected 2 unused resource warnings, got: {:?}",
        res_warnings
    );
    assert!(
        res_warnings
            .iter()
            .any(|w| w.contains("[WARNING] Unused @SPRITE :unused_spr")),
        "Missing unused sprite warning in {:?}",
        res_warnings
    );
    assert!(
        res_warnings
            .iter()
            .any(|w| w.contains("[WARNING] Unused @OBJECTS type :unused_obj")),
        "Missing unused object warning in {:?}",
        res_warnings
    );

    // 4. Clean script produces zero warnings
    let clean_script = r#"
def update; end
def draw
  cls(0)
  print_text("HI", 4, 4, 7)
  spr(:hero, 16, 16)
end
__END__
@SPRITE :hero 2x2
77
77
"#;
    let clean_warnings = verify_ruby_script_headless_with_warnings(clean_script, 5, false)
        .expect("clean script should succeed");
    assert!(clean_warnings.is_empty(), "Expected no warnings, got: {:?}", clean_warnings);
}

#[test]
fn test_phase5_5_step3_cli_strip_and_filmstrip_png() {
    use std::collections::BTreeMap;

    // 1. CLI parsing: omitted path (`--strip`), default frames=120, step=15
    let act_auto = cli::parse_cli_args(["uk", "run", "--strip", "game.rb"].map(String::from)).unwrap();
    assert_eq!(
        act_auto,
        cli::CliAction::Run {
            script_path: PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: BTreeMap::new(),
            screenshot_output: Some(cli::OutputTarget::Auto),
            screenshot_gif: false,
            screenshot_strip: true,
            screenshot_frames: 120,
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
        }
    );

    // 2. CLI parsing: explicit path + --frames start..end + --step
    let act_range = cli::parse_cli_args(
        [
            "uk",
            "run",
            "game.rb",
            "--strip",
            "tmp/strip",
            "--frames",
            "60..240",
            "--step",
            "15",
            "stage=2",
        ]
        .map(String::from),
    )
    .unwrap();
    let mut expected_map = BTreeMap::new();
    expected_map.insert("stage".to_string(), "2".to_string());
    assert_eq!(
        act_range,
        cli::CliAction::Run {
            script_path: PathBuf::from("game.rb"),
            script_args: vec!["stage=2".to_string()],
            named_args: expected_map,
            screenshot_output: Some(cli::OutputTarget::Path(PathBuf::from("tmp/strip.png"))),
            screenshot_gif: false,
            screenshot_strip: true,
            screenshot_frames: 181,
            start_frame: 60,
            strip_step: 15,
            gacha: false,
            inputs_path: None,
            record_output: None,
            seed: None,
            trace_output: None,
            trace_vars: Vec::new(),
            capture_on: Vec::new(),
            capture_pad: 2,
        }
    );

    // 3. CLI parsing: --frames count + --start-frame + --step
    let act_count = cli::parse_cli_args(
        [
            "uk",
            "run",
            "game.rb",
            "--strip",
            "out.png",
            "-f",
            "30",
            "--start-frame",
            "10",
            "--step",
            "5",
        ]
        .map(String::from),
    )
    .unwrap();
    assert_eq!(
        act_count,
        cli::CliAction::Run {
            script_path: PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: BTreeMap::new(),
            screenshot_output: Some(cli::OutputTarget::Path(PathBuf::from("out.png"))),
            screenshot_gif: false,
            screenshot_strip: true,
            screenshot_frames: 30,
            start_frame: 10,
            strip_step: 5,
            gacha: false,
            inputs_path: None,
            record_output: None,
            seed: None,
            trace_output: None,
            trace_vars: Vec::new(),
            capture_on: Vec::new(),
            capture_pad: 2,
        }
    );

    // 4. CLI parsing error cases
    assert!(cli::parse_cli_args(["uk", "run", "game.rb", "--frames", "100..50"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "run", "game.rb", "--frames", "0..10"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "run", "game.rb", "--step", "0"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "run", "game.rb", "--step", "abc"].map(String::from)).is_err());

    // 5. build_filmstrip_png validation & contact sheet generation
    assert!(build_filmstrip_png(&[], 16, 16, 1).is_err());
    assert!(build_filmstrip_png(&[(1, vec![0u8; 10])], 16, 16, 1).is_err());

    let fw = 32usize;
    let fh = 24usize;
    let mut frames = Vec::new();
    for i in 0..6u64 {
        let mut buf = vec![0u8; fw * fh * 4];
        for px in buf.chunks_exact_mut(4) {
            px[0] = (40 * i as u8).wrapping_add(20);
            px[1] = 100;
            px[2] = 200;
            px[3] = 255;
        }
        frames.push((60 + i * 15, buf));
    }

    let (png_bytes, out_w, out_h) = build_filmstrip_png(&frames, fw, fh, 1).unwrap();
    // 6 frames -> 4 cols x 2 rows
    // cell_w = 32 + 2 = 34, cell_h = 18 + 24 + 2 = 44
    // canvas_w = 8*2 + 4*34 + 3*8 = 176, canvas_h = 8*2 + 2*44 + 1*8 = 112
    assert_eq!(out_w, 176);
    assert_eq!(out_h, 112);

    let decoder = png::Decoder::new(std::io::Cursor::new(&png_bytes));
    let reader = decoder.read_info().expect("valid filmstrip PNG");
    assert_eq!(reader.info().width, 176);
    assert_eq!(reader.info().height, 112);

    // 6. save_filmstrip_png to temp file
    let temp_dir = std::env::temp_dir().join(format!("uk_step3_strip_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let explicit_out = temp_dir.join("test_strip.png");
    let (saved_path, sw, sh) = save_filmstrip_png(
        &frames,
        fw,
        fh,
        1,
        Path::new("game.rb"),
        Some(&explicit_out),
    )
    .unwrap();
    assert_eq!(sw, 176);
    assert_eq!(sh, 112);
    assert!(Path::new(&saved_path).exists());
    let _ = std::fs::remove_dir_all(&temp_dir);
}

static GLOBAL_RNG_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn test_phase5_5_step4_deterministic_replay_and_trace() {
    let _rng_guard = GLOBAL_RNG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    use std::collections::BTreeMap;

    // 1. CLI parsing for uk run and uk check
    let act_run = cli::parse_cli_args(
        [
            "uk",
            "run",
            "game.rb",
            "--strip",
            "out.png",
            "--inputs",
            "play.json",
            "--seed",
            "42",
            "--trace",
            "trace.json",
            "--trace-vars",
            "px,py,$hp",
        ]
        .map(String::from),
    )
    .unwrap();
    assert_eq!(
        act_run,
        cli::CliAction::Run {
            script_path: PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: BTreeMap::new(),
            screenshot_output: Some(cli::OutputTarget::Path(PathBuf::from("out.png"))),
            screenshot_gif: false,
            screenshot_strip: true,
            screenshot_frames: 120,
            start_frame: 1,
            strip_step: 15,
            gacha: false,
            inputs_path: Some(PathBuf::from("play.json")),
            record_output: None,
            seed: Some(42),
            trace_output: Some(PathBuf::from("trace.json")),
            trace_vars: vec!["$px".to_string(), "$py".to_string(), "$hp".to_string()],
            capture_on: Vec::new(),
            capture_pad: 2,
        }
    );

    let act_check = cli::parse_cli_args(
        [
            "uk",
            "check",
            "game.rb",
            "--inputs=play.json",
            "--seed=99",
            "--trace=out/trace.json",
            "--trace-vars=score,scene",
        ]
        .map(String::from),
    )
    .unwrap();
    assert_eq!(
        act_check,
        cli::CliAction::Check {
            script_path: PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: BTreeMap::new(),
            frames: 60,
            gacha: false,
            strict: false,
            stats: false,
            no_draw: false,
            quiet: false,
            inputs_path: Some(PathBuf::from("play.json")),
            seed: Some(99),
            seeds: None,
            jobs: None,
            trace_output: Some(PathBuf::from("out/trace.json")),
            trace_vars: vec!["$score".to_string(), "$scene".to_string()],
            stop_on_event: Vec::new(),
        }
    );

    // CLI error cases
    assert!(cli::parse_cli_args(["uk", "check", "game.rb", "--inputs"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "check", "game.rb", "--seed", "abc"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "check", "game.rb", "--trace"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "check", "game.rb", "--trace-vars", " , "].map(String::from)).is_err());

    // 2. InputScript JSON parsing (array and object formats + edge/error cases)
    let input_json = r#"{
        "seed": 777,
        "inputs": [
            { "frames": "1..3", "btns": ["right"] },
            { "frame": 2, "btns": [1], "mouse": [120, 80], "click": "left" },
            { "frame": 4, "mouse_x": 64, "mouse_y": 32, "click": "right" }
        ]
    }"#;
    let script = parse_input_script_json(input_json).unwrap();
    assert_eq!(script.seed, Some(777));
    assert_eq!(
        script.inputs_for_frame(1),
        (vec![ButtonId::Right], None)
    );
    assert_eq!(
        script.inputs_for_frame(2),
        (vec![ButtonId::Right, ButtonId::B1, ButtonId::MouseLeft], Some((120, 80)))
    );
    assert_eq!(
        script.inputs_for_frame(4),
        (vec![ButtonId::MouseRight], Some((64, 32)))
    );
    assert_eq!(script.inputs_for_frame(5), (Vec::new(), None));

    let array_script = parse_input_script_json(r#"[{"frame": 1, "btns": ["up", 2]}]"#).unwrap();
    assert_eq!(array_script.seed, None);
    assert_eq!(
        array_script.inputs_for_frame(1),
        (vec![ButtonId::Up, ButtonId::B2], None)
    );

    assert!(parse_input_script_json(r#"[{"frames": "10..5", "btns": ["up"]}]"#).is_err());
    assert!(parse_input_script_json(r#"[{"frame": 1, "btns": ["unknown_btn"]}]"#).is_err());

    // 3. Deterministic headless replay + srand + trace + trace_event + --trace-vars
    let temp_dir = std::env::temp_dir().join(format!("uk_step4_trace_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let game_path = temp_dir.join("replay_game.rb");
    std::fs::write(
        &game_path,
        r#"
$px = 0
$py = 0
$score = 0
$scene = :play
$rng_vals = []

# Confirm srand is available and deterministic in Ruby
srand(1234)
$r1 = rand(1000)
srand(1234)
$r2 = rand(1000)
raise "srand mismatch" unless $r1 == $r2

$frame = 0
def update
  $frame += 1
  if btn(:right)
    $px += 2
  end
  if btnp(1)
    $score += 10
    trace_event(:jump, { frame: $frame, score: $score })
  end
  if btn(:mouse_l)
    $py = mouse_y
    trace_event(:click, { mx: mouse_x, my: mouse_y })
  end
  $rng_vals.push(rand(100))
  trace({ px: $px, py: $py, rng: $rng_vals[-1] })
end

def draw
  cls(0)
end
"#,
    )
    .unwrap();

    let trace_path_1 = temp_dir.join("trace1.json");
    let trace_path_2 = temp_dir.join("trace2.json");
    let trace_vars = vec!["$score".to_string(), "$scene".to_string()];

    // Run 1 (uses script.seed = 777)
    let opts1 = HeadlessReplayOptions {
        inputs: Some(&script),
        seed: None,
        trace_output: Some(&trace_path_1),
        trace_vars: &trace_vars,
        stats: false,
        no_draw: false,
        stop_on_event: Vec::new(),
    };
    verify_ruby_script_file_headless_with_replay(
        &game_path,
        4,
        false,
        &[],
        &BTreeMap::new(),
        &opts1,
    )
    .expect("replay run 1 should succeed");

    // Run 2 (identical inputs & seed -> must produce byte-identical trace JSON)
    let opts2 = HeadlessReplayOptions {
        inputs: Some(&script),
        seed: None,
        trace_output: Some(&trace_path_2),
        trace_vars: &trace_vars,
        stats: false,
        no_draw: false,
        stop_on_event: Vec::new(),
    };
    verify_ruby_script_file_headless_with_replay(
        &game_path,
        4,
        false,
        &[],
        &BTreeMap::new(),
        &opts2,
    )
    .expect("replay run 2 should succeed");

    let json1 = std::fs::read_to_string(&trace_path_1).unwrap();
    let json2 = std::fs::read_to_string(&trace_path_2).unwrap();
    assert_eq!(json1, json2, "Deterministic replay must yield identical trace JSON");

    let parsed = save::SaveValue::from_json_str(&json1).unwrap();
    let save::SaveValue::Object(root) = parsed else {
        panic!("Trace root must be an object");
    };
    assert_eq!(root.get("seed"), Some(&save::SaveValue::Int(777)));
    let Some(save::SaveValue::Array(frames)) = root.get("frames") else {
        panic!("Trace must contain frames array");
    };
    assert_eq!(frames.len(), 4);

    // Frame 2 had btns: ["right", 1], mouse: [120, 80], click: "left" -> events :jump and :click
    let save::SaveValue::Object(f2) = &frames[1] else {
        panic!("Frame 2 must be object");
    };
    let Some(save::SaveValue::Object(f2_vars)) = f2.get("vars") else {
        panic!("Frame 2 must contain vars");
    };
    assert_eq!(f2_vars.get("score"), Some(&save::SaveValue::Int(10)));
    assert_eq!(f2_vars.get("scene"), Some(&save::SaveValue::String("play".to_string())));

    let Some(save::SaveValue::Object(f2_state)) = f2.get("state") else {
        panic!("Frame 2 must contain trace state");
    };
    assert_eq!(f2_state.get("px"), Some(&save::SaveValue::Int(4)));
    assert_eq!(f2_state.get("py"), Some(&save::SaveValue::Int(80)));

    let Some(save::SaveValue::Array(f2_events)) = f2.get("events") else {
        panic!("Frame 2 must contain events");
    };
    assert_eq!(f2_events.len(), 2);

    // 4. Without --trace, trace/trace_event are safe no-ops
    verify_ruby_script_file_headless(&game_path, 4, false)
        .expect("normal headless check with trace() calls should be safe no-op");

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_phase5_5_step5_stats_and_verification_hooks() {
    use std::collections::BTreeMap;

    // 1. CLI parsing for --stats with --gacha, --inputs, --arg
    let act_stats = cli::parse_cli_args(
        [
            "uk",
            "check",
            "game.rb",
            "--stats",
            "-g",
            "--inputs",
            "play.json",
            "--arg",
            "stage=2",
        ]
        .map(String::from),
    )
    .unwrap();
    let mut expected_args = BTreeMap::new();
    expected_args.insert("stage".to_string(), "2".to_string());
    assert_eq!(
        act_stats,
        cli::CliAction::Check {
            script_path: PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: expected_args,
            frames: 60,
            gacha: true,
            strict: false,
            stats: true,
            no_draw: false,
            quiet: false,
            inputs_path: Some(PathBuf::from("play.json")),
            seed: None,
            seeds: None,
            jobs: None,
            trace_output: None,
            trace_vars: Vec::new(),
            stop_on_event: Vec::new(),
        }
    );

    // 2. Stats aggregation (scene frames, trace_event counts, spr_draws, sfx_triggers, idle rate, hooks)
    let temp_dir = std::env::temp_dir().join(format!("uk_step5_stats_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let stats_game_path = temp_dir.join("stats_game.rb");
    std::fs::write(
        &stats_game_path,
        r#"
class TitleScene
  def initialize
    @f = 0
  end
  def update
    @f += 1
    if @f >= 3
      scene(PlayScene.new)
    end
  end
  def draw
    cls(0)
  end
end

class PlayScene
  def initialize
    @f = 0
  end
  def update
    @f += 1
    if @f == 2
      sfx(:jump)
      trace_event(:hit)
    elsif @f == 5
      sfx(:jump)
      trace_event(:clear, { time: @f })
    end
  end
  def draw
    cls(0)
    spr(:hero, 10, 10)
    spr(:hero, 30, 10)
  end
end

def uk_verify
  { solver: "ok", min_steps: 4 }
end

def check_balance
  true
end

scene(TitleScene.new)

__END__
@SPRITE :hero 2x2
77
77
"#,
    )
    .unwrap();

    let report = verify_ruby_script_file_headless_with_report(
        &stats_game_path,
        10,
        false,
        &[],
        &BTreeMap::new(),
        &HeadlessReplayOptions {
            inputs: None,
            seed: None,
            trace_output: None,
            trace_vars: &[],
            stats: true,
            no_draw: false,
            stop_on_event: Vec::new(),
        },
    )
    .expect("stats check should succeed");

    let stats = report.stats.expect("stats must be present");
    assert_eq!(stats.total_frames, 10);
    assert_eq!(stats.scene_frames.get("TitleScene"), Some(&3));
    assert_eq!(stats.scene_frames.get("PlayScene"), Some(&7));
    assert_eq!(stats.spr_draws_total, 14);
    assert_eq!(stats.sfx_triggers_total, 2);
    assert_eq!(stats.idle_frames, 3);
    assert!((stats.idle_rate_percent() - 30.0).abs() < 0.01);
    assert_eq!(stats.event_counts.get("hit"), Some(&1));
    assert_eq!(stats.event_counts.get("clear"), Some(&1));
    assert_eq!(stats.verify_hook_results.len(), 2);

    let summary = stats.format_summary("stats_game.rb");
    assert!(summary.contains("[uk check --stats] Summary for 'stats_game.rb' (10 frames):"));
    assert!(summary.contains("\"TitleScene\":3"));
    assert!(summary.contains("\"PlayScene\":7"));
    assert!(summary.contains("spr_draws: total=14, avg_per_frame=1.40"));
    assert!(summary.contains("sfx_triggers: total=2, avg_per_frame=0.20"));
    assert!(summary.contains("idle_frames: 3 / 10 (30.0%)"));
    assert!(summary.contains("verify_hooks:"));

    // 3. Failing verification hooks (raise or returning false)
    let fail_raise_path = temp_dir.join("fail_raise.rb");
    std::fs::write(
        &fail_raise_path,
        r#"
def update; end
def draw; cls(0); end
def uk_verify
  raise "unsolvable puzzle"
end
"#,
    )
    .unwrap();
    let err_raise = verify_ruby_script_file_headless(&fail_raise_path, 2, false).unwrap_err();
    assert!(err_raise.contains("uk_verify") && err_raise.contains("unsolvable puzzle"));

    let fail_false_path = temp_dir.join("fail_false.rb");
    std::fs::write(
        &fail_false_path,
        r#"
def update; end
def draw; cls(0); end
def check_balance
  false
end
"#,
    )
    .unwrap();
    let err_false = verify_ruby_script_file_headless(&fail_false_path, 2, false).unwrap_err();
    assert!(err_false.contains("check_balance") && err_false.contains("false"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_phase5_5_step7_multi_seed_and_no_draw() {
    let _rng_guard = GLOBAL_RNG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    // 1. parse_seeds_spec & CLI parsing
    assert_eq!(cli::parse_seeds_spec("1..5").unwrap(), vec![1, 2, 3, 4, 5]);
    assert_eq!(cli::parse_seeds_spec("1..=5").unwrap(), vec![1, 2, 3, 4, 5]);
    assert_eq!(cli::parse_seeds_spec("1,2,5").unwrap(), vec![1, 2, 5]);
    assert_eq!(
        cli::parse_seeds_spec("1..3, 10, 20..=21").unwrap(),
        vec![1, 2, 3, 10, 20, 21]
    );
    assert!(cli::parse_seeds_spec("").is_err());
    assert!(cli::parse_seeds_spec("10..5").is_err());
    assert!(cli::parse_seeds_spec("abc").is_err());

    let act = cli::parse_cli_args(
        [
            "uk",
            "check",
            "game.rb",
            "--seeds",
            "1..3",
            "--no-draw",
            "--stats",
            "--frames",
            "120",
        ]
        .map(String::from),
    )
    .unwrap();
    assert_eq!(
        act,
        cli::CliAction::Check {
            script_path: PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: BTreeMap::new(),
            frames: 120,
            gacha: false,
            strict: false,
            stats: true,
            no_draw: true,
            quiet: false,
            inputs_path: None,
            seed: None,
            seeds: Some(vec![1, 2, 3]),
            jobs: None,
            trace_output: None,
            trace_vars: Vec::new(),
            stop_on_event: Vec::new(),
        }
    );

    // --seed と --seeds の同時指定はエラー
    assert!(
        cli::parse_cli_args(
            ["uk", "check", "game.rb", "--seed", "1", "--seeds", "1..3"].map(String::from)
        )
        .is_err()
    );

    // 2. --no-draw skips draw(), avoids false unused-sprite warnings, reports N/A (no-draw)
    let temp_dir = std::env::temp_dir().join(format!("uk_step7_seeds_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let no_draw_path = temp_dir.join("no_draw_game.rb");
    std::fs::write(
        &no_draw_path,
        r#"
$scene = :play
$score = 0
def update
  $score += rand(10)
  if rand(4) == 0
    trace_event(:coin)
  end
end
def draw
  raise "draw must not be called in --no-draw mode"
  spr(:hero, 0, 0)
  spr("enemy", 16, 0)
end
def check_balance
  { score: $score, bonus: $score * 0.5 }
end
__END__
@SPRITE :hero 2x2
77
77
@SPRITE :enemy 2x2
88
88
@SPRITE :truly_unused 2x2
99
99
"#,
    )
    .unwrap();

    let single_report = verify_ruby_script_file_headless_with_report(
        &no_draw_path,
        20,
        false,
        &[],
        &BTreeMap::new(),
        &HeadlessReplayOptions {
            inputs: None,
            seed: Some(1),
            trace_output: None,
            trace_vars: &[],
            stats: true,
            no_draw: true,
            stop_on_event: Vec::new(),
        },
    )
    .expect("--no-draw should skip draw() without error");

    // :hero と "enemy" は静的参照ありで警告されないが、:truly_unused は警告される
    assert!(
        !single_report
            .warnings
            .iter()
            .any(|w| w.contains(":hero") || w.contains(":enemy")),
        "unexpected false warning: {:?}",
        single_report.warnings
    );
    assert!(
        single_report
            .warnings
            .iter()
            .any(|w| w.contains(":truly_unused")),
        "expected unused warning for :truly_unused, got {:?}",
        single_report.warnings
    );

    let single_summary = single_report
        .stats
        .as_ref()
        .unwrap()
        .format_summary("no_draw_game.rb");
    assert!(single_summary.contains("spr_draws: N/A (no-draw)"));
    assert!(single_summary.contains("idle_frames: N/A (no-draw)"));

    // 3. Multi-seed batch aggregation (mean/min/max/median)
    let seeds = vec![1, 2, 3, 4, 5];
    let multi_report = verify_ruby_script_file_headless_multi_seed(
        &no_draw_path,
        20,
        false,
        &[],
        &BTreeMap::new(),
        &seeds,
        &HeadlessReplayOptions {
            inputs: None,
            seed: None,
            trace_output: None,
            trace_vars: &[],
            stats: true,
            no_draw: true,
            stop_on_event: Vec::new(),
        },
        1,
    )
    .expect("multi-seed verification should succeed");

    assert_eq!(multi_report.seed_reports.len(), 5);
    assert_eq!(multi_report.summary.seed_count, 5);
    assert_eq!(multi_report.summary.frames_per_seed, 20);
    assert!(multi_report.summary.idle_rate_pct.is_none());
    assert!(multi_report.summary.spr_draws_per_frame.is_none());

    let score_metric = multi_report
        .summary
        .hook_numeric_metrics
        .get("check_balance.score")
        .expect("check_balance.score metric must be aggregated");
    assert_eq!(score_metric.count, 5);
    assert!(score_metric.min <= score_metric.median && score_metric.median <= score_metric.max);
    assert!(score_metric.max > score_metric.min);

    let bonus_metric = multi_report
        .summary
        .hook_numeric_metrics
        .get("check_balance.bonus")
        .expect("check_balance.bonus (Float) metric must be aggregated");
    assert!((bonus_metric.mean - score_metric.mean * 0.5).abs() < 0.01);

    let multi_summary_str = multi_report.summary.format_summary("no_draw_game.rb");
    assert!(multi_summary_str.contains("[uk check --seeds] Multi-seed summary"));
    assert!(multi_summary_str.contains("idle_rate(%): N/A (no-draw)"));
    assert!(multi_summary_str.contains("check_balance.score:"));
    assert!(multi_summary_str.contains("median="));

    // 4. Error on a specific seed reports seed number
    let fail_seed_path = temp_dir.join("fail_seed_game.rb");
    std::fs::write(
        &fail_seed_path,
        r#"
$r = rand(1000)
def update; end
def draw; cls(0); end
def check_balance
  $r % 2 == 0
end
"#,
    )
    .unwrap();
    let err = verify_ruby_script_file_headless_multi_seed(
        &fail_seed_path,
        5,
        false,
        &[],
        &BTreeMap::new(),
        &(1..=20).collect::<Vec<u64>>(),
        &HeadlessReplayOptions::default(),
        1,
    )
    .unwrap_err();
    assert!(
        err.contains("[seed=") && err.contains("check_balance"),
        "expected seed number in error, got: {}",
        err
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_phase5_5_step6_input_recording_roundtrip() {
    let _rng_guard = GLOBAL_RNG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    // 1. CLI parsing for --record (explicit path, omitted path, --record=..., conflict with --inputs)
    let act_auto =
        cli::parse_cli_args(["uk", "run", "game.rb", "--record"].map(String::from)).unwrap();
    assert_eq!(
        act_auto,
        cli::CliAction::Run {
            script_path: PathBuf::from("game.rb"),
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
            record_output: Some(cli::OutputTarget::Auto),
            seed: None,
            trace_output: None,
            trace_vars: Vec::new(),
            capture_on: Vec::new(),
            capture_pad: 2,
        }
    );

    let act_explicit = cli::parse_cli_args(
        ["uk", "run", "game.rb", "--record", "tmp/play", "--seed", "42"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        act_explicit,
        cli::CliAction::Run {
            script_path: PathBuf::from("game.rb"),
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
            record_output: Some(cli::OutputTarget::Path(PathBuf::from("tmp/play.json"))),
            seed: Some(42),
            trace_output: None,
            trace_vars: Vec::new(),
            capture_on: Vec::new(),
            capture_pad: 2,
        }
    );

    // --inputs と --record の同時指定はエラー
    assert!(
        cli::parse_cli_args(
            [
                "uk",
                "run",
                "game.rb",
                "--inputs",
                "in.json",
                "--record",
                "out.json"
            ]
            .map(String::from)
        )
        .is_err()
    );

    // 2. InputRecorder RLE compression + JSON flush + parse_input_script_json roundtrip
    let temp_dir = std::env::temp_dir().join(format!("uk_step6_record_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let rec_path = temp_dir.join("recorded_play.json");
    let mut recorder = InputRecorder::new(12345, rec_path.clone());
    // Frame 1: idle (should be omitted)
    recorder.record_frame(1, Vec::new(), None);
    // Frames 2..4: Right held continuously -> RLE "2..4"
    recorder.record_frame(2, vec![ButtonId::Right], None);
    recorder.record_frame(3, vec![ButtonId::Right], None);
    recorder.record_frame(4, vec![ButtonId::Right], None);
    // Frame 5: single-frame B1 + Right -> "frame": 5
    recorder.record_frame(5, vec![ButtonId::Right, ButtonId::B1], None);
    // Frame 6: idle (should be omitted)
    recorder.record_frame(6, Vec::new(), None);
    // Frames 7..8: mouse left click at (80, 64) -> RLE "7..8"
    recorder.record_frame(7, vec![ButtonId::MouseLeft], Some((80, 64)));
    recorder.record_frame(8, vec![ButtonId::MouseLeft], Some((80, 64)));

    assert_eq!(recorder.run_count(), 3);
    recorder.flush_to_file().expect("flush should succeed");

    let json_text = std::fs::read_to_string(&rec_path).unwrap();
    assert!(json_text.contains("\"seed\":12345"));
    assert!(json_text.contains("\"frames\":\"2..4\""));
    assert!(json_text.contains("\"frame\":5"));
    assert!(json_text.contains("\"frames\":\"7..8\""));

    let parsed = parse_input_script_json(&json_text).expect("recorded JSON must be parseable");
    assert_eq!(parsed.seed, Some(12345));
    assert_eq!(parsed.inputs_for_frame(1), (Vec::new(), None));
    assert_eq!(parsed.inputs_for_frame(2), (vec![ButtonId::Right], None));
    assert_eq!(parsed.inputs_for_frame(4), (vec![ButtonId::Right], None));
    assert_eq!(
        parsed.inputs_for_frame(5),
        (vec![ButtonId::Right, ButtonId::B1], None)
    );
    assert_eq!(parsed.inputs_for_frame(6), (Vec::new(), None));
    assert_eq!(
        parsed.inputs_for_frame(7),
        (vec![ButtonId::MouseLeft], Some((80, 64)))
    );
    assert_eq!(
        parsed.inputs_for_frame(8),
        (vec![ButtonId::MouseLeft], Some((80, 64)))
    );

    // 3. Roundtrip verification: replaying recorded JSON twice produces byte-identical trace JSON
    let game_path = temp_dir.join("roundtrip_game.rb");
    std::fs::write(
        &game_path,
        r#"
$px = 0
$py = 0
$jumps = 0
$clicks = 0

def update
  $px += 3 if btn(:right)
  if btnp(1)
    $jumps += 1
    trace_event(:jump, { px: $px })
  end
  if btn(:mouse_l)
    $clicks += 1
    $py = mouse_y
  end
  trace({ px: $px, py: $py, jumps: $jumps, clicks: $clicks })
end

def draw
  cls(0)
end
"#,
    )
    .unwrap();

    let trace_1 = temp_dir.join("trace_rec_1.json");
    let trace_2 = temp_dir.join("trace_rec_2.json");
    let vars = vec!["$px".to_string(), "$jumps".to_string()];

    // Re-load from disk just like CLI --inputs does
    let loaded_from_disk = load_input_script_file(&rec_path).unwrap();
    verify_ruby_script_file_headless_with_replay(
        &game_path,
        8,
        false,
        &[],
        &BTreeMap::new(),
        &HeadlessReplayOptions {
            inputs: Some(&loaded_from_disk),
            seed: None,
            trace_output: Some(&trace_1),
            trace_vars: &vars,
            stats: false,
            no_draw: false,
            stop_on_event: Vec::new(),
        },
    )
    .expect("first replay should succeed");

    verify_ruby_script_file_headless_with_replay(
        &game_path,
        8,
        false,
        &[],
        &BTreeMap::new(),
        &HeadlessReplayOptions {
            inputs: Some(&parsed),
            seed: None,
            trace_output: Some(&trace_2),
            trace_vars: &vars,
            stats: false,
            no_draw: false,
            stop_on_event: Vec::new(),
        },
    )
    .expect("second replay should succeed");

    let t1 = std::fs::read_to_string(&trace_1).unwrap();
    let t2 = std::fs::read_to_string(&trace_2).unwrap();
    assert_eq!(t1, t2, "roundtrip replay must be 100% deterministic");
    assert!(t1.contains("\"seed\":12345"));
    assert!(t1.contains("\"px\":12")); // 4 frames * 3 px
    assert!(t1.contains("\"jumps\":1"));
    assert!(t1.contains("\"py\":64"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_phase5_5_step8_usakame_gamedev_skill_bundle() {
    let temp_dir = std::env::temp_dir().join(format!("uk_step8_skill_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    // 1. Direct extract_project_skills_to_dir verification
    let skills_out = temp_dir.join("skills_only");
    let extracted = cli::extract_project_skills_to_dir(&skills_out)
        .expect("extract_project_skills_to_dir should succeed");
    assert!(!extracted.is_empty());

    let skill_md = skills_out.join("usakame-gamedev").join("SKILL.md");
    let license_file = skills_out.join("usakame-gamedev").join("LICENSE");
    let ref_design = skills_out
        .join("usakame-gamedev")
        .join("references")
        .join("design-and-invariants.md");
    let ref_tuning = skills_out
        .join("usakame-gamedev")
        .join("references")
        .join("refinement-and-tuning.md");
    let ref_feel = skills_out
        .join("usakame-gamedev")
        .join("references")
        .join("feel-visuals-and-sound.md");

    for p in [&skill_md, &license_file, &ref_design, &ref_tuning, &ref_feel] {
        assert!(p.is_file(), "expected bundled skill file to exist: {}", p.display());
    }

    let skill_text = std::fs::read_to_string(&skill_md).unwrap();
    assert!(skill_text.contains("name: usakame-gamedev"));
    assert!(skill_text.contains("--seeds"));
    assert!(skill_text.contains("--no-draw"));
    assert!(skill_text.contains("--record"));
    assert!(skill_text.contains("agentic-gamedev-skills"));

    let license_text = std::fs::read_to_string(&license_file).unwrap();
    assert!(license_text.contains("MIT License"));
    assert!(license_text.contains("Copyright (c) 2026 abagames"));
    assert!(license_text.contains("Permission is hereby granted, free of charge"));

    // 2. uk new project creation extracts usakame-gamedev and links it in AGENTS.md
    let project_dir = temp_dir.join("new_proj");
    let opts = cli::NewProjectOptions {
        project_dir: project_dir.clone(),
        minimal: false,
        split: false,
        with_refs: false,
        template: "default".to_string(),
        prompt: None,
        model: None,
        api_key: None,
    };
    cli::cmd_new(&opts).expect("uk new should succeed");

    let proj_skill_root = project_dir.join(".agents").join("skills").join("usakame-gamedev");
    assert!(proj_skill_root.join("SKILL.md").is_file());
    assert!(proj_skill_root.join("LICENSE").is_file());
    assert!(proj_skill_root.join("references").join("design-and-invariants.md").is_file());
    assert!(proj_skill_root.join("references").join("refinement-and-tuning.md").is_file());
    assert!(proj_skill_root.join("references").join("feel-visuals-and-sound.md").is_file());

    let agents_md = std::fs::read_to_string(project_dir.join("AGENTS.md")).unwrap();
    assert!(agents_md.contains(".agents/skills/usakame-gamedev/SKILL.md"));
    assert!(agents_md.contains("--seeds"));
    assert!(agents_md.contains("--no-draw"));
    assert!(agents_md.contains("--record"));
    assert!(agents_md.contains("--strip"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_export_web_single_and_multi_portal() {
    let temp_dir = std::env::temp_dir().join("uk_test_export_web");
    let _ = std::fs::remove_dir_all(&temp_dir);
    let games_dir = temp_dir.join("games");
    let assets_dir_a = temp_dir.join("assets_a");
    let assets_dir_b = temp_dir.join("assets_b");
    std::fs::create_dir_all(&games_dir).unwrap();
    std::fs::create_dir_all(&assets_dir_a).unwrap();
    std::fs::create_dir_all(&assets_dir_b).unwrap();

    let game_a = games_dir.join("alpha.rb");
    let game_b = games_dir.join("beta.rb");
    let game_c = games_dir.join("gamma.rb");
    std::fs::write(
        &game_a,
        "config(title: \"Alpha Quest\", width: 480, height: 270, save_id: \"alpha 1\", save_salt: \"v1.0\")\ndef update; end\ndef draw; cls(1); end\n",
    )
    .unwrap();
    // beta.rb has save_id only (save_salt is commented out) -> save_key must be None
    std::fs::write(
        &game_b,
        "# save_salt: \"commented_out\"\nconfig(title: \"Beta Blaster\", width: 640, height: 480, save_id: \"beta_1\")\ndef update; end\ndef draw; cls(2); end\n",
    )
    .unwrap();
    // gamma.rb has neither save_id nor save_salt -> should succeed with save_key = None
    std::fs::write(
        &game_c,
        "config(title: \"Gamma Drift\")\ndef update; end\ndef draw; cls(3); end\n",
    )
    .unwrap();
    // Manual thumbnail override for alpha.rb
    std::fs::write(games_dir.join("alpha.png"), b"PNG_DUMMY_THUMB").unwrap();

    let js_a = assets_dir_a.join("portal.js");
    let js_b = assets_dir_b.join("portal.js");
    let css_a = assets_dir_a.join("portal.css");
    let css_b = assets_dir_b.join("portal.css");
    std::fs::write(&js_a, "console.log('portal-a');\n").unwrap();
    std::fs::write(&js_b, "console.log('portal-b');\n").unwrap();
    std::fs::write(&css_a, ".card { border-color: #ff0; }\n").unwrap();
    std::fs::write(&css_b, ".card { border-radius: 10px; }\n").unwrap();

    let dummy_wasm = b"\0asm\x01\0\0\0";

    // 1. Single-game export
    let single_out = temp_dir.join("dist_single");
    cli::cmd_export_web_with_wasm(
        &single_out,
        &[game_a.clone()],
        cli::ThumbMode::None,
        60,
        None,
        None,
        None,
        true,
        &[],
        &[],
        dummy_wasm,
    )
    .expect("single export should succeed");
    assert!(single_out.join("index.html").is_file());
    assert!(single_out.join("mq_js_bundle.js").is_file());
    assert!(single_out.join("uk.wasm").is_file());
    assert!(single_out.join("__uk_bundle.bin").is_file());
    let single_html = std::fs::read_to_string(single_out.join("index.html")).unwrap();
    assert!(single_html.contains("data-uk-static=\"1\""));
    assert!(single_html.contains("data-uk-pad=\"1\""));
    assert!(single_html.contains("data-uk-width=\"480\""));
    assert!(single_html.contains("data-uk-height=\"270\""));
    assert!(!single_html.contains("data-uk-home"));
    assert!(single_html.contains("<title>Alpha Quest</title>"));
    assert!(single_html.contains("Alpha Quest (480x270)"));
    assert!(single_html.contains("id=\"fs-toggle\""));
    assert!(single_html.contains("id=\"home-btn\""));
    assert!(single_html.contains("uk_set_screen_info"));

    // 2. Multi-game directory export with manual thumbnail, save_key, games.json, and portal JS/CSS
    let multi_out = temp_dir.join("dist_multi");
    cli::cmd_export_web_with_wasm(
        &multi_out,
        &[games_dir.clone()],
        cli::ThumbMode::Manual,
        60,
        Some("Usakame Arcade"),
        None,
        None,
        false,
        &[js_a.clone(), js_b.clone()],
        &[css_a.clone(), css_b.clone()],
        dummy_wasm,
    )
    .expect("multi export should succeed");

    // 2b. Wildcard pattern expansion (Windows PowerShell/cmd passes literal `*.rb`)
    let expanded = cli::expand_export_scripts(&[games_dir.join("*.rb")]).unwrap();
    assert_eq!(expanded, vec![game_a.clone(), game_b.clone(), game_c.clone()]);
    assert!(multi_out.join("index.html").is_file());
    assert!(multi_out.join("play.html").is_file());
    assert!(multi_out.join("play").join("alpha.html").is_file());
    assert!(multi_out.join("play").join("beta.html").is_file());
    assert!(multi_out.join("play").join("gamma.html").is_file());
    assert!(multi_out.join("games.json").is_file());
    assert!(multi_out.join("mq_js_bundle.js").is_file());
    assert!(multi_out.join("uk.wasm").is_file());
    assert!(multi_out.join("games").join("alpha.bin").is_file());
    assert!(multi_out.join("games").join("beta.bin").is_file());
    assert!(multi_out.join("games").join("gamma.bin").is_file());
    assert!(multi_out.join("thumbs").join("alpha.png").is_file());
    assert!(!multi_out.join("thumbs").join("beta.png").exists());

    // Portal assets copied (with collision-safe unique filenames)
    assert_eq!(
        std::fs::read_to_string(multi_out.join("portal.js")).unwrap(),
        "console.log('portal-a');\n"
    );
    assert_eq!(
        std::fs::read_to_string(multi_out.join("portal_2.js")).unwrap(),
        "console.log('portal-b');\n"
    );
    assert_eq!(
        std::fs::read_to_string(multi_out.join("portal.css")).unwrap(),
        ".card { border-color: #ff0; }\n"
    );
    assert_eq!(
        std::fs::read_to_string(multi_out.join("portal_2.css")).unwrap(),
        ".card { border-radius: 10px; }\n"
    );

    let expected_alpha_key = format!(
        "usakame_save:{}:{}",
        crate::save::sanitize_id_part("alpha 1"),
        crate::save::sanitize_id_part("v1.0")
    );
    assert_eq!(expected_alpha_key, "usakame_save:alpha_1:v1_0");

    let play_html = std::fs::read_to_string(multi_out.join("play.html")).unwrap();
    assert!(play_html.contains("data-uk-static=\"1\""));
    assert!(play_html.contains("data-uk-home=\"index.html\""));
    assert!(play_html.contains("id=\"home-btn\""));

    let portal_html = std::fs::read_to_string(multi_out.join("index.html")).unwrap();
    assert!(portal_html.contains("<title>Usakame Arcade</title>"));
    assert!(portal_html.contains("3 games"));
    assert!(portal_html.contains("href=\"play/alpha.html\""));
    assert!(portal_html.contains("href=\"play/beta.html\""));
    assert!(portal_html.contains("href=\"play/gamma.html\""));
    assert!(portal_html.contains("thumbs/alpha.png"));
    assert!(portal_html.contains("card card-text"));
    // data-slug & data-save-key attributes on cards
    assert!(portal_html.contains(&format!(
        "data-slug=\"alpha\" data-save-key=\"{}\"",
        expected_alpha_key
    )));
    assert!(portal_html.contains("data-slug=\"beta\">"));
    assert!(portal_html.contains("data-slug=\"gamma\">"));
    assert_eq!(portal_html.matches("data-save-key=").count(), 1);
    // Injected CSS before </head> and JS before </body>
    assert!(portal_html.contains(
        "    <link rel=\"stylesheet\" href=\"portal.css\">\n    <link rel=\"stylesheet\" href=\"portal_2.css\">\n</head>"
    ));
    assert!(portal_html.contains(
        "    <script src=\"portal.js\"></script>\n    <script src=\"portal_2.js\"></script>\n</body>"
    ));

    // games.json metadata verification
    let games_json_text = std::fs::read_to_string(multi_out.join("games.json")).unwrap();
    let parsed_games = crate::save::SaveValue::from_json_str(&games_json_text)
        .expect("games.json should be valid JSON");
    let crate::save::SaveValue::Array(items) = parsed_games else {
        panic!("games.json root should be an array");
    };
    assert_eq!(items.len(), 3);
    fn get_obj(
        v: &crate::save::SaveValue,
    ) -> &std::collections::BTreeMap<String, crate::save::SaveValue> {
        match v {
            crate::save::SaveValue::Object(m) => m,
            _ => panic!("games.json element should be an object"),
        }
    }
    let obj0 = get_obj(&items[0]);
    assert_eq!(obj0.get("slug"), Some(&crate::save::SaveValue::String("alpha".to_string())));
    assert_eq!(obj0.get("title"), Some(&crate::save::SaveValue::String("Alpha Quest".to_string())));
    assert_eq!(obj0.get("filename"), Some(&crate::save::SaveValue::String("alpha.rb".to_string())));
    assert_eq!(obj0.get("url"), Some(&crate::save::SaveValue::String("play/alpha.html".to_string())));
    assert_eq!(obj0.get("thumb"), Some(&crate::save::SaveValue::String("thumbs/alpha.png".to_string())));
    assert_eq!(obj0.get("width"), Some(&crate::save::SaveValue::Int(480)));
    assert_eq!(obj0.get("height"), Some(&crate::save::SaveValue::Int(270)));
    assert_eq!(obj0.get("save_key"), Some(&crate::save::SaveValue::String(expected_alpha_key)));

    let obj1 = get_obj(&items[1]);
    assert_eq!(obj1.get("slug"), Some(&crate::save::SaveValue::String("beta".to_string())));
    assert_eq!(obj1.get("url"), Some(&crate::save::SaveValue::String("play/beta.html".to_string())));
    assert_eq!(obj1.get("thumb"), Some(&crate::save::SaveValue::Null));
    assert_eq!(obj1.get("save_key"), Some(&crate::save::SaveValue::Null));

    let obj2 = get_obj(&items[2]);
    assert_eq!(obj2.get("slug"), Some(&crate::save::SaveValue::String("gamma".to_string())));
    assert_eq!(obj2.get("title"), Some(&crate::save::SaveValue::String("Gamma Drift".to_string())));
    assert_eq!(obj2.get("url"), Some(&crate::save::SaveValue::String("play/gamma.html".to_string())));
    assert_eq!(obj2.get("width"), Some(&crate::save::SaveValue::Int(256)));
    assert_eq!(obj2.get("height"), Some(&crate::save::SaveValue::Int(256)));
    assert_eq!(obj2.get("save_key"), Some(&crate::save::SaveValue::Null));

    // 2c. Missing --portal-script / --portal-css returns clear error
    let missing_js = temp_dir.join("does_not_exist.js");
    let err_js = cli::cmd_export_web_with_wasm(
        &temp_dir.join("dist_err_js"),
        &[games_dir.clone()],
        cli::ThumbMode::None,
        60,
        None,
        None,
        None,
        false,
        &[missing_js],
        &[],
        dummy_wasm,
    )
    .unwrap_err();
    assert!(err_js.contains("Portal script file not found"));

    let missing_css = temp_dir.join("does_not_exist.css");
    let err_css = cli::cmd_export_web_with_wasm(
        &temp_dir.join("dist_err_css"),
        &[games_dir.clone()],
        cli::ThumbMode::None,
        60,
        None,
        None,
        None,
        false,
        &[],
        &[missing_css],
        dummy_wasm,
    )
    .unwrap_err();
    assert!(err_css.contains("Portal CSS file not found"));

    // 3. Static HTTP path resolution (for `uk browser <exported_dir>`)
    assert_eq!(
        cli::resolve_static_request_path(&multi_out, "/"),
        Some(multi_out.join("index.html"))
    );
    assert_eq!(
        cli::resolve_static_request_path(&multi_out, "/play.html?game=games/alpha.bin"),
        Some(multi_out.join("play.html"))
    );
    assert_eq!(
        cli::resolve_static_request_path(&multi_out, "/games/alpha.bin"),
        Some(multi_out.join("games").join("alpha.bin"))
    );
    assert_eq!(
        cli::resolve_static_request_path(&multi_out, "/../secret.txt"),
        None
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}


#[test]
fn test_phase6_phase_a_cli_jobs_parsing() {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    let act1 = cli::parse_cli_args(
        ["uk", "check", "game.rb", "--seeds", "1..4", "--jobs", "4"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        act1,
        cli::CliAction::Check {
            script_path: PathBuf::from("game.rb"),
            script_args: Vec::new(),
            named_args: BTreeMap::new(),
            frames: 60,
            gacha: false,
            strict: false,
            stats: false,
            no_draw: false,
            quiet: false,
            inputs_path: None,
            seed: None,
            seeds: Some(vec![1, 2, 3, 4]),
            jobs: Some(4),
            trace_output: None,
            trace_vars: Vec::new(),
            stop_on_event: Vec::new(),
        }
    );

    let act2 = cli::parse_cli_args(
        ["uk", "check", "game.rb", "--seeds=1,2", "-j", "2"].map(String::from),
    )
    .unwrap();
    match act2 {
        cli::CliAction::Check { jobs, .. } => assert_eq!(jobs, Some(2)),
        other => panic!("expected Check, got {:?}", other),
    }

    let act3 = cli::parse_cli_args(
        ["uk", "check", "game.rb", "--jobs=8"].map(String::from),
    )
    .unwrap();
    match act3 {
        cli::CliAction::Check { jobs, .. } => assert_eq!(jobs, Some(8)),
        other => panic!("expected Check, got {:?}", other),
    }

    let act_auto = cli::parse_cli_args(
        ["uk", "check", "game.rb", "--jobs", "auto"].map(String::from),
    )
    .unwrap();
    match act_auto {
        cli::CliAction::Check { jobs, .. } => {
            assert!(jobs.unwrap_or(0) >= 1, "--jobs auto must resolve to >= 1");
        }
        other => panic!("expected Check, got {:?}", other),
    }

    // Invalid values must fail explicitly
    assert!(cli::parse_cli_args(["uk", "check", "game.rb", "--jobs", "0"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "check", "game.rb", "--jobs=0"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "check", "game.rb", "-j", "-1"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "check", "game.rb", "--jobs", "abc"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "check", "game.rb", "--jobs"].map(String::from)).is_err());
}

#[test]
fn test_phase6_phase_a_uk_verify_once_hook() {
    use std::collections::BTreeMap;

    let temp_dir = std::env::temp_dir().join(format!(
        "uk_phase6a_verify_once_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    // 1. Single execution runs uk_verify_once -> uk_verify -> check_balance
    let ok_path = temp_dir.join("verify_once_ok.rb");
    std::fs::write(
        &ok_path,
        r#"
$order = []
def update; end
def draw; cls(0); end
def uk_verify_once
  $order << "once"
  { static_ok: 1 }
end
def uk_verify
  $order << "verify"
  true
end
def check_balance
  $order << "balance"
  { steps: $order.length }
end
"#,
    )
    .unwrap();

    let single = verify_ruby_script_file_headless_with_report(
        &ok_path,
        5,
        false,
        &[],
        &BTreeMap::new(),
        &HeadlessReplayOptions {
            inputs: None,
            seed: Some(1),
            trace_output: None,
            trace_vars: &[],
            stats: true,
            no_draw: true,
            stop_on_event: Vec::new(),
        },
    )
    .expect("single run should pass");

    let single_hooks = &single.stats.as_ref().unwrap().verify_hook_results;
    let single_names: Vec<&str> = single_hooks.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(single_names, vec!["uk_verify_once", "uk_verify", "check_balance"]);
    assert_eq!(
        single_hooks[2].1,
        Some(save::SaveValue::Object(BTreeMap::from([(
            "steps".to_string(),
            save::SaveValue::Int(3)
        )])))
    );

    // 2. Multi-seed execution runs uk_verify_once ONLY on idx == 0 (both jobs=1 and jobs=4)
    let seeds = vec![1, 2, 3, 4, 5];
    for jobs in [1usize, 4usize] {
        let multi = verify_ruby_script_file_headless_multi_seed(
            &ok_path,
            5,
            false,
            &[],
            &BTreeMap::new(),
            &seeds,
            &HeadlessReplayOptions {
                inputs: None,
                seed: None,
                trace_output: None,
                trace_vars: &[],
                stats: true,
                no_draw: true,
                stop_on_event: Vec::new(),
            },
            jobs,
        )
        .expect("multi-seed run should pass");

        assert_eq!(multi.seed_reports.len(), 5);
        for (idx, (seed, rep)) in multi.seed_reports.iter().enumerate() {
            assert_eq!(*seed, seeds[idx]);
            let hooks = &rep.stats.as_ref().unwrap().verify_hook_results;
            let names: Vec<&str> = hooks.iter().map(|(n, _)| n.as_str()).collect();
            if idx == 0 {
                assert_eq!(names, vec!["uk_verify_once", "uk_verify", "check_balance"]);
            } else {
                assert_eq!(names, vec!["uk_verify", "check_balance"]);
            }
        }
        // uk_verify_once.static_ok should only be sampled once (count == 1)
        let once_metric = multi
            .summary
            .hook_numeric_metrics
            .get("uk_verify_once.static_ok")
            .expect("uk_verify_once metric should be recorded for seed 0");
        assert_eq!(once_metric.count, 1);
    }

    // 3. uk_verify_once returning false fails both single and multi-seed
    let fail_path = temp_dir.join("verify_once_fail.rb");
    std::fs::write(
        &fail_path,
        r#"
def update; end
def draw; cls(0); end
def uk_verify_once
  false
end
"#,
    )
    .unwrap();
    let single_err = verify_ruby_script_file_headless_with_report(
        &fail_path,
        3,
        false,
        &[],
        &BTreeMap::new(),
        &HeadlessReplayOptions::default(),
    )
    .unwrap_err();
    assert!(single_err.contains("uk_verify_once") && single_err.contains("returned false"));

    let multi_err = verify_ruby_script_file_headless_multi_seed(
        &fail_path,
        3,
        false,
        &[],
        &BTreeMap::new(),
        &[10, 20, 30],
        &HeadlessReplayOptions::default(),
        2,
    )
    .unwrap_err();
    assert!(multi_err.contains("[seed=10]") && multi_err.contains("uk_verify_once"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_phase6_phase_a_parallel_determinism() {
    use std::collections::BTreeMap;

    let temp_dir = std::env::temp_dir().join(format!(
        "uk_phase6a_parallel_det_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let script_path = temp_dir.join("det_game.rb");
    std::fs::write(
        &script_path,
        r#"
$frame = 0
$score = 0
$hp = 3
$fval = 0.0
def update
  $frame += 1
  $score += rand(100) + rand(1..10)
  $fval += rand() + rand(0.5..1.5)
  if rand(15) == 0
    trace_event(:coin)
  end
  if $hp > 0 && rand(20) == 0
    $hp -= 1
    if $hp == 0
      trace_event(:dead)
      $hp = 3
    end
  end
end
def draw; cls(0); end
def check_balance
  { score: $score, fval: ($fval * 100).floor }
end
"#,
    )
    .unwrap();

    let seeds: Vec<u64> = (1..=8).collect();
    let opts = HeadlessReplayOptions {
        inputs: None,
        seed: None,
        trace_output: None,
        trace_vars: &[],
        stats: true,
        no_draw: true,
        stop_on_event: Vec::new(),
    };

    let report_j1 = verify_ruby_script_file_headless_multi_seed(
        &script_path,
        60,
        false,
        &[],
        &BTreeMap::new(),
        &seeds,
        &opts,
        1,
    )
    .expect("jobs=1 run should succeed");

    let report_j4 = verify_ruby_script_file_headless_multi_seed(
        &script_path,
        60,
        false,
        &[],
        &BTreeMap::new(),
        &seeds,
        &opts,
        4,
    )
    .expect("jobs=4 run should succeed");

    // Seed order must be preserved
    let order_j1: Vec<u64> = report_j1.seed_reports.iter().map(|(s, _)| *s).collect();
    let order_j4: Vec<u64> = report_j4.seed_reports.iter().map(|(s, _)| *s).collect();
    assert_eq!(order_j1, seeds);
    assert_eq!(order_j4, seeds);

    // MultiSeedStatsSummary must match identically between --jobs 1 and --jobs 4
    assert_eq!(report_j1.summary, report_j4.summary);

    // Verify seeds actually produced distinct scores (i.e. RNG is working per seed)
    let score_metric = report_j1
        .summary
        .hook_numeric_metrics
        .get("check_balance.score")
        .unwrap();
    assert!(score_metric.max > score_metric.min);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_phase6_phase_a_time_to_first_death() {
    use std::collections::BTreeMap;

    let temp_dir = std::env::temp_dir().join(format!(
        "uk_phase6a_ttfd_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    // 1. Single seed with multiple :dead events (auto-restart): only first frame is recorded
    let multi_death_path = temp_dir.join("multi_death.rb");
    std::fs::write(
        &multi_death_path,
        r#"
$f = 0
def update
  $f += 1
  if $f == 5 || $f == 12 || $f == 18
    trace_event(:dead)
  end
end
def draw; cls(0); end
"#,
    )
    .unwrap();

    let single = verify_ruby_script_file_headless_with_report(
        &multi_death_path,
        20,
        false,
        &[],
        &BTreeMap::new(),
        &HeadlessReplayOptions {
            inputs: None,
            seed: Some(1),
            trace_output: None,
            trace_vars: &[],
            stats: true,
            no_draw: true,
            stop_on_event: Vec::new(),
        },
    )
    .expect("single run should succeed");

    let st = single.stats.as_ref().unwrap();
    assert_eq!(st.first_death_frame, Some(5));
    assert_eq!(st.event_counts.get("dead").copied(), Some(3));
    let single_str = st.format_summary("multi_death.rb");
    assert!(
        single_str.contains("  time_to_first_death: 5f"),
        "expected time_to_first_death line, got:\n{}",
        single_str
    );

    // 2. Mixed dying & surviving seeds: verify death_seed_count and MetricStats
    let mixed_path = temp_dir.join("mixed_death.rb");
    std::fs::write(
        &mixed_path,
        r#"
$f = 0
$die_at = (rand(2) == 0) ? (4 + rand(10)) : nil
def update
  $f += 1
  if $die_at && ($f == $die_at || $f == $die_at + 5)
    trace_event(:dead)
  end
end
def draw; cls(0); end
"#,
    )
    .unwrap();

    let mixed_multi = verify_ruby_script_file_headless_multi_seed(
        &mixed_path,
        25,
        false,
        &[],
        &BTreeMap::new(),
        &(1..=10).collect::<Vec<u64>>(),
        &HeadlessReplayOptions {
            inputs: None,
            seed: None,
            trace_output: None,
            trace_vars: &[],
            stats: true,
            no_draw: true,
            stop_on_event: Vec::new(),
        },
        4,
    )
    .expect("mixed multi-seed run should succeed");

    assert!(mixed_multi.summary.death_seed_count > 0);
    assert!(mixed_multi.summary.death_seed_count < 10);
    let ttfd = mixed_multi
        .summary
        .time_to_first_death
        .as_ref()
        .expect("time_to_first_death should be Some");
    assert_eq!(ttfd.count, mixed_multi.summary.death_seed_count);
    let mixed_str = mixed_multi.summary.format_summary("mixed_death.rb");
    assert!(
        mixed_str.contains(&format!(
            "(dead_seeds={}/10)",
            mixed_multi.summary.death_seed_count
        )),
        "expected dead_seeds fraction in summary:\n{}",
        mixed_str
    );

    // 3. Exact aggregate verification for dying + surviving seeds
    let mut s1 = StatsCollector { enabled: true, total_frames: 20, first_death_frame: Some(4), ..Default::default() };
    let s2 = StatsCollector { enabled: true, total_frames: 20, first_death_frame: None, ..Default::default() };
    let mut s3 = StatsCollector { enabled: true, total_frames: 20, first_death_frame: Some(8), ..Default::default() };
    let s4 = StatsCollector { enabled: true, total_frames: 20, first_death_frame: None, ..Default::default() };
    let mut s5 = StatsCollector { enabled: true, total_frames: 20, first_death_frame: Some(12), ..Default::default() };
    s1.event_counts.insert("dead".to_string(), 2);
    s3.event_counts.insert("dead".to_string(), 1);
    s5.event_counts.insert("dead".to_string(), 3);

    let agg = MultiSeedStatsSummary::aggregate(&[s1, s2, s3, s4, s5], 20, true);
    assert_eq!(agg.death_seed_count, 3);
    assert_eq!(
        agg.time_to_first_death,
        Some(MetricStats {
            count: 3,
            mean: 8.0,
            min: 4.0,
            max: 12.0,
            median: 8.0,
        })
    );
    let agg_str = agg.format_summary("exact.rb");
    assert!(
        agg_str.contains(
            "  time_to_first_death(f): mean=8.00, min=4.00, max=12.00, median=8.00 (dead_seeds=3/5)"
        ),
        "unexpected summary:\n{}",
        agg_str
    );

    // 4. When no seed emits :dead, time_to_first_death line is omitted
    let no_death = MultiSeedStatsSummary::aggregate(
        &[
            StatsCollector { enabled: true, total_frames: 20, ..Default::default() },
            StatsCollector { enabled: true, total_frames: 20, ..Default::default() },
        ],
        20,
        true,
    );
    assert_eq!(no_death.death_seed_count, 0);
    assert!(no_death.time_to_first_death.is_none());
    assert!(!no_death.format_summary("no_death.rb").contains("time_to_first_death"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_phase6_phase_c_button_symbol_static_warnings() {
    let bad_src = r#"
def my_btn(x); false; end
def btn(x); false; end
# btn(:commented_out)
s = "btnp(:in_string)"
my_btn(:not_engine_btn)
if btn(:left) && btnp(1)
  puts "ok"
end
if btn(:key_backspace) || btnp(:a) || btn :foo
  puts "bad"
end
"#;
    let warnings = collect_invalid_button_symbol_warnings(bad_src);
    assert_eq!(warnings.len(), 3, "expected 3 warnings, got: {:?}", warnings);
    assert!(warnings.iter().any(|w| w.contains(":key_backspace") && w.contains("btn()")));
    assert!(warnings.iter().any(|w| w.contains(":a") && w.contains("btnp()")));
    assert!(warnings.iter().any(|w| w.contains(":foo") && w.contains("btn()")));
    assert!(!warnings.iter().any(|w| w.contains(":commented_out")));
    assert!(!warnings.iter().any(|w| w.contains(":in_string")));
    assert!(!warnings.iter().any(|w| w.contains(":not_engine_btn")));

    let full_script = r#"
def update
  if false
    @x = 1 if btn(:key_backspace)
  end
  @y = 1 if btnp(:left)
end
def draw; cls(0); end
"#;
    let headless_warnings = verify_ruby_script_headless_with_warnings(full_script, 5, false).unwrap();
    assert!(
        headless_warnings
            .iter()
            .any(|w| w.contains("Undefined button symbol :key_backspace")),
        "expected headless warning, got: {:?}",
        headless_warnings
    );
}

#[test]
fn test_phase6_phase_c_map_special_char_alias_warnings() {
    let mut names = HashMap::new();
    names.insert("wall".to_string(), vec![1]);
    names.insert("spawn".to_string(), vec![2]);
    let empty_aliases = HashMap::new();

    let tail = r#"
@SPRITE :wall 8x8
77777777
77777777
77777777
77777777
77777777
77777777
77777777
77777777

@MAP :stage1
# normal comment
W = :wall
# = :wall
#=:wall
#:wall
WW
WW

@MAP :stage2
@ = :spawn
WW
"#;
    let (store, _aliases) = parse_tail_maps_and_objects(tail, &empty_aliases, &names);
    assert_eq!(store.warnings.len(), 4, "expected 4 warnings, got: {:?}", store.warnings);
    assert_eq!(
        store
            .warnings
            .iter()
            .filter(|w| w.contains("`#` is discouraged"))
            .count(),
        3
    );
    assert_eq!(
        store
            .warnings
            .iter()
            .filter(|w| w.contains("`@` cannot be used"))
            .count(),
        1
    );

    let clean_tail = r#"
@SPRITE :wall 8x8
77777777
77777777
77777777
77777777
77777777
77777777
77777777
77777777

@MAP :stage1
# normal comment
W = :wall
WW
"#;
    let (clean_store, _) = parse_tail_maps_and_objects(clean_tail, &empty_aliases, &names);
    assert!(clean_store.warnings.is_empty(), "unexpected warnings: {:?}", clean_store.warnings);
}

#[test]
fn test_phase6_phase_c_map_grid_cli_and_layout() {
    let parsed = cli::parse_cli_args(
        ["uk", "map", "game.rb", "-s", "--grid", "3x2"].map(String::from),
    )
    .unwrap();
    assert_eq!(
        parsed,
        cli::CliAction::PreviewMap {
            script_path: std::path::PathBuf::from("game.rb"),
            target: None,
            output: Some(cli::OutputTarget::Auto),
            scale: None,
            grid: Some((3, 2)),
            check_only: false,
            quiet: false,
        }
    );

    let parsed_eq = cli::parse_cli_args(
        ["uk", "map", "game.rb", "--grid=2X3", "--check"].map(String::from),
    )
    .unwrap();
    match parsed_eq {
        cli::CliAction::PreviewMap { grid, check_only, .. } => {
            assert_eq!(grid, Some((2, 3)));
            assert!(check_only);
        }
        other => panic!("unexpected action: {:?}", other),
    }

    assert!(cli::parse_cli_args(["uk", "map", "--grid", "0x2"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "map", "--grid", "3x0"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "map", "--grid", "bad"].map(String::from)).is_err());

    // Layout dimensions: 4 maps in 2x2 grid vs vertical stack
    let tmp_dir = std::env::temp_dir().join("usakame_test_phase6_c_grid");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let rb_path = tmp_dir.join("multi.rb");
    std::fs::write(
        &rb_path,
        r#"def draw; cls(0); end
__END__
@SPRITE 1 8x8
77777777
77777777
77777777
77777777
77777777
77777777
77777777
77777777

@MAP :s1
11111111111111111111
11111111111111111111
11111111111111111111
11111111111111111111

@MAP :s2
11111111111111111111
11111111111111111111
11111111111111111111
11111111111111111111

@MAP :s3
11111111111111111111
11111111111111111111
11111111111111111111
11111111111111111111

@MAP :s4
11111111111111111111
11111111111111111111
11111111111111111111
11111111111111111111
"#,
    )
    .unwrap();

    let stack_png = tmp_dir.join("stack.png");
    let grid_png = tmp_dir.join("grid.png");
    let overflow_png = tmp_dir.join("overflow.png");

    preview::cmd_preview_map(&rb_path, None, Some(&stack_png), Some(2), None, false, true).unwrap();
    preview::cmd_preview_map(&rb_path, None, Some(&grid_png), Some(2), Some((2, 2)), false, true).unwrap();
    // 4 maps in 2x1 should auto-add a row to fit all 4 maps
    preview::cmd_preview_map(&rb_path, None, Some(&overflow_png), Some(2), Some((2, 1)), false, true).unwrap();

    let stack_info = png::Decoder::new(std::fs::File::open(&stack_png).unwrap())
        .read_info()
        .unwrap();
    let grid_info = png::Decoder::new(std::fs::File::open(&grid_png).unwrap())
        .read_info()
        .unwrap();
    let overflow_info = png::Decoder::new(std::fs::File::open(&overflow_png).unwrap())
        .read_info()
        .unwrap();

    assert!(grid_info.info().width > stack_info.info().width);
    assert!(grid_info.info().height < stack_info.info().height);
    assert_eq!(grid_info.info().width, overflow_info.info().width);
    assert_eq!(grid_info.info().height, overflow_info.info().height);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_phase6_phase_c_objects_tile_overlap_detection() {
    let mut names = HashMap::new();
    names.insert("wall".to_string(), vec![1]);
    let empty_aliases = HashMap::new();
    let tail = r#"
@MAP :s1
W = :wall
WWW
W.W
WWW

@OBJECTS :s1
player 1 1
enemy 0 0
coin 2 1
"#;
    let (store, _) = parse_tail_maps_and_objects(tail, &empty_aliases, &names);
    let overlaps = store.find_object_tile_overlaps();
    assert_eq!(overlaps.len(), 2, "expected 2 overlaps, got: {:?}", overlaps);
    assert_eq!(overlaps[0].map_name, "s1");
    assert_eq!(overlaps[0].obj_type, "enemy");
    assert_eq!((overlaps[0].x, overlaps[0].y, overlaps[0].tile_id), (0, 0, 1));
    assert_eq!(overlaps[1].obj_type, "coin");
    assert_eq!((overlaps[1].x, overlaps[1].y, overlaps[1].tile_id), (2, 1, 1));
}

#[test]
fn test_phase6_phase_c_capture_on_cli_parsing() {
    let parsed = cli::parse_cli_args(
        ["uk", "run", "game.rb", "--capture-on", ":boss_spawn,upgrade,boss_spawn"]
            .map(String::from),
    )
    .unwrap();
    match parsed {
        cli::CliAction::Run {
            capture_on,
            screenshot_frames,
            screenshot_strip,
            ..
        } => {
            assert_eq!(capture_on, vec!["boss_spawn".to_string(), "upgrade".to_string()]);
            assert_eq!(screenshot_frames, 600);
            assert!(!screenshot_strip);
        }
        other => panic!("unexpected action: {:?}", other),
    }

    let parsed_strip = cli::parse_cli_args(
        ["uk", "run", "game.rb", "--capture-on=phase2", "--strip", "-f", "300"]
            .map(String::from),
    )
    .unwrap();
    match parsed_strip {
        cli::CliAction::Run {
            capture_on,
            screenshot_frames,
            screenshot_strip,
            ..
        } => {
            assert_eq!(capture_on, vec!["phase2".to_string()]);
            assert_eq!(screenshot_frames, 300);
            assert!(screenshot_strip);
        }
        other => panic!("unexpected action: {:?}", other),
    }

    assert!(cli::parse_cli_args(["uk", "run", "game.rb", "--capture-on="].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "run", "game.rb", "--capture-on"].map(String::from)).is_err());
}

#[test]
fn test_capture_pad_cli_parsing() {
    let parsed_default = cli::parse_cli_args(
        ["uk", "run", "game.rb", "--capture-on", "parry", "--strip"]
            .map(String::from),
    )
    .unwrap();
    match parsed_default {
        cli::CliAction::Run { capture_pad, .. } => assert_eq!(capture_pad, 2),
        other => panic!("unexpected action: {:?}", other),
    }

    let parsed_custom = cli::parse_cli_args(
        ["uk", "run", "game.rb", "--capture-on", "parry", "--strip", "--capture-pad", "4"]
            .map(String::from),
    )
    .unwrap();
    match parsed_custom {
        cli::CliAction::Run { capture_pad, .. } => assert_eq!(capture_pad, 4),
        other => panic!("unexpected action: {:?}", other),
    }

    let parsed_eq_zero = cli::parse_cli_args(
        ["uk", "run", "game.rb", "--capture-on=parry", "--strip", "--capture-pad=0"]
            .map(String::from),
    )
    .unwrap();
    match parsed_eq_zero {
        cli::CliAction::Run { capture_pad, .. } => assert_eq!(capture_pad, 0),
        other => panic!("unexpected action: {:?}", other),
    }

    assert!(cli::parse_cli_args(["uk", "run", "game.rb", "--capture-pad"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "run", "game.rb", "--capture-pad=-1"].map(String::from)).is_err());
    assert!(cli::parse_cli_args(["uk", "run", "game.rb", "--capture-pad=abc"].map(String::from)).is_err());
}

#[test]
fn test_capture_on_strip_window_pre_post_and_overlap() {
    // 1. pad = 0: records only the exact event frame
    let mut win0 = CaptureOnStripWindow::new(0, 2, 2);
    for f in 1..=5 {
        win0.on_frame(f, 2, 2, vec![f as u8; 16], f == 3);
        assert!(!win0.is_pending_post());
    }
    let f0: Vec<u64> = win0.frames.iter().map(|(f, _)| *f).collect();
    assert_eq!(f0, vec![3]);

    // 2. pad = 2: captures 2 pre-event + event + 2 post-event frames and waits for post frames
    let mut win2 = CaptureOnStripWindow::new(2, 2, 2);
    win2.on_frame(1, 2, 2, vec![1; 16], false);
    win2.on_frame(2, 2, 2, vec![2; 16], false);
    win2.on_frame(3, 2, 2, vec![3; 16], false);
    assert!(!win2.is_pending_post());

    // Event fires at frame 4 -> pre-ring [2, 3] + frame 4, post_remaining = 2
    win2.on_frame(4, 2, 2, vec![4; 16], true);
    assert!(win2.is_pending_post());

    // Frame 5 (post 1)
    win2.on_frame(5, 2, 2, vec![5; 16], false);
    assert!(win2.is_pending_post());

    // Frame 6 (post 2) -> countdown completes
    win2.on_frame(6, 2, 2, vec![6; 16], false);
    assert!(!win2.is_pending_post());

    let f2: Vec<u64> = win2.frames.iter().map(|(f, _)| *f).collect();
    assert_eq!(f2, vec![2, 3, 4, 5, 6]);

    // 3. Overlapping events: second event at frame 5 extends post window to frame 7 without duplicates
    let mut win_overlap = CaptureOnStripWindow::new(2, 2, 2);
    for f in 1..=7 {
        let fired = f == 4 || f == 5;
        win_overlap.on_frame(f, 2, 2, vec![f as u8; 16], fired);
        if f >= 4 && f < 7 {
            assert!(win_overlap.is_pending_post(), "expected pending post at frame {}", f);
        }
    }
    assert!(!win_overlap.is_pending_post());
    let f_ov: Vec<u64> = win_overlap.frames.iter().map(|(f, _)| *f).collect();
    assert_eq!(f_ov, vec![2, 3, 4, 5, 6, 7]);

    // 4. Early event at frame 1 (fewer than pad pre-frames) & dimension change reset
    let mut win_early = CaptureOnStripWindow::new(2, 2, 2);
    win_early.on_frame(1, 2, 2, vec![1; 16], true);
    win_early.on_frame(2, 2, 2, vec![2; 16], false);
    win_early.on_frame(3, 2, 2, vec![3; 16], false);
    assert!(!win_early.is_pending_post());
    assert_eq!(
        win_early.frames.iter().map(|(f, _)| *f).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    // Dimension change clears buffered frames
    win_early.on_frame(4, 4, 4, vec![4; 64], false);
    assert!(win_early.frames.is_empty());
    assert!(!win_early.is_pending_post());
}

#[test]
fn test_phase6_phase_d_opaque_frame_alpha_protection() {
    // 半透明ピクセル（例: alpha=191 や alpha=0）が仮想画面バッファに残っていても、
    // PNG / GIF 出力時には黒背景と合成されて全ピクセル alpha=255 に保護されること
    let mut raw_rgba = Vec::new();
    // y=0 (OpenGL下段): 半透明 [100, 200, 50, 128], 完全透明 [80, 90, 100, 0]
    raw_rgba.extend_from_slice(&[100, 200, 50, 128]);
    raw_rgba.extend_from_slice(&[80, 90, 100, 0]);
    // y=1 (OpenGL上段): 不透明 [29, 43, 83, 255], 半透明 [20, 40, 60, 191]
    raw_rgba.extend_from_slice(&[29, 43, 83, 255]);
    raw_rgba.extend_from_slice(&[20, 40, 60, 191]);

    let (png_bytes, w, h) =
        encode_screenshot_png(&raw_rgba, 2, 2, 1).expect("PNG encode should succeed");
    assert_eq!((w, h), (2, 2));

    let decoder = png::Decoder::new(&png_bytes[..]);
    let mut reader = decoder.read_info().expect("PNG read info should succeed");
    let mut buf = vec![0u8; reader.output_buffer_size()];
    reader.next_frame(&mut buf).expect("PNG decode should succeed");

    // 1行目: (29, 43, 83, 255), (15, 30, 45, 255)
    assert_eq!(&buf[0..4], &[29, 43, 83, 255]);
    assert_eq!(&buf[4..8], &[15, 30, 45, 255]);
    // 2行目: (50, 100, 25, 255), (0, 0, 0, 255)
    assert_eq!(&buf[8..12], &[50, 100, 25, 255]);
    assert_eq!(&buf[12..16], &[0, 0, 0, 255]);

    // GifRecorder::push_rgba_flipped でも同様に全ピクセル alpha=255 に保護されること
    let mut gif = GifRecorder::new(2, 2, 4);
    gif.push_rgba_flipped(&raw_rgba, 2, 2);
    assert_eq!(gif.len(), 1);
    let frame = &gif.frames[0];
    assert_eq!(&frame[0..4], &[29, 43, 83, 255]);
    assert_eq!(&frame[4..8], &[15, 30, 45, 255]);
    assert_eq!(&frame[8..12], &[50, 100, 25, 255]);
    assert_eq!(&frame[12..16], &[0, 0, 0, 255]);
}

#[test]
fn test_bg_no_draw_skips_decode_and_validates_header() {
    let temp_dir = std::env::temp_dir().join("usakame_test_bg_no_draw");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let jpg_bytes = include_bytes!("../assets/bg/sky.jpg");
    std::fs::write(temp_dir.join("valid.jpg"), jpg_bytes).unwrap();
    std::fs::write(temp_dir.join("invalid.jpg"), b"not a valid jpeg file").unwrap();

    // PNG ヘッダ検証用ファイル
    let (png_bytes, _, _) = encode_screenshot_png(&[255, 0, 0, 255], 1, 1, 1).unwrap();
    std::fs::write(temp_dir.join("valid.png"), &png_bytes).unwrap();

    let tail = "@BG :ok_jpg valid.jpg\n@BG :ok_png valid.png\n@BG :bad_jpg invalid.jpg\n";
    let bgs = bg::parse_tail_bgs_with_options(tail, Some(&temp_dir), true);

    let ok_jpg = bgs.get("ok_jpg").expect("valid.jpg should pass header check");
    assert!(
        ok_jpg.rgba.is_empty(),
        "no-draw mode should skip pixel decoding and keep rgba empty"
    );

    let ok_png = bgs.get("ok_png").expect("valid.png should pass header check");
    assert_eq!((ok_png.width, ok_png.height), (1, 1));
    assert!(ok_png.rgba.is_empty());

    assert!(
        !bgs.contains_key("bad_jpg"),
        "invalid.jpg should fail header validation in no-draw mode"
    );

    // validate_image_header 単体テスト
    assert!(bg::validate_image_header(jpg_bytes, Some(ImageFormat::Jpeg)).is_ok());
    assert!(bg::validate_image_header(&png_bytes, Some(ImageFormat::Png)).is_ok());
    assert!(bg::validate_image_header(b"GIF89a\x10\x00\x20\x00", Some(ImageFormat::Gif)).is_ok());
    assert!(bg::validate_image_header(&[b'B', b'M', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], Some(ImageFormat::Bmp)).is_ok());
    assert!(bg::validate_image_header(b"invalid", Some(ImageFormat::Jpeg)).is_err());
    assert!(bg::validate_image_header(b"invalid", None).is_err());

    // ヘッドレス検証 API (no_draw: true, 単一 & 並列 multi_seed) の結合テスト
    let script_path = temp_dir.join("bg_no_draw_game.rb");
    let script = r#"
def update
end
def draw
  cls(0)
  bg(:ok_jpg)
end
__END__
@BG :ok_jpg valid.jpg
"#;
    std::fs::write(&script_path, script).unwrap();

    let single_opts = HeadlessReplayOptions {
        no_draw: true,
        ..HeadlessReplayOptions::default()
    };
    let report = verify_ruby_script_file_headless_with_report(
        &script_path,
        10,
        false,
        &[],
        &std::collections::BTreeMap::new(),
        &single_opts,
    )
    .expect("single-seed no_draw with @BG should succeed");
    assert!(report.warnings.is_empty());

    let multi_opts = HeadlessReplayOptions {
        no_draw: true,
        stats: true,
        ..HeadlessReplayOptions::default()
    };
    let multi_report = verify_ruby_script_file_headless_multi_seed(
        &script_path,
        10,
        false,
        &[],
        &std::collections::BTreeMap::new(),
        &[1, 2, 3, 4],
        &multi_opts,
        2,
    )
    .expect("multi-seed no_draw with @BG should succeed");
    assert_eq!(multi_report.seed_reports.len(), 4);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_bg_decode_cache_and_thread_safety() {
    let temp_dir = std::env::temp_dir().join("usakame_test_bg_cache");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let jpg_bytes = include_bytes!("../assets/bg/city.jpg");
    std::fs::write(temp_dir.join("cached_city.jpg"), jpg_bytes).unwrap();

    let tail = "@BG :city cached_city.jpg\n";
    let bgs1 = bg::parse_tail_bgs(tail, Some(&temp_dir));
    let img1 = bgs1.get("city").expect("first load should succeed");
    assert_eq!((img1.width, img1.height), (448, 256));
    assert_eq!(img1.rgba.len(), 448 * 256 * 4);

    let bgs2 = bg::parse_tail_bgs(tail, Some(&temp_dir));
    let img2 = bgs2.get("city").expect("second load should succeed");
    assert!(
        std::sync::Arc::ptr_eq(&img1.rgba, &img2.rgba),
        "repeated file load should share decoded rgba buffer via process cache"
    );

    // Base64 インライン版でも同一バイト列キャッシュが効くこと
    let inlined = bundle::inline_bank_file_paths_in_tail(tail, &temp_dir);
    let b64_1 = bg::parse_tail_bgs(&inlined, None);
    let b64_2 = bg::parse_tail_bgs(&inlined, None);
    let b64_img1 = b64_1.get("city").expect("base64 load 1 should succeed");
    let b64_img2 = b64_2.get("city").expect("base64 load 2 should succeed");
    assert!(
        std::sync::Arc::ptr_eq(&b64_img1.rgba, &b64_img2.rgba),
        "repeated base64 load should share decoded rgba buffer via process cache"
    );

    // 複数スレッドからの同時アクセスでも安全に同一キャッシュを共有すること
    let thread_results: Vec<bg::BgImage> = std::thread::scope(|s| {
        let mut handles = Vec::new();
        for _ in 0..4 {
            let dir_ref = &temp_dir;
            handles.push(s.spawn(move || {
                let bgs = bg::parse_tail_bgs(tail, Some(dir_ref));
                bgs.get("city").expect("thread load should succeed").clone()
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for t_img in &thread_results {
        assert!(std::sync::Arc::ptr_eq(&img1.rgba, &t_img.rgba));
    }

    // 描画あり (--no-draw なし) の並列 multi_seed 実行も安全に通ること
    let script_path = temp_dir.join("bg_draw_game.rb");
    let script = r#"
def update
end
def draw
  cls(0)
  bg(:city)
end
__END__
@BG :city cached_city.jpg
"#;
    std::fs::write(&script_path, script).unwrap();
    let multi_opts = HeadlessReplayOptions {
        no_draw: false,
        stats: true,
        ..HeadlessReplayOptions::default()
    };
    let multi_report = verify_ruby_script_file_headless_multi_seed(
        &script_path,
        10,
        false,
        &[],
        &std::collections::BTreeMap::new(),
        &[1, 2, 3, 4],
        &multi_opts,
        4,
    )
    .expect("multi-seed with draw and @BG cache should succeed");
    assert_eq!(multi_report.seed_reports.len(), 4);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

fn encode_test_rgba_png(width: u32, height: u32) -> Vec<u8> {
    let rgba = vec![128u8; (width as usize) * (height as usize) * 4];
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&rgba).unwrap();
    }
    out
}

fn encode_test_rgb_jpeg(width: u32, height: u32) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
    for y in 0..height {
        for x in 0..width {
            rgb.push(((x * 3) % 256) as u8);
            rgb.push(((y * 5) % 256) as u8);
            rgb.push(140);
        }
    }
    let mut out = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
    encoder
        .encode(&rgb, width, height, image::ColorType::Rgb8)
        .unwrap();
    out
}

#[test]
fn test_strict_bg_oversized_warnings_and_presets() {
    let temp_dir = std::env::temp_dir().join("usakame_test_strict_bg_warn");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    // 1. 600x600 PNG on default 256x256 virtual screen -> should emit [WARNING]
    let big_png = encode_test_rgba_png(600, 600);
    std::fs::write(temp_dir.join("big_bg.png"), &big_png).unwrap();
    let big_script_path = temp_dir.join("big_game.rb");
    std::fs::write(
        &big_script_path,
        r#"
def update
end
def draw
  cls(0)
  bg(:hero_bg)
end
__END__
@BG :hero_bg big_bg.png
"#,
    )
    .unwrap();

    let report = verify_ruby_script_file_headless_with_report(
        &big_script_path,
        5,
        false,
        &[],
        &std::collections::BTreeMap::new(),
        &HeadlessReplayOptions::default(),
    )
    .expect("big_game check should run");
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("[WARNING] Oversized @BG :hero_bg") && w.contains("600x600") && w.contains("uk pack --resize-bg")),
        "expected oversized @BG warning, got: {:?}",
        report.warnings
    );

    // 2. Oversized JPEG under --no-draw should also detect dimensions & warn
    let big_jpg = encode_test_rgb_jpeg(800, 600);
    std::fs::write(temp_dir.join("big_bg.jpg"), &big_jpg).unwrap();
    let jpg_script_path = temp_dir.join("big_jpg_game.rb");
    std::fs::write(
        &jpg_script_path,
        r#"
def update
end
def draw
  cls(0)
  bg(:night)
end
__END__
@BG :night big_bg.jpg
"#,
    )
    .unwrap();

    let no_draw_opts = HeadlessReplayOptions {
        no_draw: true,
        ..HeadlessReplayOptions::default()
    };
    let jpg_report = verify_ruby_script_file_headless_with_report(
        &jpg_script_path,
        5,
        false,
        &[],
        &std::collections::BTreeMap::new(),
        &no_draw_opts,
    )
    .expect("big_jpg_game --no-draw check should run");
    assert!(
        jpg_report
            .warnings
            .iter()
            .any(|w| w.contains("[WARNING] Oversized @BG :night") && w.contains("800x600")),
        "expected oversized JPEG @BG warning under --no-draw, got: {:?}",
        jpg_report.warnings
    );

    // 3. Normal scrolling 448x256 BG + built-in preset should NOT warn
    std::fs::write(temp_dir.join("sky_ok.jpg"), include_bytes!("../assets/bg/sky.jpg")).unwrap();
    let ok_script_path = temp_dir.join("ok_game.rb");
    std::fs::write(
        &ok_script_path,
        r#"
def update
end
def draw
  cls(0)
  bg(:custom_sky)
  bg(:forest)
end
__END__
@BG :custom_sky sky_ok.jpg
"#,
    )
    .unwrap();

    let ok_report = verify_ruby_script_file_headless_with_report(
        &ok_script_path,
        5,
        false,
        &[],
        &std::collections::BTreeMap::new(),
        &HeadlessReplayOptions::default(),
    )
    .expect("ok_game check should run");
    assert!(
        !ok_report
            .warnings
            .iter()
            .any(|w| w.contains("Oversized @BG")),
        "448x256 BG and built-in preset should not emit oversized warning, got: {:?}",
        ok_report.warnings
    );

    // 4. Custom config(width: 640, height: 480) scales the threshold -> 600x600 is within 2x (1280x960) and 4x area
    let hires_script_path = temp_dir.join("hires_game.rb");
    std::fs::write(
        &hires_script_path,
        r#"
config(width: 640, height: 480)
def update
end
def draw
  cls(0)
  bg(:hero_bg)
end
__END__
@BG :hero_bg big_bg.png
"#,
    )
    .unwrap();

    let hires_report = verify_ruby_script_file_headless_with_report(
        &hires_script_path,
        5,
        false,
        &[],
        &std::collections::BTreeMap::new(),
        &HeadlessReplayOptions::default(),
    )
    .expect("hires_game check should run");
    assert!(
        !hires_report
            .warnings
            .iter()
            .any(|w| w.contains("Oversized @BG")),
        "600x600 BG on 640x480 screen should not warn, got: {:?}",
        hires_report.warnings
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_pack_resize_bg_cli_and_inlining() {
    // CLI parsing for `uk pack` with --resize-bg and --max-bg-size
    let parsed_resize = cli::parse_cli_args(
        ["uk", "pack", "game.rb", "-o", "out.rb", "--resize-bg"].map(String::from),
    )
    .expect("should parse --resize-bg");
    match parsed_resize {
        cli::CliAction::Pack {
            script_path,
            output_path,
            resize_bg,
            max_bg_size,
        } => {
            assert_eq!(script_path, PathBuf::from("game.rb"));
            assert_eq!(output_path, Some(PathBuf::from("out.rb")));
            assert!(resize_bg);
            assert_eq!(max_bg_size, None);
        }
        other => panic!("unexpected action: {:?}", other),
    }

    let parsed_max = cli::parse_cli_args(
        ["uk", "pack", "game.rb", "--max-bg-size", "320x180"].map(String::from),
    )
    .expect("should parse --max-bg-size");
    match parsed_max {
        cli::CliAction::Pack {
            resize_bg,
            max_bg_size,
            ..
        } => {
            assert!(resize_bg);
            assert_eq!(max_bg_size, Some((320, 180)));
        }
        other => panic!("unexpected action: {:?}", other),
    }

    let temp_dir = std::env::temp_dir().join("usakame_test_pack_resize_bg");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    // 600x300 JPEG -> default 256x256 should resize to 256x128 (aspect preserved)
    let big_jpg = encode_test_rgb_jpeg(600, 300);
    std::fs::write(temp_dir.join("wide_bg.jpg"), &big_jpg).unwrap();
    // 100x100 PNG -> already within 256x256, should NOT be upscaled
    let small_png = encode_test_rgba_png(100, 100);
    std::fs::write(temp_dir.join("small_bg.png"), &small_png).unwrap();

    let script_path = temp_dir.join("game.rb");
    std::fs::write(
        &script_path,
        r#"
def update
end
def draw
  cls(0)
  bg(:wide)
  bg(:small)
end
__END__
@BG :wide wide_bg.jpg
@BG :small small_bg.png
"#,
    )
    .unwrap();

    // 1. Default cmd_pack preserves original 600x300 dimensions
    let packed_orig = temp_dir.join("packed_orig.rb");
    cli::cmd_pack(&script_path, Some(&packed_orig)).expect("default pack should succeed");
    let orig_src = std::fs::read_to_string(&packed_orig).unwrap();
    let (_, orig_tail) = bundle::split_ruby_source_and_tail(&orig_src);
    let orig_bgs = bg::parse_tail_bgs(orig_tail, None);
    let wide_orig = orig_bgs.get("wide").unwrap();
    assert_eq!((wide_orig.width, wide_orig.height), (600, 300));

    // 2. cmd_pack_with_options(resize_bg: true) resizes wide_bg to 256x128 and keeps small_bg at 100x100
    let packed_resized = temp_dir.join("packed_resized.rb");
    cli::cmd_pack_with_options(
        &script_path,
        Some(&packed_resized),
        &bundle::PackOptions {
            resize_bg: true,
            max_bg_size: None,
        },
    )
    .expect("pack --resize-bg should succeed");
    let resized_src = std::fs::read_to_string(&packed_resized).unwrap();
    assert!(!resized_src.contains("wide_bg.jpg"));
    assert!(!resized_src.contains("small_bg.png"));
    let (_, resized_tail) = bundle::split_ruby_source_and_tail(&resized_src);
    let resized_bgs = bg::parse_tail_bgs(resized_tail, None);
    let wide_resized = resized_bgs.get("wide").unwrap();
    assert_eq!((wide_resized.width, wide_resized.height), (256, 128));
    let small_kept = resized_bgs.get("small").unwrap();
    assert_eq!((small_kept.width, small_kept.height), (100, 100));

    // 3. Explicit --max-bg-size 128x128 resizes wide_bg to 128x64
    let packed_128 = temp_dir.join("packed_128.rb");
    cli::cmd_pack_with_options(
        &script_path,
        Some(&packed_128),
        &bundle::PackOptions {
            resize_bg: true,
            max_bg_size: Some((128, 128)),
        },
    )
    .expect("pack --max-bg-size 128x128 should succeed");
    let src_128 = std::fs::read_to_string(&packed_128).unwrap();
    let (_, tail_128) = bundle::split_ruby_source_and_tail(&src_128);
    let bgs_128 = bg::parse_tail_bgs(tail_128, None);
    let wide_128 = bgs_128.get("wide").unwrap();
    assert_eq!((wide_128.width, wide_128.height), (128, 64));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_current_scene_api_and_verify_hooks_with_scene() {
    use std::collections::BTreeMap;
    let temp_dir = std::env::temp_dir().join("usakame_test_current_scene_hooks");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    // 1. No active scene: current_scene is nil, 1-arg hooks receive nil
    let no_scene_path = temp_dir.join("no_scene.rb");
    std::fs::write(
        &no_scene_path,
        r#"
$seen_in_update = :unset
def update
  $seen_in_update = current_scene
end
def draw; cls(0); end
def uk_verify(scene)
  raise "expected nil scene" unless scene.nil?
  raise "expected nil current_scene" unless current_scene.nil?
  raise "expected nil in update" unless $seen_in_update.nil?
  true
end
def check_balance(scene)
  { has_scene: scene.nil? ? 0 : 1 }
end
"#,
    )
    .unwrap();
    let rep_no_scene = verify_ruby_script_file_headless_with_report(
        &no_scene_path,
        3,
        false,
        &[],
        &BTreeMap::new(),
        &HeadlessReplayOptions {
            stats: true,
            ..HeadlessReplayOptions::default()
        },
    )
    .expect("no-scene 1-arg hooks should succeed");
    let stats_no_scene = rep_no_scene.stats.unwrap();
    assert_eq!(stats_no_scene.verify_hook_results.len(), 2);

    // 2. Active class-based scene: 1-arg uk_verify_once(scene), uk_verify(scene), check_balance(scene)
    let scene_hooks_path = temp_dir.join("scene_hooks.rb");
    std::fs::write(
        &scene_hooks_path,
        r#"
class PlayScene
  attr_reader :px, :hp, :ticks
  def initialize
    @px = 10
    @hp = 3
    @ticks = 0
  end
  def update
    @ticks += 1
    @px += 2
    raise "current_scene mismatch" unless current_scene.is_a?(PlayScene) && current_scene.px == @px
  end
  def draw
    cls(1)
  end
end

def uk_verify_once(scene)
  raise "expected PlayScene in uk_verify_once" unless scene.is_a?(PlayScene)
  true
end

def uk_verify(scene)
  raise "expected PlayScene in uk_verify" unless scene.is_a?(PlayScene)
  raise "current_scene mismatch" unless current_scene.is_a?(PlayScene) && current_scene.px == scene.px
  raise "unexpected px=#{scene.px}" unless scene.px == 20
  true
end

def check_balance(scene)
  { px: scene.px, hp: scene.hp, ticks: scene.ticks }
end

run PlayScene.new
"#,
    )
    .unwrap();
    let rep_scene = verify_ruby_script_file_headless_with_report(
        &scene_hooks_path,
        5,
        false,
        &[],
        &BTreeMap::new(),
        &HeadlessReplayOptions {
            stats: true,
            ..HeadlessReplayOptions::default()
        },
    )
    .expect("1-arg scene hooks should succeed");
    let stats_scene = rep_scene.stats.unwrap();
    assert_eq!(stats_scene.verify_hook_results.len(), 3);
    assert_eq!(stats_scene.verify_hook_results[0].0, "uk_verify_once");
    assert_eq!(stats_scene.verify_hook_results[1].0, "uk_verify");
    assert_eq!(stats_scene.verify_hook_results[2].0, "check_balance");

    // 3. 0-arg backward compatibility with current_scene helper inside hook
    let zero_arg_path = temp_dir.join("zero_arg_hooks.rb");
    std::fs::write(
        &zero_arg_path,
        r#"
class MiniScene
  attr_reader :score
  def initialize
    @score = 42
  end
  def update; end
  def draw; cls(0); end
end

def uk_verify
  raise "expected MiniScene" unless current_scene.is_a?(MiniScene)
  true
end

def check_balance
  { score: current_scene.score }
end

run MiniScene.new
"#,
    )
    .unwrap();
    let rep_zero = verify_ruby_script_file_headless_with_report(
        &zero_arg_path,
        2,
        false,
        &[],
        &BTreeMap::new(),
        &HeadlessReplayOptions {
            stats: true,
            ..HeadlessReplayOptions::default()
        },
    )
    .expect("0-arg hooks with current_scene should succeed");
    assert_eq!(rep_zero.stats.unwrap().verify_hook_results.len(), 2);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_trace_vars_ivar_and_cli_parsing() {
    use std::collections::BTreeMap;
    let act = cli::parse_cli_args(
        [
            "uk",
            "check",
            "game.rb",
            "--trace",
            "trace.json",
            "--trace-vars",
            "@px,@py,score,$hp",
        ]
        .map(String::from),
    )
    .unwrap();
    match act {
        cli::CliAction::Check { trace_vars, .. } => {
            assert_eq!(
                trace_vars,
                vec![
                    "@px".to_string(),
                    "@py".to_string(),
                    "$score".to_string(),
                    "$hp".to_string(),
                ]
            );
        }
        other => panic!("unexpected action: {:?}", other),
    }

    let temp_dir = std::env::temp_dir().join("usakame_test_trace_vars_ivar");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    // Class-based scene with @px, @py and global $score
    let script_path = temp_dir.join("scene_trace.rb");
    let trace_path = temp_dir.join("trace.json");
    std::fs::write(
        &script_path,
        r#"
$score = 100
class HeroScene
  def initialize
    @px = 10
    @py = 20
  end
  def update
    @px += 5
    @py -= 2
    $score += 10
  end
  def draw
    cls(0)
  end
end
run HeroScene.new
"#,
    )
    .unwrap();

    let trace_vars = vec![
        "@px".to_string(),
        "@py".to_string(),
        "@missing".to_string(),
        "$score".to_string(),
    ];
    verify_ruby_script_file_headless_with_report(
        &script_path,
        3,
        false,
        &[],
        &BTreeMap::new(),
        &HeadlessReplayOptions {
            inputs: None,
            seed: Some(1),
            trace_output: Some(&trace_path),
            trace_vars: &trace_vars,
            stats: false,
            no_draw: true,
            stop_on_event: Vec::new(),
        },
    )
    .expect("trace_vars with @ivar should succeed");

    let trace_json = std::fs::read_to_string(&trace_path).unwrap();
    let parsed = save::SaveValue::from_json_str(&trace_json).unwrap();
    let frames = match parsed {
        save::SaveValue::Object(ref root) => match root.get("frames") {
            Some(save::SaveValue::Array(arr)) => arr.clone(),
            other => panic!("expected frames array, got {:?}", other),
        },
        other => panic!("expected root object, got {:?}", other),
    };
    assert_eq!(frames.len(), 3);
    if let save::SaveValue::Object(ref f0) = frames[0]
        && let Some(save::SaveValue::Object(vars0)) = f0.get("vars")
    {
        assert_eq!(vars0.get("@px"), Some(&save::SaveValue::Int(15)));
        assert_eq!(vars0.get("@py"), Some(&save::SaveValue::Int(18)));
        assert_eq!(vars0.get("@missing"), Some(&save::SaveValue::Null));
        assert_eq!(vars0.get("score"), Some(&save::SaveValue::Int(110)));
    } else {
        panic!("expected vars in frame 0: {:?}", frames[0]);
    }
    if let save::SaveValue::Object(ref f2) = frames[2]
        && let Some(save::SaveValue::Object(vars2)) = f2.get("vars")
    {
        assert_eq!(vars2.get("@px"), Some(&save::SaveValue::Int(25)));
        assert_eq!(vars2.get("@py"), Some(&save::SaveValue::Int(14)));
        assert_eq!(vars2.get("score"), Some(&save::SaveValue::Int(130)));
    } else {
        panic!("expected vars in frame 2: {:?}", frames[2]);
    }

    // Without active scene, @px should be Null
    let no_scene_path = temp_dir.join("no_scene_trace.rb");
    let no_scene_trace = temp_dir.join("no_scene_trace.json");
    std::fs::write(
        &no_scene_path,
        r#"
$score = 7
def update; end
def draw; cls(0); end
"#,
    )
    .unwrap();
    let vars_no_scene = vec!["@px".to_string(), "$score".to_string()];
    verify_ruby_script_file_headless_with_report(
        &no_scene_path,
        1,
        false,
        &[],
        &BTreeMap::new(),
        &HeadlessReplayOptions {
            inputs: None,
            seed: Some(1),
            trace_output: Some(&no_scene_trace),
            trace_vars: &vars_no_scene,
            stats: false,
            no_draw: true,
            stop_on_event: Vec::new(),
        },
    )
    .expect("trace_vars without scene should succeed");
    let ns_json = std::fs::read_to_string(&no_scene_trace).unwrap();
    let ns_parsed = save::SaveValue::from_json_str(&ns_json).unwrap();
    if let save::SaveValue::Object(ref root) = ns_parsed
        && let Some(save::SaveValue::Array(ns_frames)) = root.get("frames")
        && let save::SaveValue::Object(ref f0) = ns_frames[0]
        && let Some(save::SaveValue::Object(vars0)) = f0.get("vars")
    {
        assert_eq!(vars0.get("@px"), Some(&save::SaveValue::Null));
        assert_eq!(vars0.get("score"), Some(&save::SaveValue::Int(7)));
    } else {
        panic!("expected vars in no-scene trace: {:?}", ns_parsed);
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_stop_on_event_cli_parsing() {
    let parsed = cli::parse_cli_args(
        [
            "uk",
            "check",
            "game.rb",
            "--stop-on-event",
            ":clear, dead ,clear",
            "--frames",
            "1200",
        ]
        .map(String::from),
    )
    .unwrap();
    match parsed {
        cli::CliAction::Check {
            stop_on_event,
            frames,
            ..
        } => {
            assert_eq!(stop_on_event, vec!["clear".to_string(), "dead".to_string()]);
            assert_eq!(frames, 1200);
        }
        other => panic!("unexpected action: {:?}", other),
    }

    let parsed_eq = cli::parse_cli_args(
        [
            "uk",
            "check",
            "game.rb",
            "--stop-on-event=boss_dead,stage_clear",
            "--seeds",
            "1..5",
        ]
        .map(String::from),
    )
    .unwrap();
    match parsed_eq {
        cli::CliAction::Check {
            stop_on_event,
            seeds,
            ..
        } => {
            assert_eq!(
                stop_on_event,
                vec!["boss_dead".to_string(), "stage_clear".to_string()]
            );
            assert_eq!(seeds, Some(vec![1, 2, 3, 4, 5]));
        }
        other => panic!("unexpected action: {:?}", other),
    }

    assert!(
        cli::parse_cli_args(["uk", "check", "game.rb", "--stop-on-event="].map(String::from))
            .is_err()
    );
    assert!(
        cli::parse_cli_args(["uk", "check", "game.rb", "--stop-on-event", " , : "].map(String::from))
            .is_err()
    );
    assert!(
        cli::parse_cli_args(["uk", "check", "game.rb", "--stop-on-event"].map(String::from))
            .is_err()
    );
}

#[test]
fn test_stop_on_event_single_check_early_termination() {
    let temp_dir = std::env::temp_dir().join(format!("uk_stop_on_event_single_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let script_path = temp_dir.join("early_stop.rb");
    std::fs::write(
        &script_path,
        r#"
$f = 0
def update
  $f += 1
  trace_event(:tick)
  trace_event(:clear, { frame: $f }) if $f == 7
end
def draw
  cls(0)
end
def uk_verify
  { verified_at: $f }
end
"#,
    )
    .unwrap();

    // 1. Early stop with stats, trace_output, and post-loop uk_verify hook
    let trace_path = temp_dir.join("trace.json");
    let stop_events = vec!["clear".to_string(), "dead".to_string()];
    let report = verify_ruby_script_file_headless_with_report(
        &script_path,
        60,
        false,
        &[],
        &std::collections::BTreeMap::new(),
        &HeadlessReplayOptions {
            trace_output: Some(&trace_path),
            stats: true,
            no_draw: true,
            stop_on_event: stop_events.clone(),
            ..HeadlessReplayOptions::default()
        },
    )
    .expect("single check with --stop-on-event should succeed");

    assert_eq!(report.frames, 7);
    let st = report.stats.as_ref().expect("stats should be present");
    assert_eq!(st.total_frames, 7);
    assert_eq!(st.event_counts.get("clear").copied(), Some(1));
    assert_eq!(st.event_counts.get("tick").copied(), Some(7));
    assert_eq!(st.verify_hook_results.len(), 1);
    assert_eq!(st.verify_hook_results[0].0, "uk_verify");

    let trace_json = std::fs::read_to_string(&trace_path).unwrap();
    let parsed = save::SaveValue::from_json_str(&trace_json).unwrap();
    if let save::SaveValue::Object(ref root) = parsed
        && let Some(save::SaveValue::Array(frames)) = root.get("frames")
    {
        assert_eq!(frames.len(), 7);
    } else {
        panic!("expected 7 frames in trace JSON: {:?}", parsed);
    }

    // 2. Early stop without stats and without trace_output
    let report_no_stats = verify_ruby_script_file_headless_with_report(
        &script_path,
        60,
        false,
        &[],
        &std::collections::BTreeMap::new(),
        &HeadlessReplayOptions {
            stats: false,
            no_draw: true,
            stop_on_event: stop_events,
            ..HeadlessReplayOptions::default()
        },
    )
    .expect("single check without stats should also stop early");
    assert_eq!(report_no_stats.frames, 7);
    assert!(report_no_stats.stats.is_none());

    // 3. Non-matching event does not stop early
    let report_no_match = verify_ruby_script_file_headless_with_report(
        &script_path,
        20,
        false,
        &[],
        &std::collections::BTreeMap::new(),
        &HeadlessReplayOptions {
            stats: true,
            no_draw: true,
            stop_on_event: vec!["never_fired".to_string()],
            ..HeadlessReplayOptions::default()
        },
    )
    .expect("non-matching stop_on_event should run all frames");
    assert_eq!(report_no_match.frames, 20);
    assert_eq!(report_no_match.stats.as_ref().unwrap().total_frames, 20);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_stop_on_event_multi_seed_frame_stats() {
    let temp_dir = std::env::temp_dir().join(format!("uk_stop_on_event_seeds_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let script_path = temp_dir.join("multi_stop.rb");
    std::fs::write(
        &script_path,
        r#"
$f = 0
$target = 3 + rand(12)
$outcome = (rand(2) == 0) ? :clear : :dead

def update
  $f += 1
  if $f == $target
    trace_event($outcome)
  end
end

def draw
  cls(0)
end
"#,
    )
    .unwrap();

    let seeds = vec![1, 2, 3, 4, 5, 6];
    let multi_report = verify_ruby_script_file_headless_multi_seed(
        &script_path,
        30,
        false,
        &[],
        &std::collections::BTreeMap::new(),
        &seeds,
        &HeadlessReplayOptions {
            stats: true,
            no_draw: true,
            stop_on_event: vec!["clear".to_string(), "dead".to_string()],
            ..HeadlessReplayOptions::default()
        },
        2,
    )
    .expect("multi-seed check with --stop-on-event should succeed");

    assert_eq!(multi_report.seed_reports.len(), seeds.len());
    assert_eq!(multi_report.summary.frames_per_seed, 30);

    let mut per_seed_executed: Vec<f64> = Vec::new();
    for (_seed, rep) in &multi_report.seed_reports {
        assert!(
            rep.frames >= 3 && rep.frames < 30,
            "expected early stop in 3..30, got {}",
            rep.frames
        );
        let st = rep.stats.as_ref().expect("per-seed stats should exist");
        assert_eq!(st.total_frames, rep.frames as u64);
        per_seed_executed.push(rep.frames as f64);
    }

    let expected_stats = MetricStats::from_values(&per_seed_executed).unwrap();
    assert_eq!(multi_report.summary.total_frames, expected_stats);
    assert!(
        multi_report.summary.total_frames.max < 30.0,
        "summary max frames should reflect early stop, got {}",
        multi_report.summary.total_frames.max
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_array_slice_two_arg_and_range_compat() {
    let temp_dir = std::env::temp_dir().join(format!("uk_array_slice_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let script_path = temp_dir.join("array_slice.rb");
    std::fs::write(
        &script_path,
        r##"
def assert_eq(actual, expected, label)
  raise "#{label}: expected #{expected.inspect}, got #{actual.inspect}" unless actual == expected
end

def uk_verify_once(_scene)
  a = [10, 20, 30, 40, 50, 60, 70, 80]
  assert_eq(a[0], 10, "single idx")
  assert_eq(a[-1], 80, "neg idx")
  assert_eq(a[99], nil, "oob idx")
  assert_eq(a[0, 7], [10, 20, 30, 40, 50, 60, 70], "two-arg 0,7")
  assert_eq(a[2, 3], [30, 40, 50], "two-arg 2,3")
  assert_eq(a[-3, 2], [60, 70], "two-arg neg start")
  assert_eq(a[6, 10], [70, 80], "two-arg clamp len")
  assert_eq(a[8, 1], [], "two-arg start==len")
  assert_eq(a[9, 1], nil, "two-arg start>len")
  assert_eq(a[0, -1], nil, "two-arg neg len")
  assert_eq(a.slice(1, 3), [20, 30, 40], "slice 2-arg")
  assert_eq(a.slice(2), 30, "slice 1-arg")
  assert_eq(a[1..3], [20, 30, 40], "inclusive range")
  assert_eq(a[1...3], [20, 30], "exclusive range")
  assert_eq(a[-3..-1], [60, 70, 80], "neg range")
  assert_eq(a[5..2], [], "empty range")
  assert_eq(a[9..10], nil, "oob range")
  assert_eq(a.slice(0..2), [10, 20, 30], "slice range")
  { ok: 1 }
end

def update; end
def draw; cls(0); end
"##,
    )
    .unwrap();

    let report = verify_ruby_script_file_headless_with_report(
        &script_path,
        2,
        false,
        &[],
        &std::collections::BTreeMap::new(),
        &HeadlessReplayOptions {
            stats: true,
            no_draw: true,
            ..HeadlessReplayOptions::default()
        },
    )
    .expect("Array#[] / Array#slice compat test should succeed");
    assert_eq!(report.frames, 2);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_check_quiet_option_and_multi_seed_progress_format() {
    let parsed_short =
        cli::parse_cli_args(["uk", "check", "game.rb", "--seeds", "1..5", "-q"].map(String::from))
            .expect("-q should parse");
    match parsed_short {
        cli::CliAction::Check { quiet, seeds, .. } => {
            assert!(quiet);
            assert_eq!(seeds, Some(vec![1, 2, 3, 4, 5]));
        }
        other => panic!("expected Check, got {:?}", other),
    }

    let parsed_long = cli::parse_cli_args(
        ["uk", "check", "game.rb", "--seeds", "1..3", "--quiet"].map(String::from),
    )
    .expect("--quiet should parse");
    match parsed_long {
        cli::CliAction::Check { quiet, .. } => assert!(quiet),
        other => panic!("expected Check, got {:?}", other),
    }

    let parsed_default =
        cli::parse_cli_args(["uk", "check", "game.rb", "--seeds", "1..3"].map(String::from))
            .expect("default check should parse");
    match parsed_default {
        cli::CliAction::Check { quiet, .. } => assert!(!quiet),
        other => panic!("expected Check, got {:?}", other),
    }

    assert_eq!(
        format_multi_seed_progress(4, 20, 1.25),
        "[uk check --seeds] 4/20 seeds done (1.2s)"
    );
}

#[test]
fn test_v1_security_env_and_privileged_apis_hidden_in_normal_vm() {
    // 1. ENV constant must raise NameError in normal VM
    let env_script = "x = ENV";
    let (tail, mrb) = cli::compile_ruby_script_str(env_script).unwrap();
    let err = GameRuntime::new(&tail, &mrb, true)
        .err()
        .expect("Referencing ENV in normal VM must fail with NameError");
    assert!(
        err.full_message.contains("NameError") || err.title.contains("NameError"),
        "Expected NameError for ENV, got: {}",
        err.full_message
    );

    // 2. Deleted & internal-editor-only APIs must all raise NoMethodError in normal VM
    let blocked_calls = [
        r#"read_file("game.rb")"#,
        r#"save_file("tmp.txt", "x")"#,
        r#"save_sprite_pixels_in_place("game.rb", {})"#,
        r#"save_resource_bank("game.rb", 0)"#,
        r#"save_resource_map("game.rb", "")"#,
        r#"export_bank_sprites_text(0)"#,
        r#"load_resource_sprites("game.rb")"#,
        r#"load_resource_bank("game.rb")"#,
        r#"load_resource_palettes("game.rb")"#,
        r#"load_resource_sprite_palettes("game.rb")"#,
        r#"load_resource_map("game.rb")"#,
        r#"load_resource_map_dimensions("game.rb")"#,
        r#"load_resource_objects("game.rb")"#,
        r#"bank_to_b64_png([])"#,
        r#"load_bank(0, "game.rb")"#,
        r#"bank_size(0)"#,
        r#"get_bank_rect(0, 0, 0, 1, 1)"#,
        r#"update_bank_rect(0, 0, 0, 1, 1, [nil])"#,
        r#"update_bank(0, [])"#,
        r#"set_bank_pixel(0, 0, 0, 1)"#,
        r#"get_bank_pixel(0, 0, 0)"#,
        r#"get_bank_pixels(0)"#,
        r#"file_mtime("game.rb")"#,
        r#"is_resource_read_only("game.rb")"#,
        r#"resource_read_only?("game.rb")"#,
        r#"get_palette_color(0, 0)"#,
        r#"set_palette_color(1, 0, 255, 0, 0)"#,
        r#"copy_palette(0, 1)"#,
        r#"hsv_to_rgb(0, 100, 100)"#,
        r#"rgb_to_hsv(255, 0, 0)"#,
        r#"rectfill_rgb(0, 0, 10, 10, 255, 0, 0)"#,
        r#"draw_hsv_picker(0, 0, 10, 10, 12, 0, 4, 10, 0)"#,
        r#"key_chars()"#,
        r#"get_clipboard()"#,
        r#"clipboard_get()"#,
        r#"set_clipboard("x")"#,
        r#"clipboard_set("x")"#,
        r#"spawn_editor("spr", "game.rb")"#,
        r#"spawn_app("game.rb")"#,
        r#"llm_edit_sprite_start(8, 8, ":a", "", "", "hi")"#,
        r#"llm_edit_sprite_poll(1)"#,
        r#"llm_edit_sprite_cancel(1)"#,
    ];

    for call in blocked_calls {
        let (t, m) = cli::compile_ruby_script_str(call).unwrap();
        let err = GameRuntime::new(&t, &m, true)
            .err()
            .unwrap_or_else(|| panic!("Call `{}` must fail in normal VM", call));
        assert!(
            err.full_message.contains("NoMethodError") || err.title.contains("NoMethodError"),
            "Expected NoMethodError for `{}`, got: {}",
            call,
            err.full_message
        );
    }
}

#[test]
fn test_v1_builtin_sprite_editor_headless_and_in_place_save() {
    let temp_dir = std::env::temp_dir().join("uk_test_v1_builtin_sprite_editor");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let target_rb = temp_dir.join("sample.rb");
    let original = r#"# User game comment
def update
end

def draw
  cls(0)
  spr(:hero, 10, 10)
end

__END__
# Keep this sprite comment
@SPRITE :hero 4x4 # inline comment
....
.77.
.77.
....

# Keep this map comment
@MAP 0 0
0 0
"#;
    std::fs::write(&target_rb, original).unwrap();
    let target_str = target_rb.to_string_lossy().replace('\\', "/");

    // 1. Built-in sprite editor compiles and runs headlessly in internal_editor_mode
    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(
        cli::EMBEDDED_SPRITE_EDITOR,
        Some("sprite_editor.rb"),
    )
    .expect("EMBEDDED_SPRITE_EDITOR should compile");
    let mut editor_rt =
        GameRuntime::new_internal_editor(&tail, &mrb, true, &[target_str.clone()])
            .expect("Built-in sprite editor should initialize in internal_editor_mode");
    for _ in 0..5 {
        editor_rt.call_update_result().expect("editor update should succeed");
        editor_rt.call_draw_result().expect("editor draw should succeed");
    }

    // 2. save_sprite_pixels_in_place works non-destructively in internal_editor_mode
    let save_script = format!(
        r#"
$save_ok = save_sprite_pixels_in_place("{}", {{ 0 => [["8888", "8..8", "8..8", "8888"]] }})
"#,
        target_str
    );
    let (t_save, m_save) = cli::compile_ruby_script_str(&save_script).unwrap();
    let save_rt = GameRuntime::new_internal_editor(&t_save, &m_save, true, &[]).unwrap();
    assert_eq!(
        save_rt.vm.globals.get("$save_ok").map(|v| v.as_ref().clone()),
        Some(RObject::boolean(true))
    );

    let after = std::fs::read_to_string(&target_rb).unwrap();
    assert!(after.contains("# User game comment"));
    assert!(after.contains("# Keep this sprite comment"));
    assert!(after.contains("@SPRITE :hero 4x4 # inline comment"));
    assert!(after.contains("8888\n8..8\n8..8\n8888"));
    assert!(after.contains("# Keep this map comment\n@MAP 0 0\n0 0"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_preview_resolve_runnable_rb_path() {
    let temp_dir = std::env::temp_dir().join("uk_test_preview_run_path");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let game_rb = temp_dir.join("demo.rb");
    let game_spr = temp_dir.join("demo.spr");
    let orphan_spr = temp_dir.join("orphan.spr");
    std::fs::write(&game_rb, "def update; end").unwrap();
    std::fs::write(&game_spr, "@SPRITE 0\n").unwrap();
    std::fs::write(&orphan_spr, "@SPRITE 0\n").unwrap();

    assert_eq!(
        preview::resolve_runnable_rb_path(Some(&game_rb)),
        Some(game_rb.clone())
    );
    assert_eq!(
        preview::resolve_runnable_rb_path(Some(&game_spr)),
        Some(game_rb.clone())
    );
    assert_eq!(preview::resolve_runnable_rb_path(Some(&orphan_spr)), None);
    assert_eq!(preview::resolve_runnable_rb_path(None), None);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(not(target_arch = "wasm32"))]
fn zlib_compress_for_test(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_wasm_runtime_resolution_env_override_and_missing_error() {
    let temp_dir = std::env::temp_dir().join("uk_test_wasm_res_env");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let env_wasm_path = temp_dir.join("custom.wasm");
    let env_bytes = b"\0asm\x01\0\0\0ENV_OVERRIDE".to_vec();
    std::fs::write(&env_wasm_path, &env_bytes).unwrap();

    let exe_dir = temp_dir.join("exe");
    std::fs::create_dir_all(&exe_dir).unwrap();
    std::fs::write(exe_dir.join("uk.wasm"), b"\0asm\x01\0\0\0SIDE").unwrap();

    let embedded_bytes = b"\0asm\x01\0\0\0EMBEDDED";
    let embedded_zlib = zlib_compress_for_test(embedded_bytes);

    // Existing UK_WASM_PATH takes precedence over everything
    let resolved = cli::resolve_wasm_runtime_with(
        true,
        Some(env_wasm_path.to_str().unwrap()),
        Some(&exe_dir),
        &embedded_zlib,
        &temp_dir,
        None,
        |_, _| panic!("builder must not be called when UK_WASM_PATH exists"),
    )
    .expect("UK_WASM_PATH should resolve");
    assert_eq!(resolved, env_bytes);

    // Non-existent UK_WASM_PATH must return an explicit error instead of falling back
    let missing_path = temp_dir.join("does_not_exist.wasm");
    let err = cli::resolve_wasm_runtime_with(
        false,
        Some(missing_path.to_str().unwrap()),
        Some(&exe_dir),
        &embedded_zlib,
        &temp_dir,
        None,
        |_, _| panic!("builder must not be called on missing UK_WASM_PATH"),
    )
    .expect_err("missing UK_WASM_PATH must fail");
    assert!(
        err.contains("UK_WASM_PATH"),
        "error should mention UK_WASM_PATH: {}",
        err
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_wasm_runtime_resolution_side_by_side_both_modes() {
    let temp_dir = std::env::temp_dir().join("uk_test_wasm_res_sbs");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let exe_dir = temp_dir.join("bin");
    std::fs::create_dir_all(&exe_dir).unwrap();
    let sbs_bytes = b"\0asm\x01\0\0\0SIDE_BY_SIDE".to_vec();
    std::fs::write(exe_dir.join("uk.wasm"), &sbs_bytes).unwrap();

    let embedded_zlib = zlib_compress_for_test(b"\0asm\x01\0\0\0EMBEDDED");

    for prefer_release in [false, true] {
        let resolved = cli::resolve_wasm_runtime_with(
            prefer_release,
            None,
            Some(&exe_dir),
            &embedded_zlib,
            &temp_dir,
            None,
            |_, _| panic!("cargo builder must not be called when <exe_dir>/uk.wasm exists"),
        )
        .expect("side-by-side uk.wasm should resolve");
        assert_eq!(resolved, sbs_bytes);
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_wasm_runtime_resolution_embedded_zlib_both_modes() {
    let temp_dir = std::env::temp_dir().join("uk_test_wasm_res_embedded");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let empty_exe_dir = temp_dir.join("bin");
    std::fs::create_dir_all(&empty_exe_dir).unwrap();

    let raw_wasm = b"\0asm\x01\0\0\0RELEASE_EMBEDDED_PAYLOAD_12345".to_vec();
    let embedded_zlib = zlib_compress_for_test(&raw_wasm);

    for prefer_release in [false, true] {
        let resolved = cli::resolve_wasm_runtime_with(
            prefer_release,
            None,
            Some(&empty_exe_dir),
            &embedded_zlib,
            &temp_dir,
            None,
            |_, _| panic!("cargo builder must not be called when embedded WASM is present"),
        )
        .expect("embedded compressed WASM should decompress and resolve");
        assert_eq!(resolved, raw_wasm);
    }

    // Invalid magic inside embedded payload must return an error
    let bad_zlib = zlib_compress_for_test(b"NOT_A_WASM_BINARY");
    let err = cli::decompress_embedded_wasm(&bad_zlib)
        .expect_err("non-wasm payload should fail validation");
    assert!(err.contains("magic"), "unexpected error: {}", err);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_wasm_runtime_resolution_priority_order_and_dev_fallback() {
    let temp_dir = std::env::temp_dir().join("uk_test_wasm_res_priority");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let env_wasm_path = temp_dir.join("env.wasm");
    let env_bytes = b"\0asm\x01\0\0\0P1_ENV".to_vec();
    std::fs::write(&env_wasm_path, &env_bytes).unwrap();

    let exe_dir = temp_dir.join("exe");
    std::fs::create_dir_all(&exe_dir).unwrap();
    let sbs_bytes = b"\0asm\x01\0\0\0P2_SBS".to_vec();
    std::fs::write(exe_dir.join("uk.wasm"), &sbs_bytes).unwrap();

    let emb_bytes = b"\0asm\x01\0\0\0P3_EMB".to_vec();
    let emb_zlib = zlib_compress_for_test(&emb_bytes);

    let dev_dir = temp_dir.join("dev_repo");
    std::fs::create_dir_all(dev_dir.join("src")).unwrap();
    std::fs::write(dev_dir.join("Cargo.toml"), "[package]\nname = \"usakame\"\n").unwrap();
    std::fs::write(dev_dir.join("src").join("sound.rs"), "// sound\n").unwrap();
    let built_bytes = b"\0asm\x01\0\0\0P4_BUILT".to_vec();

    // Priority 1: UK_WASM_PATH beats side-by-side, embedded, and dev build
    let r1 = cli::resolve_wasm_runtime_with(
        true,
        Some(env_wasm_path.to_str().unwrap()),
        Some(&exe_dir),
        &emb_zlib,
        &temp_dir,
        Some(&dev_dir),
        |_, _| Ok(built_bytes.clone()),
    )
    .unwrap();
    assert_eq!(r1, env_bytes);

    // Priority 2: side-by-side beats embedded and dev build
    let r2 = cli::resolve_wasm_runtime_with(
        true,
        None,
        Some(&exe_dir),
        &emb_zlib,
        &temp_dir,
        Some(&dev_dir),
        |_, _| Ok(built_bytes.clone()),
    )
    .unwrap();
    assert_eq!(r2, sbs_bytes);

    // Priority 3: embedded beats dev build when side-by-side is absent
    let empty_exe_dir = temp_dir.join("empty_exe");
    std::fs::create_dir_all(&empty_exe_dir).unwrap();
    let r3 = cli::resolve_wasm_runtime_with(
        true,
        None,
        Some(&empty_exe_dir),
        &emb_zlib,
        &temp_dir,
        Some(&dev_dir),
        |_, _| Ok(built_bytes.clone()),
    )
    .unwrap();
    assert_eq!(r3, emb_bytes);

    // Priority 4: dev build is invoked when 1..3 are absent and Cargo.toml exists
    let mut called_release = None;
    let r4 = cli::resolve_wasm_runtime_with(
        true,
        None,
        Some(&empty_exe_dir),
        &[],
        &temp_dir,
        Some(&dev_dir),
        |work_dir, prefer_release| {
            assert_eq!(work_dir, dev_dir.as_path());
            called_release = Some(prefer_release);
            Ok(built_bytes.clone())
        },
    )
    .unwrap();
    assert_eq!(r4, built_bytes);
    assert_eq!(called_release, Some(true));

    // When 1..3 are absent AND no Cargo.toml exists, return helpful error without invoking cargo
    let no_src_dir = temp_dir.join("no_src");
    std::fs::create_dir_all(&no_src_dir).unwrap();
    let err = cli::resolve_wasm_runtime_with(
        false,
        None,
        Some(&empty_exe_dir),
        &[],
        &no_src_dir,
        None,
        |_, _| panic!("builder must not be called without Cargo.toml"),
    )
    .expect_err("should fail cleanly without source tree");
    assert!(err.contains("UK_WASM_PATH"), "error should include guidance: {}", err);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_license_and_third_party_licenses_files() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let license_path = manifest_dir.join("LICENSE");
    let third_party_path = manifest_dir.join("THIRD_PARTY_LICENSES.md");

    assert!(license_path.is_file(), "LICENSE must exist at repo root");
    assert!(
        third_party_path.is_file(),
        "THIRD_PARTY_LICENSES.md must exist at repo root"
    );

    let license_text = std::fs::read_to_string(&license_path).unwrap();
    assert!(license_text.contains("MIT License"));
    assert!(license_text.contains("Copyright (c) 2026 ongaeshi"));

    let third_party_text = std::fs::read_to_string(&third_party_path).unwrap();
    for keyword in [
        "MIT",
        "Twemoji",
        "CC-BY 4.0",
        "Misaki",
        "Shinonome",
        "macroquad",
        "mrubyedge",
    ] {
        assert!(
            third_party_text.contains(keyword),
            "THIRD_PARTY_LICENSES.md must mention `{}`",
            keyword
        );
    }
}

#[test]
fn test_export_web_and_build_generate_third_party_notices() {
    let temp_dir = std::env::temp_dir().join("uk_test_license_notices");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let script_a = temp_dir.join("game_a.rb");
    let script_b = temp_dir.join("game_b.rb");
    std::fs::write(
        &script_a,
        "config(title: \"Game A\")\ndef update; end\ndef draw; cls(1); end\n",
    )
    .unwrap();
    std::fs::write(
        &script_b,
        "config(title: \"Game B\")\ndef update; end\ndef draw; cls(2); end\n",
    )
    .unwrap();

    let dummy_wasm = b"\0asm\x01\0\0\0";

    // 1. Single-game uk export web auto-generates THIRD_PARTY_NOTICES.txt
    let single_out = temp_dir.join("web_single");
    cli::cmd_export_web_with_wasm(
        &single_out,
        &[script_a.clone()],
        cli::ThumbMode::None,
        60,
        None,
        None,
        None,
        false,
        &[],
        &[],
        dummy_wasm,
    )
    .expect("single web export should succeed");
    let single_notices_path = single_out.join(cli::RUNTIME_NOTICES_FILENAME);
    assert!(single_notices_path.is_file());
    let single_notices = std::fs::read_to_string(&single_notices_path).unwrap();
    for kw in [
        "MIT",
        "Twemoji",
        "CC-BY 4.0",
        "Misaki",
        "Shinonome",
        "macroquad",
        "mrubyedge",
    ] {
        assert!(
            single_notices.contains(kw),
            "web export notices missing `{}`",
            kw
        );
    }

    // 2. Multi-game uk export web also auto-generates THIRD_PARTY_NOTICES.txt
    let multi_out = temp_dir.join("web_multi");
    cli::cmd_export_web_with_wasm(
        &multi_out,
        &[script_a.clone(), script_b.clone()],
        cli::ThumbMode::None,
        60,
        Some("Test Portal"),
        None,
        None,
        false,
        &[],
        &[],
        dummy_wasm,
    )
    .expect("multi web export should succeed");
    let multi_notices_path = multi_out.join(cli::RUNTIME_NOTICES_FILENAME);
    assert!(multi_notices_path.is_file());
    assert_eq!(
        std::fs::read_to_string(&multi_notices_path).unwrap(),
        cli::EMBEDDED_RUNTIME_NOTICES
    );

    // 3. uk build auto-generates THIRD_PARTY_NOTICES.txt next to standalone binary
    let dummy_base_exe = temp_dir.join("dummy_uk_base.bin");
    std::fs::write(&dummy_base_exe, b"DUMMY_EXE_HEADER_BYTES").unwrap();
    let build_out_dir = temp_dir.join("build_dist");
    let built_bin = build_out_dir.join("my_game.exe");
    let res_path = cli::cmd_build_with_base_exe(&dummy_base_exe, &script_a, Some(&built_bin))
        .expect("cmd_build_with_base_exe should succeed");
    assert_eq!(res_path, built_bin);
    assert!(built_bin.is_file());
    let build_notices_path = build_out_dir.join(cli::RUNTIME_NOTICES_FILENAME);
    assert!(build_notices_path.is_file());
    let build_notices = std::fs::read_to_string(&build_notices_path).unwrap();
    assert!(build_notices.contains("Twemoji"));
    assert!(build_notices.contains("CC-BY 4.0"));
    assert!(build_notices.contains("MIT License"));

    // 4. uk licenses CLI parsing and file output
    assert_eq!(
        cli::parse_cli_args(["uk", "licenses"].map(String::from)).unwrap(),
        cli::CliAction::Licenses { output_path: None }
    );
    let custom_notices = temp_dir.join("nested").join("NOTICES.txt");
    assert_eq!(
        cli::parse_cli_args(
            ["uk", "licenses", "-o", custom_notices.to_str().unwrap()].map(String::from)
        )
        .unwrap(),
        cli::CliAction::Licenses {
            output_path: Some(custom_notices.clone())
        }
    );
    cli::cmd_licenses(Some(&custom_notices)).expect("cmd_licenses should write file");
    assert_eq!(
        std::fs::read_to_string(&custom_notices).unwrap(),
        cli::EMBEDDED_RUNTIME_NOTICES
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_public_api_frozen_and_documented_in_api_md() {
    use std::collections::BTreeSet;

    let (tail, mrb) = cli::compile_ruby_script_str_with_filename("", Some("api_audit.rb"))
        .expect("empty script should compile");
    let mut base_rite = mrubyedge::rite::load(&mrb).expect("rite load should succeed");
    let mut base_vm = VM::try_open(&mut base_rite).expect("base VM open should succeed");
    register_mrubyedge_compat(&mut base_vm).expect("compat init should succeed");
    let base_methods: BTreeSet<String> = base_vm
        .object_class
        .module
        .procs
        .borrow()
        .keys()
        .cloned()
        .collect();

    let rt = GameRuntime::new(&tail, &mrb, true).expect("headless runtime should init");
    let runtime_methods: BTreeSet<String> = rt
        .vm
        .object_class
        .module
        .procs
        .borrow()
        .keys()
        .cloned()
        .collect();

    let added_methods: BTreeSet<String> = runtime_methods
        .difference(&base_methods)
        .cloned()
        .collect();

    // Ruby standard compatibility helpers registered on Object (documented in docs/mrubyedge_api.md)
    let ruby_compat_helpers: BTreeSet<String> = [
        "!",
        "global_variables",
        "global_variable_get",
        "sin",
        "cos",
        "tan",
        "asin",
        "acos",
        "atan",
        "atan2",
        "sqrt",
        "cbrt",
        "exp",
        "log",
        "log2",
        "log10",
        "hypot",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let usakame_public_methods: BTreeSet<String> = added_methods
        .difference(&ruby_compat_helpers)
        .cloned()
        .collect();

    // Frozen v1.0 public API list on Object
    let expected_public_api: BTreeSet<String> = [
        // Lifecycle / System / Args / Debug / Random
        "config",
        "run",
        "scene",
        "current_scene",
        "restart",
        "reset",
        "fps",
        "arg",
        "srand",
        "trace",
        "trace_event",
        // Save
        "save_set",
        "save_get",
        "save_del",
        "save_has?",
        "save_keys",
        "save_clear",
        // Sound
        "sfx",
        "tone",
        "stop_sfx",
        "music",
        "stop_music",
        "master_vol",
        "sfx_vol",
        "music_vol",
        // Drawing state & banks
        "cls",
        "camera",
        "clip",
        "blend",
        "pal",
        "pal_bank",
        "spr_bank",
        "map_bank",
        "palt",
        // Primitives
        "pset",
        "line",
        "polyline",
        "rect",
        "rectfill",
        "circ",
        "circle",
        "circfill",
        "circlefill",
        "oval",
        "ellipse",
        "ovalfill",
        "ellipsefill",
        "tri",
        "trifill",
        "quad",
        "quadfill",
        "poly",
        "polygon",
        "polyfill",
        "polygonfill",
        // Sprites / Text / BG
        "spr_id",
        "spr",
        "spr_ext",
        "spr_ex",
        "spr_rot",
        "spr_clip",
        "blt",
        "bg",
        "print_text",
        "text_width",
        "text_height",
        // Tilemap
        "map",
        "map_use",
        "use_map",
        "map_reset",
        "map_size",
        "mget",
        "mset",
        "mdel",
        "mclear",
        "mfind",
        "map_objects",
        "objects",
        // Surface
        "create_surface",
        "free_surface",
        "clear_surface",
        "surface_size",
        "render_to",
        "set_target",
        "draw_surface",
        "pget",
        "surface_pget",
        "surface_pset",
        "surface_swap",
        "surface_solid?",
        "surface_circle_solid?",
        "surface_raycast",
        "surface_count",
        // Input
        "btn",
        "btnp",
        "gamepad_count",
        "mouse_x",
        "mouse_y",
        "mouse_wheel",
        "show_mouse",
        "show_cursor",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    assert_eq!(
        usakame_public_methods,
        expected_public_api,
        "Public API mismatch! Added/removed methods on Object must be reflected in v1.0 freeze list and docs/api.md.\nExtra in VM: {:?}\nMissing from VM: {:?}",
        usakame_public_methods.difference(&expected_public_api).collect::<Vec<_>>(),
        expected_public_api.difference(&usakame_public_methods).collect::<Vec<_>>()
    );

    // Ensure legacy removed APIs & internal editor-only APIs are NOT exposed in normal mode
    for forbidden in [
        "draw_sprite_data",
        "spr_data",
        "read_file",
        "spawn_app",
        "save_sprite_pixels_in_place",
        "load_bank",
        "rectfill_rgb",
        "llm_edit_sprite_start",
    ] {
        assert!(
            !runtime_methods.contains(forbidden),
            "Forbidden/editor-only method `{}` should not be exposed in normal mode",
            forbidden
        );
    }

    // Verify docs/api.md documents every public API method (plus rand and wasm? from base VM)
    assert!(runtime_methods.contains("rand"), "rand must be available on Object");
    assert!(runtime_methods.contains("wasm?"), "wasm? must be available on Object");

    let api_md = std::fs::read_to_string("docs/api.md").expect("docs/api.md should be readable");
    let readme_md = std::fs::read_to_string("README.md").expect("README.md should be readable");
    let mrubyedge_md = std::fs::read_to_string("docs/mrubyedge_api.md")
        .expect("docs/mrubyedge_api.md should be readable");

    for method in usakame_public_methods
        .iter()
        .map(String::as_str)
        .chain(["rand", "wasm?"])
    {
        let exact = format!("`{}`", method);
        let with_call = format!("`{}(", method);
        assert!(
            api_md.contains(&exact) || api_md.contains(&with_call),
            "docs/api.md is missing documentation for public API `{}`",
            method
        );
    }

    // Verify docs/mrubyedge_api.md documents Ruby compat helpers
    for helper in ["global_variables", "global_variable_get", "wasm?", "sin", "cos", "sqrt"] {
        assert!(
            mrubyedge_md.contains(helper),
            "docs/mrubyedge_api.md is missing helper `{}`",
            helper
        );
    }

    // Verify removed legacy APIs do not linger in docs/api.md or README.md
    for legacy in ["draw_sprite_data", "spr_data"] {
        assert!(
            !api_md.contains(legacy),
            "docs/api.md still mentions removed API `{}`",
            legacy
        );
        assert!(
            !readme_md.contains(legacy),
            "README.md still mentions removed API `{}`",
            legacy
        );
    }

    // Verify all built-in SFX presets are listed in docs/api.md and README.md
    for &preset in sound::BUILTIN_SFX_PRESETS {
        let sym = format!("`:{}`", preset);
        assert!(
            api_md.contains(&sym),
            "docs/api.md is missing built-in SFX preset {}",
            sym
        );
        assert!(
            readme_md.contains(&sym),
            "README.md is missing built-in SFX preset {}",
            sym
        );
    }
}

#[test]
fn test_docs_sample_snippets_execute_cleanly() {
    let script = r#"
config(
  width: 320,
  height: 240,
  scale: 2.0,
  sprite_scale: 1.0,
  text_size: 8,
  title: "Docs Snippet Check",
  show_fps: false,
  palette: 0,
  save_id: "docs_check",
  save_salt: "a3f8c21d"
)

$is_wasm = wasm?
$x = 64
$y = 64
$flip_x = false

def update
  sfx("jump pitch=1.5") if $tick == 0
  sfx("wave:square freq:440->880 dur:0.15 env:decay") if $tick == 1
  tone(440, 0.1, :sine, 0.5, 0.0) if $tick == 2
  $tick = ($tick || 0) + 1
end

def draw
  cls(0)
  bg(:mountain, dim: 0.35, scroll_x: 10, mirror_x: true)
  spr_bank(0)
  map_bank(0)
  pal_bank(0)
  spr("🐰", $x, $y, $flip_x)
  spr("🐢", 100, 208)
  spr("⚔️", 120, 208, false, nil, 45, 1.5)
  spr_ex(:hero, 40, 40, 15, 1.2, 0.8, false, true, nil, 0.9)
  spr_clip(:hero, 80, 40, 0, 0, 8, 8)
  print_text("STATUS", 10, 10, 7, 8)
end

__END__
@SPRITE :hero 🐰
@SFX :laser
wave:square freq:880->220 dur:0.12 env:decay vol:0.8
@SFX :high_jump :jump pitch=1.2 speed=1.0
@MUSIC :bgm_main
ch0 wave=square vol=4 T140 L8 O4 c e g > c < g e c e
"#;

    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(script, Some("docs_snippet.rb"))
        .expect("docs sample snippet should compile");
    let mut rt = GameRuntime::new(&tail, &mrb, true).expect("docs sample snippet should init");
    assert_eq!(
        rt.vm.globals.get("$is_wasm").map(|v| v.as_ref().clone()),
        Some(RObject::boolean(false))
    );
    for _ in 0..5 {
        rt.call_update_result()
            .expect("update should succeed without error");
        rt.call_draw_result()
            .expect("draw should succeed without error");
    }
}

fn write_test_rgba_png(path: &std::path::Path, width: u32, height: u32, rgba: &[u8]) {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(rgba).unwrap();
    }
    std::fs::write(path, &out).unwrap();
}

#[test]
fn test_export_web_single_ogp_and_nearest_upscale() {
    let temp_dir = std::env::temp_dir().join("uk_test_export_web_single_ogp");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let script_path = temp_dir.join("solo.rb");
    std::fs::write(
        &script_path,
        "config(title: \"Solo Star\", width: 256, height: 192)\ndef update; end\ndef draw; cls(1); end\n",
    )
    .unwrap();

    // 256x192 PNG: top-left pixel red, (1, 0) pixel blue, rest black
    let mut pixels = vec![0u8; 256 * 192 * 4];
    for px in pixels.chunks_exact_mut(4) {
        px[3] = 255;
    }
    pixels[0..4].copy_from_slice(&[255, 0, 77, 255]);
    pixels[4..8].copy_from_slice(&[41, 173, 255, 255]);
    write_test_rgba_png(&temp_dir.join("solo.png"), 256, 192, &pixels);

    let dummy_wasm = b"\0asm\x01\0\0\0";

    // 1. With --base-url (trailing slash) & --description
    let out_abs = temp_dir.join("dist_abs");
    cli::cmd_export_web_with_wasm(
        &out_abs,
        &[script_path.clone()],
        cli::ThumbMode::Manual,
        60,
        None,
        Some("https://games.example.com/solo/"),
        Some("Custom solo description"),
        false,
        &[],
        &[],
        dummy_wasm,
    )
    .expect("single export with base_url should succeed");

    // Thumbnail must be nearest-neighbor upscaled 2x -> 512x384
    let thumb_path = out_abs.join("thumbs").join("solo.png");
    assert!(thumb_path.is_file());
    let dec = png::Decoder::new(std::fs::File::open(&thumb_path).unwrap());
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (512, 384));
    let stride = 512 * 4;
    // (0,0), (1,0), (0,1), (1,1) must all be exact red; (2,0) exact blue (no bilinear blending)
    assert_eq!(&buf[0..4], &[255, 0, 77, 255]);
    assert_eq!(&buf[4..8], &[255, 0, 77, 255]);
    assert_eq!(&buf[stride..stride + 4], &[255, 0, 77, 255]);
    assert_eq!(&buf[stride + 4..stride + 8], &[255, 0, 77, 255]);
    assert_eq!(&buf[8..12], &[41, 173, 255, 255]);

    let html_abs = std::fs::read_to_string(out_abs.join("index.html")).unwrap();
    assert!(html_abs.contains("<meta property=\"og:type\" content=\"website\">"));
    assert!(html_abs.contains("<meta property=\"og:title\" content=\"Solo Star\">"));
    assert!(html_abs.contains("<meta property=\"og:description\" content=\"Custom solo description\">"));
    assert!(html_abs.contains("<meta property=\"og:url\" content=\"https://games.example.com/solo/\">"));
    assert!(html_abs.contains("<link rel=\"canonical\" href=\"https://games.example.com/solo/\">"));
    assert!(html_abs.contains("<meta property=\"og:image\" content=\"https://games.example.com/solo/thumbs/solo.png\">"));
    assert!(html_abs.contains("<meta property=\"og:image:width\" content=\"512\">"));
    assert!(html_abs.contains("<meta property=\"og:image:height\" content=\"384\">"));
    assert!(html_abs.contains("<meta name=\"twitter:card\" content=\"summary_large_image\">"));
    assert!(html_abs.contains("<meta name=\"twitter:image\" content=\"https://games.example.com/solo/thumbs/solo.png\">"));
    assert!(html_abs.contains("<meta name=\"theme-color\" content=\"#0d1117\">"));
    assert!(html_abs.contains("rel=\"icon\" type=\"image/svg+xml\""));

    // 2. Without --base-url and without --description (relative og:image, no og:url/canonical)
    let out_rel = temp_dir.join("dist_rel");
    cli::cmd_export_web_with_wasm(
        &out_rel,
        &[script_path.clone()],
        cli::ThumbMode::Manual,
        60,
        None,
        None,
        None,
        false,
        &[],
        &[],
        dummy_wasm,
    )
    .expect("single export without base_url should succeed");
    let html_rel = std::fs::read_to_string(out_rel.join("index.html")).unwrap();
    assert!(html_rel.contains("Play Solo Star in your browser"));
    assert!(html_rel.contains("<meta property=\"og:image\" content=\"thumbs/solo.png\">"));
    assert!(!html_rel.contains("og:url"));
    assert!(!html_rel.contains("rel=\"canonical\""));

    // 3. Without thumbnail -> twitter:card="summary", no og:image
    let out_no_thumb = temp_dir.join("dist_no_thumb");
    cli::cmd_export_web_with_wasm(
        &out_no_thumb,
        &[script_path],
        cli::ThumbMode::None,
        60,
        None,
        None,
        None,
        false,
        &[],
        &[],
        dummy_wasm,
    )
    .expect("single export without thumb should succeed");
    let html_no_thumb = std::fs::read_to_string(out_no_thumb.join("index.html")).unwrap();
    assert!(html_no_thumb.contains("<meta name=\"twitter:card\" content=\"summary\">"));
    assert!(!html_no_thumb.contains("og:image"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_export_web_multi_ogp_individual_play_pages_and_ogp_png() {
    let temp_dir = std::env::temp_dir().join("uk_test_export_web_multi_ogp");
    let _ = std::fs::remove_dir_all(&temp_dir);
    let games_dir = temp_dir.join("games");
    std::fs::create_dir_all(&games_dir).unwrap();

    let game_a = games_dir.join("alpha.rb");
    let game_b = games_dir.join("beta.rb");
    std::fs::write(
        &game_a,
        "config(title: \"Alpha Quest\", width: 256, height: 256)\ndef update; end\ndef draw; cls(1); end\n",
    )
    .unwrap();
    std::fs::write(
        &game_b,
        "config(title: \"Beta Puzzle\", width: 320, height: 240, pad: false)\ndef update; end\ndef draw; cls(2); end\n",
    )
    .unwrap();

    // 128x128 PNG for alpha -> nearest-neighbor upscaled 4x to 512x512
    let mut alpha_px = vec![0u8; 128 * 128 * 4];
    for px in alpha_px.chunks_exact_mut(4) {
        px.copy_from_slice(&[29, 43, 83, 255]);
    }
    write_test_rgba_png(&games_dir.join("alpha.png"), 128, 128, &alpha_px);

    let dummy_wasm = b"\0asm\x01\0\0\0";
    let out_dir = temp_dir.join("dist");
    cli::cmd_export_web_with_wasm(
        &out_dir,
        &[games_dir.clone()],
        cli::ThumbMode::Manual,
        60,
        Some("Usakame Arcade"),
        Some("https://games.example.com/arcade/"),
        None,
        true,
        &[],
        &[],
        dummy_wasm,
    )
    .expect("multi export with base_url should succeed");

    // Shared runtime is NOT duplicated into play/
    assert!(out_dir.join("uk.wasm").is_file());
    assert!(!out_dir.join("play").join("uk.wasm").exists());

    // play/alpha.html
    let alpha_html = std::fs::read_to_string(out_dir.join("play").join("alpha.html")).unwrap();
    assert!(alpha_html.contains("<title>Alpha Quest</title>"));
    assert!(alpha_html.contains("data-uk-root=\"../\""));
    assert!(alpha_html.contains("data-uk-bundle=\"../games/alpha.bin\""));
    assert!(alpha_html.contains("data-uk-home=\"../index.html\""));
    assert!(alpha_html.contains("data-uk-pad=\"1\""));
    assert!(alpha_html.contains("<script src=\"../mq_js_bundle.js\"></script>"));
    assert!(alpha_html.contains("<meta property=\"og:title\" content=\"Alpha Quest\">"));
    assert!(alpha_html.contains("<meta property=\"og:url\" content=\"https://games.example.com/arcade/play/alpha.html\">"));
    assert!(alpha_html.contains("<meta property=\"og:image\" content=\"https://games.example.com/arcade/thumbs/alpha.png\">"));
    assert!(alpha_html.contains("<meta property=\"og:image:width\" content=\"512\">"));
    assert!(alpha_html.contains("<meta property=\"og:image:height\" content=\"512\">"));
    assert!(alpha_html.contains("<meta name=\"twitter:card\" content=\"summary_large_image\">"));

    // play/beta.html (no thumbnail -> summary card; --pad overrides pad: false)
    let beta_html = std::fs::read_to_string(out_dir.join("play").join("beta.html")).unwrap();
    assert!(beta_html.contains("<title>Beta Puzzle</title>"));
    assert!(beta_html.contains("data-uk-root=\"../\""));
    assert!(beta_html.contains("data-uk-bundle=\"../games/beta.bin\""));
    assert!(beta_html.contains("data-uk-pad=\"1\""));
    assert!(beta_html.contains("<meta property=\"og:url\" content=\"https://games.example.com/arcade/play/beta.html\">"));
    assert!(beta_html.contains("<meta name=\"twitter:card\" content=\"summary\">"));
    assert!(!beta_html.contains("og:image"));

    // Portal index.html links to play/<slug>.html?pad=1 and has portal OGP tags
    let portal_html = std::fs::read_to_string(out_dir.join("index.html")).unwrap();
    assert!(portal_html.contains("href=\"play/alpha.html?pad=1\""));
    assert!(portal_html.contains("href=\"play/beta.html?pad=1\""));
    assert!(portal_html.contains("<meta property=\"og:title\" content=\"Usakame Arcade\">"));
    assert!(portal_html.contains("Play 2 retro games in your browser"));
    assert!(portal_html.contains("<meta property=\"og:url\" content=\"https://games.example.com/arcade/\">"));
    assert!(portal_html.contains("<meta property=\"og:image\" content=\"https://games.example.com/arcade/thumbs/alpha.png\">"));
    assert!(portal_html.contains("@media (max-width: 520px)"));

    // games.json includes url field
    let games_json = std::fs::read_to_string(out_dir.join("games.json")).unwrap();
    assert!(games_json.contains("\"url\": \"play/alpha.html\""));
    assert!(games_json.contains("\"url\": \"play/beta.html\""));

    // Backward-compatible root play.html
    assert!(out_dir.join("play.html").is_file());

    // If output_dir/ogp.png exists, portal index.html prefers ogp.png
    let ogp_px = vec![255u8; 600 * 315 * 4];
    write_test_rgba_png(&out_dir.join("ogp.png"), 600, 315, &ogp_px);
    cli::cmd_export_web_with_wasm(
        &out_dir,
        &[games_dir],
        cli::ThumbMode::Manual,
        60,
        Some("Usakame Arcade"),
        Some("https://games.example.com/arcade"),
        None,
        false,
        &[],
        &[],
        dummy_wasm,
    )
    .expect("re-export with ogp.png should succeed");
    let portal_with_ogp = std::fs::read_to_string(out_dir.join("index.html")).unwrap();
    assert!(portal_with_ogp.contains("<meta property=\"og:image\" content=\"https://games.example.com/arcade/ogp.png\">"));
    assert!(portal_with_ogp.contains("<meta property=\"og:image:width\" content=\"600\">"));
    assert!(portal_with_ogp.contains("<meta property=\"og:image:height\" content=\"315\">"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_config_pad_hint_parsing_and_html_output() {
    // 1. Static source parsing
    let cfg_false = config::parse_config_from_source("config(title: \"Tap\", pad: false)\n");
    assert_eq!(cfg_false.pad, Some(false));
    let cfg_true = config::parse_config_from_source("config(title: \"Act\", pad: true)\n");
    assert_eq!(cfg_true.pad, Some(true));
    let cfg_nil = config::parse_config_from_source("config(title: \"Auto\", pad: nil)\n");
    assert_eq!(cfg_nil.pad, None);
    let cfg_default = config::parse_config_from_source("config(title: \"Default\")\n");
    assert_eq!(cfg_default.pad, None);

    // 2. VM runtime config(pad: false) & config(pad: true)
    let src_false = "config(title: \"Tap\", pad: false)\ndef update; end\ndef draw; cls(0); end\n";
    let (tail, mrb) = cli::compile_ruby_script_str_with_filename(src_false, Some("pad_false.rb")).unwrap();
    let rt = GameRuntime::new(&tail, &mrb, true).unwrap();
    assert_eq!(rt.config.borrow().pad, Some(false));

    let src_true = "config(title: \"Act\", pad: true)\ndef update; end\ndef draw; cls(0); end\n";
    let (tail2, mrb2) = cli::compile_ruby_script_str_with_filename(src_true, Some("pad_true.rb")).unwrap();
    let rt2 = GameRuntime::new(&tail2, &mrb2, true).unwrap();
    assert_eq!(rt2.config.borrow().pad, Some(true));

    // 3. Exported HTML reflects data-uk-pad="0" / "1" / omitted
    let temp_dir = std::env::temp_dir().join("uk_test_config_pad_html");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let p_false = temp_dir.join("tap.rb");
    let p_true = temp_dir.join("act.rb");
    let p_auto = temp_dir.join("auto.rb");
    std::fs::write(&p_false, src_false).unwrap();
    std::fs::write(&p_true, src_true).unwrap();
    std::fs::write(&p_auto, "config(title: \"Auto\")\ndef update; end\ndef draw; cls(0); end\n").unwrap();

    let dummy_wasm = b"\0asm\x01\0\0\0";
    let out_multi = temp_dir.join("dist");
    cli::cmd_export_web_with_wasm(
        &out_multi,
        &[p_false.clone(), p_true, p_auto],
        cli::ThumbMode::None,
        60,
        None,
        None,
        None,
        false,
        &[],
        &[],
        dummy_wasm,
    )
    .unwrap();
    let html_false = std::fs::read_to_string(out_multi.join("play").join("tap.html")).unwrap();
    let html_true = std::fs::read_to_string(out_multi.join("play").join("act.html")).unwrap();
    let html_auto = std::fs::read_to_string(out_multi.join("play").join("auto.html")).unwrap();
    assert!(html_false.contains("data-uk-pad=\"0\""));
    assert!(html_true.contains("data-uk-pad=\"1\""));
    assert!(!html_auto.contains("data-uk-pad="));

    // CLI --pad overrides config(pad: false)
    let out_override = temp_dir.join("dist_override");
    cli::cmd_export_web_with_wasm(
        &out_override,
        &[p_false],
        cli::ThumbMode::None,
        60,
        None,
        None,
        None,
        true,
        &[],
        &[],
        dummy_wasm,
    )
    .unwrap();
    let html_override = std::fs::read_to_string(out_override.join("index.html")).unwrap();
    assert!(html_override.contains("data-uk-pad=\"1\""));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_static_http_server_serves_play_subpath_and_parent_assets() {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    let temp_dir = std::env::temp_dir().join("uk_test_static_http_play_subpath");
    let _ = std::fs::remove_dir_all(&temp_dir);
    let games_dir = temp_dir.join("games_src");
    std::fs::create_dir_all(&games_dir).unwrap();
    std::fs::write(
        games_dir.join("alpha.rb"),
        "config(title: \"Alpha\")\ndef update; end\ndef draw; cls(1); end\n",
    )
    .unwrap();
    std::fs::write(
        games_dir.join("beta.rb"),
        "config(title: \"Beta\")\ndef update; end\ndef draw; cls(2); end\n",
    )
    .unwrap();

    let exported = temp_dir.join("dist");
    let dummy_wasm = b"\0asm\x01\0\0\0WASM_OK";
    cli::cmd_export_web_with_wasm(
        &exported,
        &[games_dir],
        cli::ThumbMode::None,
        60,
        None,
        None,
        None,
        false,
        &[],
        &[],
        dummy_wasm,
    )
    .unwrap();

    // Path resolution checks
    assert_eq!(
        cli::resolve_static_request_path(&exported, "/play/alpha.html"),
        Some(exported.join("play").join("alpha.html"))
    );
    assert_eq!(
        cli::resolve_static_request_path(&exported, "/play/../uk.wasm"),
        Some(exported.join("uk.wasm"))
    );
    assert_eq!(
        cli::resolve_static_request_path(&exported, "/play/../games/alpha.bin"),
        Some(exported.join("games").join("alpha.bin"))
    );
    assert_eq!(
        cli::resolve_static_request_path(&exported, "/../secret.txt"),
        None
    );
    assert_eq!(
        cli::resolve_static_request_path(&exported, "/play/../../secret.txt"),
        None
    );

    // Actual HTTP request/response checks through handle_static_http_client
    let send_get = |req_path: &str| -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let root = exported.clone();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            cli::handle_static_http_client(stream, &root);
        });
        let mut client = TcpStream::connect(addr).unwrap();
        write!(
            client,
            "GET {} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
            req_path
        )
        .unwrap();
        let mut resp = Vec::new();
        client.read_to_end(&mut resp).unwrap();
        handle.join().unwrap();
        String::from_utf8_lossy(&resp).to_string()
    };

    let resp_play = send_get("/play/alpha.html");
    assert!(resp_play.starts_with("HTTP/1.1 200 OK"));
    assert!(resp_play.contains("data-uk-bundle=\"../games/alpha.bin\""));

    let resp_wasm = send_get("/play/../uk.wasm");
    assert!(resp_wasm.starts_with("HTTP/1.1 200 OK"));
    assert!(resp_wasm.contains("application/wasm"));
    assert!(resp_wasm.contains("WASM_OK"));

    let resp_bin = send_get("/play/../games/alpha.bin");
    assert!(resp_bin.starts_with("HTTP/1.1 200 OK"));

    let resp_traversal = send_get("/play/../../secret.txt");
    assert!(resp_traversal.starts_with("HTTP/1.1 404 Not Found"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}
