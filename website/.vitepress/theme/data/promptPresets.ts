export type OutputMode = 'local' | 'web'
export type GenreId = 'action' | 'shooter' | 'puzzle' | 'roguelike' | 'minigame' | 'custom'
export type ThemeId = 'fantasy' | 'space' | 'cyberpunk' | 'animals' | 'horror' | 'japanese'
export type GraphicsStyle = 'pixel' | 'prototype'
export type SoundStyle = 'bgm_sfx' | 'sfx_only'
export type GameVolume = 'single_screen' | 'stages'
export type Difficulty = 'easy' | 'normal' | 'hard'

export interface PromptState {
  mode: OutputMode
  genre: GenreId
  customGenre: string
  theme: ThemeId
  customTheme: string
  graphicsStyle: GraphicsStyle
  soundStyle: SoundStyle
  volume: GameVolume
  difficulty: Difficulty
  features: string[]
  notes: string
}

export interface OptionItem<T extends string = string> {
  id: T
  label: string
  icon?: string
  description?: string
}

export interface QuickPreset {
  id: string
  label: string
  icon: string
  summary: string
  values: Partial<PromptState>
}

export const MODE_OPTIONS: OptionItem<OutputMode>[] = [
  {
    id: 'local',
    label: 'ローカル AI エージェント（推奨）',
    icon: '🤖',
    description: 'Claude Code / Cursor / Antigravity / Codex 等。uk check や --strip で自律テスト・修正まで任せます。',
  },
  {
    id: 'web',
    label: 'Web チャット（ChatGPT / Claude 等）',
    icon: '💬',
    description: '単一ファイル game.rb をそのまま出力させます。Usakame API と mrubyedge 制約をプロンプトに同梱します。',
  },
]

export const GENRE_OPTIONS: OptionItem<GenreId>[] = [
  {
    id: 'action',
    label: '2D アクション / 横スクロール',
    icon: '🏃',
    description: 'ジャンプ・足場・敵回避など手触り重視のアクション',
  },
  {
    id: 'shooter',
    label: 'シューティング（縦 / 横）',
    icon: '🚀',
    description: 'ショット・敵編隊・パワーアップ・弾幕回避',
  },
  {
    id: 'puzzle',
    label: 'パズル / 落ちもの',
    icon: '🧩',
    description: 'ブロック消し・連鎖・倉庫番・ロジックパズル',
  },
  {
    id: 'roguelike',
    label: 'ローグライク / ダンジョン探索',
    icon: '🗡️',
    description: 'ターン制グリッド移動・敵との駆け引き・アイテム収集',
  },
  {
    id: 'minigame',
    label: 'ミニゲーム / スコアアタック',
    icon: '🎯',
    description: '短時間で何度も遊べるシンプル＆中毒性重視のゲーム',
  },
  {
    id: 'custom',
    label: '自由入力（オリジナルジャンル）',
    icon: '✨',
    description: 'リズムゲーム・タワーディフェンス・釣りなど自由に指定',
  },
]

export const THEME_OPTIONS: OptionItem<ThemeId>[] = [
  { id: 'animals', label: 'ほのぼの動物（うさぎ＆かめ等）', icon: '🐰' },
  { id: 'fantasy', label: 'ファンタジー', icon: '🏰' },
  { id: 'space', label: '宇宙・SF', icon: '🌌' },
  { id: 'cyberpunk', label: 'サイバーパンク', icon: '🌆' },
  { id: 'horror', label: 'ホラー・ミステリー', icon: '👻' },
  { id: 'japanese', label: '和風・レトロ', icon: '⛩️' },
]

export const GRAPHICS_OPTIONS: OptionItem<GraphicsStyle>[] = [
  {
    id: 'pixel',
    label: '本格ドット絵',
    icon: '🎨',
    description: '@PALETTE + @SPRITE で固有パレット・アニメ付きのドット絵を描く',
  },
  {
    id: 'prototype',
    label: 'お手軽プロトタイプ',
    icon: '⚡',
    description: '内蔵絵文字 spr("🐰", x, y) やシンプルドット絵で素早く形にする',
  },
]

export const SOUND_OPTIONS: OptionItem<SoundStyle>[] = [
  {
    id: 'bgm_sfx',
    label: 'BGM・効果音あり',
    icon: '🎵',
    description: '4ch MML の @MUSIC とシンセ記法の @SFX を作成',
  },
  {
    id: 'sfx_only',
    label: '効果音のみ',
    icon: '🔔',
    description: 'プリセット sfx(:jump) / sfx(:coin) 等を軽快に活用',
  },
]

export const VOLUME_OPTIONS: OptionItem<GameVolume>[] = [
  {
    id: 'single_screen',
    label: 'さくっと 1 画面完結（スコアアタック）',
    icon: '🕹️',
    description: '1画面で完結し、何度でもリトライしたくなる構成',
  },
  {
    id: 'stages',
    label: 'ステージクリア型（3〜5 ステージ＋ボス）',
    icon: '🗺️',
    description: '複数ステージを進み、最後にボス戦とクリア演出を用意',
  },
]

export const DIFFICULTY_OPTIONS: OptionItem<Difficulty>[] = [
  { id: 'easy', label: 'やさしめ', icon: '🌱' },
  { id: 'normal', label: 'ふつう', icon: '⚖️' },
  { id: 'hard', label: '歯ごたえあり', icon: '🔥' },
]

export const FEATURE_OPTIONS: OptionItem[] = [
  { id: 'title_gameover', label: 'タイトル画面・ゲームオーバー画面をつける' },
  { id: 'highscore', label: 'ハイスコア保存（save_set / save_get）' },
  { id: 'two_player', label: '2人プレイ対応' },
  { id: 'juice', label: 'コンボ・爽快演出（画面シェイク・パーティクル）' },
  { id: 'controls_hint', label: '操作説明を画面に表示' },
  { id: 'auto_demo', label: 'タイトル画面でオートデモを流す' },
]

export const DEFAULT_STATE: PromptState = {
  mode: 'local',
  genre: 'action',
  customGenre: '',
  theme: 'animals',
  customTheme: '',
  graphicsStyle: 'pixel',
  soundStyle: 'bgm_sfx',
  volume: 'single_screen',
  difficulty: 'normal',
  features: ['title_gameover', 'juice', 'controls_hint'],
  notes: '',
}

export const QUICK_PRESETS: QuickPreset[] = [
  {
    id: 'rabbit-jump',
    label: 'うさぎのジャンプアクション',
    icon: '🐰',
    summary: '2段ジャンプ＆ニンジン集めの横スクロール',
    values: {
      genre: 'action',
      customGenre: '',
      theme: 'animals',
      customTheme: '',
      graphicsStyle: 'pixel',
      soundStyle: 'bgm_sfx',
      volume: 'stages',
      difficulty: 'normal',
      features: ['title_gameover', 'juice', 'controls_hint'],
      notes: '主人公は2段ジャンプできるうさぎ。ニンジンを集めながら、かめやトゲを飛び越えてゴールを目指す。',
    },
  },
  {
    id: 'space-stg',
    label: '宇宙シューティング',
    icon: '🚀',
    summary: '縦スクロール＆パワーアップ弾幕 STG',
    values: {
      genre: 'shooter',
      customGenre: '',
      theme: 'space',
      customTheme: '',
      graphicsStyle: 'pixel',
      soundStyle: 'bgm_sfx',
      volume: 'stages',
      difficulty: 'hard',
      features: ['title_gameover', 'highscore', 'juice', 'controls_hint'],
      notes: '縦スクロールシューティング。敵編隊を連続撃破するとコンボ倍率が上がり、パワーアップで3方向ショットに強化できる。',
    },
  },
  {
    id: 'one-screen-puzzle',
    label: '1画面パズル',
    icon: '🧩',
    summary: '連鎖が気持ちいい90秒スコアアタック',
    values: {
      genre: 'puzzle',
      customGenre: '',
      theme: 'fantasy',
      customTheme: '',
      graphicsStyle: 'prototype',
      soundStyle: 'sfx_only',
      volume: 'single_screen',
      difficulty: 'easy',
      features: ['title_gameover', 'highscore', 'juice', 'controls_hint'],
      notes: '同じ色の宝石を3つ以上つなげて消す1画面パズル。連鎖でボーナス加点＆画面シェイク。制限時間90秒のスコアアタック。',
    },
  },
  {
    id: 'cyber-rogue',
    label: 'サイバー迷宮ローグライク',
    icon: '🗡️',
    summary: 'ターン制グリッド探索＆強化ダンジョン',
    values: {
      genre: 'roguelike',
      customGenre: '',
      theme: 'cyberpunk',
      customTheme: '',
      graphicsStyle: 'pixel',
      soundStyle: 'bgm_sfx',
      volume: 'stages',
      difficulty: 'hard',
      features: ['title_gameover', 'highscore', 'controls_hint'],
      notes: 'ターン制のグリッド移動ダンジョン。敵に体当たりで攻撃し、データチップを拾って強化しながら地下5階のボスを倒す。',
    },
  },
]

function findLabel<T extends string>(items: OptionItem<T>[], id: T): string {
  return items.find((item) => item.id === id)?.label ?? id
}

function getThemeBgHint(theme: ThemeId): string {
  switch (theme) {
    case 'space':
      return ':space'
    case 'cyberpunk':
      return ':cyber'
    case 'fantasy':
      return ':mountain や :forest'
    case 'horror':
      return ':cave'
    case 'japanese':
      return ':sky や :mountain（tint で夕焼け・夜景風も可）'
    case 'animals':
    default:
      return ':sky や :forest'
  }
}

export function generatePrompt(state: PromptState): string {
  const genreText =
    state.genre === 'custom'
      ? state.customGenre.trim() || 'オリジナルジャンルのレトロゲーム'
      : findLabel(GENRE_OPTIONS, state.genre)

  const baseTheme = findLabel(THEME_OPTIONS, state.theme)
  const themeText = state.customTheme.trim()
    ? `${baseTheme}（追加イメージ: ${state.customTheme.trim()}）`
    : baseTheme

  const difficultyMap: Record<Difficulty, string> = {
    easy: 'やさしめ（初心者でも初見クリア・ハイスコア更新しやすい。当たり判定は自機有利に）',
    normal: 'ふつう（序盤は直感的に遊べて、中盤以降にほどよい緊張感があるバランス）',
    hard: '歯ごたえあり（パターン把握や立ち回りが求められる緊張感あるバランス。ただし理不尽な即死や運ゲーは避ける）',
  }

  const volumeText =
    state.volume === 'single_screen'
      ? 'さくっと 1 画面完結（スコアアタック型。リトライテンポを良くし、時間経過やスコア上昇で段階的に展開を盛り上げる）'
      : 'ステージクリア型（3〜5 ステージ構成＋最後にボス戦とクリア演出。各ステージでギミックや敵配置に変化をつける）'

  const graphicsText =
    state.graphicsStyle === 'pixel'
      ? '本格ドット絵：__END__ 以降に @PALETTE（id >= 1 の固有パレット）と @SPRITE :name（歩行・待機・攻撃などのアニメーション付き）を丁寧に設計し、視認性と雰囲気を高める。'
      : 'お手軽プロトタイプ：内蔵 16x16 ドット絵文字（spr("🐰", x, y) 等）やシンプルな 2〜3 色 @SPRITE を活用し、まずは遊んで面白いゲームループと手触りを最速で完成させる。'

  const soundText =
    state.soundStyle === 'bgm_sfx'
      ? 'BGM・効果音あり：__END__ 以降に 4ch MML の @MUSIC :bgm_main と、シンセレシピ記法の @SFX を定義して鳴らす（シーンに合わせて効果音を使い分ける）。'
      : '効果音のみ：内蔵プリセット（sfx(:jump), sfx(:coin), sfx(:hit), sfx(:clear), sfx(:gameover) 等）を中心に、アクションの手応えが伝わる効果音をつける。'

  const selectedFeatures = state.features
    .map((id) => FEATURE_OPTIONS.find((item) => item.id === id))
    .filter((item): item is OptionItem => Boolean(item))

  const hasHighscore = state.features.includes('highscore')
  const hasTwoPlayer = state.features.includes('two_player')
  const hasJuice = state.features.includes('juice')

  const lines: string[] = []

  lines.push('Usakame（うさかめ）エンジン向けの Ruby ゲームを 1 本制作してください。')
  lines.push('')
  lines.push('## ゲーム仕様')
  lines.push(`- **ジャンル**: ${genreText}`)
  lines.push(`- **テーマ・世界観**: ${themeText}（背景にはプリセット bg(${getThemeBgHint(state.theme)}, dim: 0.35, ...) 等も適宜活用）`)
  lines.push(`- **ボリューム・構成**: ${volumeText}`)
  lines.push(`- **難易度**: ${difficultyMap[state.difficulty]}`)
  lines.push(`- **グラフィック**: ${graphicsText}`)
  lines.push(`- **サウンド**: ${soundText}`)

  if (selectedFeatures.length > 0) {
    lines.push('- **盛り込みたい要素**:')
    for (const feat of selectedFeatures) {
      if (feat.id === 'highscore') {
        lines.push('  - ハイスコア保存（config に save_id と save_salt を設定し、save_get / save_set で永続保存する）')
      } else if (feat.id === 'two_player') {
        lines.push('  - 2人プレイ対応（1P は btn(..., 0)、2P は btn(..., 1) を使用し、協力または対戦で遊べるようにする）')
      } else if (feat.id === 'juice') {
        lines.push('  - コンボ・爽快演出（ヒットストップ、camera を使った画面シェイク、パーティクル、スコアポップアップなど）')
      } else {
        lines.push(`  - ${feat.label}`)
      }
    }
  }

  if (state.notes.trim()) {
    lines.push(`- **追加リクエスト**: ${state.notes.trim()}`)
  }

  lines.push('')

  if (state.mode === 'local') {
    lines.push('## 進め方（ローカル AI エージェント向け）')
    lines.push('1. **仕様確認**: 実装を始める前に、プロジェクト内の `AGENTS.md`・`docs/api.md`・`docs/mrubyedge_api.md` を必ず読んで最新仕様を確認してください。')
    if (state.graphicsStyle === 'pixel') {
      lines.push('   - スプライト作成時は `.agents/skills/usakame-sprite/SKILL.md`（存在する場合）の方針に沿って `@PALETTE` + `@SPRITE` を設計してください。')
    } else {
      lines.push('   - スプライト作成時は `.agents/skills/usakame-sprite-fast/SKILL.md`（存在する場合）の方針に沿って素早く作成してください。')
    }
    lines.push('   - 自律検証ワークフローの詳細は `.agents/skills/usakame-gamedev/SKILL.md`（存在する場合）も参考にしてください。')
    lines.push('2. **単一ファイル構成で実装**: `game.rb` にクラスベースシーン（`run TitleScene.new` 等）と `__END__` 以降のリソース（`@PALETTE` / `@SPRITE` / `@MAP` / `@SFX` / `@MUSIC`）をまとめて実装してください。')
    lines.push('3. **自動検証と自力修正**: 実装後は以下のコマンドを実行し、エラーや `[WARNING]` がゼロになるまで自力で修正してください。')
    lines.push('   - 構文・実行時エラー・UI はみ出し・未使用リソース検証:')
    lines.push('     `uk check game.rb -g --strict --frames 180`')
    lines.push('   - プレイ統計とバランス検証（可能なら `uk_verify` / `check_balance` フックも実装）:')
    lines.push('     `uk check game.rb --stats -g --frames 300`')
    if (state.soundStyle === 'bgm_sfx') {
      lines.push('   - サウンドの無音・音割れ・4ch 拍数一致チェック:')
      lines.push('     `uk sfx game.rb --check-only -q`')
    }
    lines.push('   - 連続フレーム撮影・スプライト一覧出力による見た目確認（GUI を開かず非対話で実行）:')
    lines.push('     `uk run game.rb --strip --frames 30..180 --step 30`')
    lines.push('     `uk spr game.rb -s`')
    lines.push('4. **完了報告**: すべての検証が通ったら、ゲームの概要・操作方法・実行した検証結果・起動コマンド（`uk run game.rb`）を簡潔に報告してください。')
    lines.push('')
    lines.push('## Usakame 実装時の重要ルール')
    lines.push('- **入力 API**: 方向は `:left`, `:right`, `:up`, `:down`、アクションボタンは整数 `1`（Z / パッドA）と `2`（X / パッドB）のみ使用すること。旧番号（`0, 3, 4, 5`）や `:a`, `:b`, `:z`, `:x` は `ArgumentError` になるため禁止。')
    lines.push('- **描画 API**: `rectfill`, `spr`, `print_text`, `line` 等はキーワード引数非対応（位置引数のみ）。`bg()` と `run()` はキーワード引数可。')
    lines.push('- **タイルマップ**: `mget(x, y)` の空マスは `nil`（`-1` ではない）。消去は `mdel(x, y)` または `mset(x, y, nil)`（負数は `ArgumentError`）。')
    lines.push('- **mrubyedge 制約**: `require` / `load` / `eval` / `sleep` / `Time.now` / `ENV` は未実装。`hash.include?` ではなく `hash.key?`、`hash.select`（Hash 返却版）は手動ループ、`array.compact!` / `shuffle!` は非破壊版の再代入、ブロック引数の配列展開 `|x, y|` は `|pair| x = pair[0]; y = pair[1]`、動的シンボル `:"a_#{b}"` は `"a_#{b}".to_sym` を使用すること。')
  } else {
    lines.push('## 出力形式（Web チャット向け）')
    lines.push('- そのまま `game.rb` として保存して `uk run game.rb` で実行できる **完全な単一 Ruby ファイル** を、省略せずに 1 つのコードブロックで出力してください。')
    lines.push('- スプライト・マップ・効果音・BGM の定義はすべてファイル末尾の `__END__` 以降に記述してください。')
    lines.push('- コードのあとに、操作方法と遊び方のコツを簡潔に添えてください。')
    lines.push('')
    lines.push('## Usakame エンジン最小 API リファレンス（厳守）')
    lines.push('```ruby')
    lines.push('# 1. 設定とシーン起動（update / draw を持つクラスを run に渡す）')
    if (hasHighscore) {
      lines.push('config(width: 256, height: 192, scale: 2.0, title: "My Game", save_id: "my_game", save_salt: "v1_0001")')
    } else {
      lines.push('config(width: 256, height: 192, scale: 2.0, title: "My Game")')
    }
    lines.push('run TitleScene.new')
    lines.push('')
    lines.push('# 2. 入力 API（旧番号 0,3,4,5 や :a/:b/:z/:x は ArgumentError でクラッシュするため厳禁）')
    lines.push('btn(:left)   # 押されている間 true（方向: :left, :right, :up, :down）')
    lines.push('btnp(1)      # 押された瞬間のみ true（アクション: 整数 1=Zキー, 2=Xキー のみ）')
    if (hasTwoPlayer) {
      lines.push('btn(:left, 1) # 第2引数 0=1P, 1=2P（I/J/K/L + U/O または パッド2）')
    }
    lines.push('')
    lines.push('# 3. 描画 API（すべて位置引数のみ。キーワード引数不可）')
    lines.push('cls(1)                                       # パレット色 0..15 でクリア')
    lines.push('camera(cx, cy)                               # カメラオフセット（引数なしでリセット）')
    lines.push('rectfill(x, y, w, h, col, alpha)             # 塗りつぶし矩形')
    lines.push('rect(x, y, w, h, col, width, alpha)          # 枠線矩形')
    lines.push('circfill(x, y, r, col, alpha)                # 塗りつぶし円')
    lines.push('line(x0, y0, x1, y1, col, width, alpha)      # 直線')
    lines.push('spr(:hero, x, y, flip_x, pal, rot, scale, alpha) # スプライト描画（絵文字 "🐰" も可）')
    lines.push('spr(spr_id(:hero, frame), x, y, flip_x)      # アニメーションフレーム指定描画')
    lines.push('print_text("SCORE: 100", 8, 8, 7, 8, 1.0, :left, 0) # (text, x, y, col, size=8|16, alpha, align, outline)')
    lines.push('bg(:space, dim: 0.35, scroll_x: t * 0.2, loop_x: true) # 背景プリセット（:sky :mountain :forest :cave :city :space :cyber :training）')
    lines.push('')
    lines.push('# 4. タイルマップ API（空マスは nil。-1 は不可）')
    lines.push('map()                 # マップ描画（1セル = 16x16px）')
    lines.push('mget(cx, cy)          # タイルIDまたは nil を返す（if mget(cx, cy) で存在判定）')
    lines.push('mset(cx, cy, :wall)   # タイル設定（nil で消去）')
    lines.push('mdel(cx, cy)          # タイル消去（負数は ArgumentError）')
    lines.push('')
    lines.push('# 5. サウンド & 乱数 & 数学')
    lines.push('sfx(:jump)            # プリセット: :jump :coin :laser :explode :hit :powerup :select :confirm :cancel :slash :clear :gameover :heal :dash :step')
    if (state.soundStyle === 'bgm_sfx') {
      lines.push('music(:bgm_main)      # @MUSIC 定義をループ再生（stop_music で停止）')
    }
    if (hasHighscore) {
      lines.push('best = save_get(:hi_score, 0)')
      lines.push('save_set(:hi_score, score) if score > best')
    }
    lines.push('rand() / rand(10) / rand(1..6) / sin(x) / cos(x) / sqrt(x)')
    lines.push('```')
    lines.push('')
    lines.push('### 標準 16 色パレット（0〜F）')
    lines.push('`0`:黒 `#000000` / `1`:紺 `#1D2B53` / `2`:濃紫 `#7E2553` / `3`:濃緑 `#008751` / `4`:茶 `#AB5236` / `5`:濃灰 `#5F574F` / `6`:明灰 `#C2C3C7` / `7`:白 `#FFF1E8` / `8`:赤 `#FF004D` / `9`:橙 `#FFA300` / `A(10)`:黄 `#FFEC27` / `B(11)`:緑 `#00E436` / `C(12)`:青 `#29ADFF` / `D(13)`:紫灰 `#83769C` / `E(14)`:ピンク `#FF77A8` / `F(15)`:肌 `#FFCCAA`')
    lines.push('')
    lines.push('### `__END__` リソース記法')
    lines.push('```ruby')
    lines.push('__END__')
    if (state.graphicsStyle === 'pixel') {
      lines.push('@PALETTE 1')
      lines.push('7: #FFFFFF')
      lines.push('E: #FF99BB')
      lines.push('')
      lines.push('@SPRITE :hero pal:1')
      lines.push('# 16x16 の 0..F と透明 "." で記述。アニメは --- で区切る')
      lines.push('.....77..77.....')
      lines.push('---')
      lines.push('....77....77....')
    } else {
      lines.push('@SPRITE :hero 🐰')
      lines.push('@SPRITE :wall 🧱')
    }
    if (state.soundStyle === 'bgm_sfx') {
      lines.push('')
      lines.push('@SFX :get')
      lines.push('wave:square freq:523->1046 dur:0.10 env:decay vol:0.7')
      lines.push('')
      lines.push('@MUSIC :bgm_main')
      lines.push('# 音価は c8 のように音名へスペースなしで密着させ、ch0..ch3 の総拍数を揃える')
      lines.push('ch0 wave=pulse12 vol=4 T132 L8 O5 e8 g8 > c4 < b8 g8 e4 r4')
      lines.push('ch1 wave=square  vol=3 T132 L8 O4 c4 g4 e4 g4')
      lines.push('ch2 wave=triangle vol=5 T132 L4 O3 c g e g')
      lines.push('ch3 wave=noise   vol=2 T132 L8 O4 c r c r c r c r')
    }
    lines.push('```')
    lines.push('')
    lines.push('## mrubyedge（Ruby VM）の絶対ルール（クラッシュ防止）')
    lines.push('- `require` / `load` / `eval` / `sleep` / `Time.now` / `ENV` は使わない（時間計測は毎フレーム加算するカウンタで行う）。')
    lines.push('- `hash.include?(k)` は未実装 → `hash.key?(k)` を使う。')
    lines.push('- `hash.select` / `hash.reject`（Hash 返却版）は使わない → `res = {}; hash.each { |k, v| res[k] = v if ... }` で書く。')
    lines.push('- `array.compact!` / `array.shuffle!` は未実装 → `array = array.compact` / `array = array.shuffle` を使う。')
    lines.push('- ブロック引数の配列展開 `[[1, 2]].each { |x, y| ... }` は非対応 → `each { |pair| x = pair[0]; y = pair[1] }` で添字アクセスする。')
    lines.push('- 動的シンボル補間 `:"a_#{b}"` はパニックする → `"a_#{b}".to_sym` またはシンボルハッシュを使う。')
    lines.push('- `attr_reader` を複数行にまたいで書かない（1行ごとに分割する）。')
    lines.push('- `def f(x, opts = {})` へ渡すときは `f(x, { k: v })` と `{}` を明示する。')
    if (hasJuice) {
      lines.push('- `print_text` が画面外にはみ出さないよう、幅・座標を仮想画面サイズ内に収める。')
    }
  }

  return lines.join('\n')
}

export function encodeStateToQuery(state: PromptState): string {
  const params = new URLSearchParams()
  if (state.mode !== DEFAULT_STATE.mode) params.set('m', state.mode)
  if (state.genre !== DEFAULT_STATE.genre) params.set('g', state.genre)
  if (state.genre === 'custom' && state.customGenre.trim()) params.set('cg', state.customGenre.trim())
  if (state.theme !== DEFAULT_STATE.theme) params.set('t', state.theme)
  if (state.customTheme.trim()) params.set('ct', state.customTheme.trim())
  if (state.graphicsStyle !== DEFAULT_STATE.graphicsStyle) params.set('gfx', state.graphicsStyle)
  if (state.soundStyle !== DEFAULT_STATE.soundStyle) params.set('snd', state.soundStyle)
  if (state.volume !== DEFAULT_STATE.volume) params.set('vol', state.volume)
  if (state.difficulty !== DEFAULT_STATE.difficulty) params.set('dif', state.difficulty)

  const defaultFeatKey = [...DEFAULT_STATE.features].sort().join(',')
  const currentFeatKey = [...state.features].sort().join(',')
  if (currentFeatKey !== defaultFeatKey) {
    params.set('f', state.features.join(','))
  }
  if (state.notes.trim()) params.set('n', state.notes.trim())

  const qs = params.toString()
  return qs ? `?${qs}` : ''
}

export function decodeQueryToState(search: string): PromptState {
  const params = new URLSearchParams(search)
  const next: PromptState = {
    ...DEFAULT_STATE,
    features: [...DEFAULT_STATE.features],
  }

  const m = params.get('m')
  if (m === 'local' || m === 'web') next.mode = m

  const g = params.get('g')
  if (g && GENRE_OPTIONS.some((o) => o.id === g)) {
    next.genre = g as GenreId
  }

  const cg = params.get('cg')
  if (cg !== null) next.customGenre = cg

  const t = params.get('t')
  if (t && THEME_OPTIONS.some((o) => o.id === t)) {
    next.theme = t as ThemeId
  }

  const ct = params.get('ct')
  if (ct !== null) next.customTheme = ct

  const gfx = params.get('gfx')
  if (gfx === 'pixel' || gfx === 'prototype') next.graphicsStyle = gfx

  const snd = params.get('snd')
  if (snd === 'bgm_sfx' || snd === 'sfx_only') next.soundStyle = snd

  const vol = params.get('vol')
  if (vol === 'single_screen' || vol === 'stages') next.volume = vol

  const dif = params.get('dif')
  if (dif === 'easy' || dif === 'normal' || dif === 'hard') next.difficulty = dif

  if (params.has('f')) {
    const raw = params.get('f') || ''
    const validIds = new Set(FEATURE_OPTIONS.map((o) => o.id))
    next.features = raw
      .split(',')
      .map((s) => s.trim())
      .filter((s) => validIds.has(s))
  }

  const n = params.get('n')
  if (n !== null) next.notes = n

  return next
}
