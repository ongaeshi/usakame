<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useData } from 'vitepress'
import {
  DEFAULT_STATE,
  DIFFICULTY_OPTIONS,
  FEATURE_OPTIONS,
  GENRE_OPTIONS,
  GRAPHICS_OPTIONS,
  MODE_OPTIONS,
  QUICK_PRESETS,
  SOUND_OPTIONS,
  THEME_OPTIONS,
  VOLUME_OPTIONS,
  decodeQueryToState,
  encodeStateToQuery,
  generatePrompt,
  type PromptLocale,
  type PromptState,
  type QuickPreset,
} from '../data/promptPresets'

const { lang } = useData()
const isEn = computed(() => lang.value.startsWith('en'))
const locale = computed<PromptLocale>(() => (isEn.value ? 'en' : 'ja'))
const basePrefix = computed(() => (isEn.value ? '/en' : ''))

const state = reactive<PromptState>({
  ...DEFAULT_STATE,
  features: [...DEFAULT_STATE.features],
})

const activePresetId = ref<string | null>(null)
const copiedPrompt = ref(false)
const copiedUrl = ref(false)
const isHydrated = ref(false)

let copyPromptTimer: ReturnType<typeof setTimeout> | null = null
let copyUrlTimer: ReturnType<typeof setTimeout> | null = null

const generatedPrompt = computed(() => generatePrompt(state, locale.value))
const promptCharCount = computed(() => generatedPrompt.value.length)
const promptLineCount = computed(() => generatedPrompt.value.split('\n').length)

function toggleFeature(id: string) {
  activePresetId.value = null
  const idx = state.features.indexOf(id)
  if (idx >= 0) {
    state.features.splice(idx, 1)
  } else {
    state.features.push(id)
  }
}

function applyPreset(preset: QuickPreset) {
  activePresetId.value = preset.id
  const currentMode = state.mode
  Object.assign(state, {
    ...DEFAULT_STATE,
    ...preset.values,
    notes: isEn.value && preset.notesEn ? preset.notesEn : (preset.values.notes ?? ''),
    mode: currentMode,
    features: [...(preset.values.features ?? DEFAULT_STATE.features)],
  })
}

function resetAll() {
  activePresetId.value = null
  Object.assign(state, {
    ...DEFAULT_STATE,
    features: [...DEFAULT_STATE.features],
  })
}

async function copyText(text: string): Promise<boolean> {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text)
      return true
    } catch {
      // Fallback below
    }
  }
  if (typeof document !== 'undefined') {
    const ta = document.createElement('textarea')
    ta.value = text
    ta.style.position = 'fixed'
    ta.style.opacity = '0'
    document.body.appendChild(ta)
    ta.select()
    const ok = document.execCommand('copy')
    document.body.removeChild(ta)
    return ok
  }
  return false
}

async function copyPrompt() {
  const ok = await copyText(generatedPrompt.value)
  if (ok) {
    copiedPrompt.value = true
    if (copyPromptTimer) clearTimeout(copyPromptTimer)
    copyPromptTimer = setTimeout(() => {
      copiedPrompt.value = false
    }, 2200)
  }
}

async function copyShareUrl() {
  if (typeof window === 'undefined') return
  const qs = encodeStateToQuery(state)
  const shareUrl = `${window.location.origin}${window.location.pathname}${qs}`
  const ok = await copyText(shareUrl)
  if (ok) {
    copiedUrl.value = true
    if (copyUrlTimer) clearTimeout(copyUrlTimer)
    copyUrlTimer = setTimeout(() => {
      copiedUrl.value = false
    }, 2200)
  }
}

onMounted(() => {
  if (typeof window !== 'undefined' && window.location.search) {
    const decoded = decodeQueryToState(window.location.search)
    Object.assign(state, decoded)
  }
  isHydrated.value = true
})

watch(
  state,
  () => {
    if (!isHydrated.value || typeof window === 'undefined') return
    const qs = encodeStateToQuery(state)
    const nextUrl = `${window.location.pathname}${qs}${window.location.hash}`
    window.history.replaceState(null, '', nextUrl)
  },
  { deep: true },
)
</script>

<template>
  <div class="uk-pm-page">
    <header class="uk-pm-hero">
      <div class="uk-pm-eyebrow">Usakame Game Prompt Builder</div>
      <h1 class="uk-pm-title">
        {{ isEn ? 'AI Game Prompt Maker' : 'AI ゲーム制作プロンプトメーカー' }}
      </h1>
      <p class="uk-pm-lead">
        {{
          isEn
            ? 'Pick the genre, theme, and features you want, and automatically generate a ready-to-paste prompt grounded in the latest Usakame engine APIs and mrubyedge constraints.'
            : '作りたいゲームの要素を選ぶだけで、Usakame（うさかめ）エンジンの最新 API 仕様と mrubyedge 制約を踏まえたゲーム制作プロンプトを自動生成します。'
        }}
      </p>

      <div class="uk-pm-presets">
        <span class="uk-pm-presets-label">{{ isEn ? 'Quick presets:' : 'おまかせプリセット:' }}</span>
        <div class="uk-pm-presets-list">
          <button
            v-for="preset in QUICK_PRESETS"
            :key="preset.id"
            type="button"
            class="uk-pm-preset-btn"
            :class="{ active: activePresetId === preset.id }"
            :title="isEn ? preset.summaryEn : preset.summary"
            @click="applyPreset(preset)"
          >
            <span class="uk-pm-preset-icon">{{ preset.icon }}</span>
            <span>{{ isEn ? preset.labelEn : preset.label }}</span>
          </button>
        </div>
      </div>
    </header>

    <div class="uk-pm-layout">
      <!-- Left Column: Question Form -->
      <div class="uk-pm-form">
        <!-- 1. Output Mode -->
        <section class="uk-pm-section">
          <div class="uk-pm-section-head">
            <span class="uk-pm-step">1</span>
            <h2>{{ isEn ? 'Environment (Output Mode)' : '開発環境（出力モード）' }}</h2>
          </div>
          <div class="uk-pm-grid-2">
            <button
              v-for="item in MODE_OPTIONS"
              :key="item.id"
              type="button"
              class="uk-pm-card"
              :class="{ selected: state.mode === item.id }"
              @click="state.mode = item.id"
            >
              <div class="uk-pm-card-top">
                <span class="uk-pm-card-icon">{{ item.icon }}</span>
                <span class="uk-pm-card-title">{{ isEn ? item.labelEn : item.label }}</span>
              </div>
              <p class="uk-pm-card-desc">{{ isEn ? item.descriptionEn : item.description }}</p>
            </button>
          </div>
        </section>

        <!-- 2. Genre -->
        <section class="uk-pm-section">
          <div class="uk-pm-section-head">
            <span class="uk-pm-step">2</span>
            <h2>{{ isEn ? 'Game Genre' : 'ゲームジャンル' }}</h2>
          </div>
          <div class="uk-pm-grid-2">
            <button
              v-for="item in GENRE_OPTIONS"
              :key="item.id"
              type="button"
              class="uk-pm-card"
              :class="{ selected: state.genre === item.id }"
              @click="state.genre = item.id; activePresetId = null"
            >
              <div class="uk-pm-card-top">
                <span class="uk-pm-card-icon">{{ item.icon }}</span>
                <span class="uk-pm-card-title">{{ isEn ? item.labelEn : item.label }}</span>
              </div>
              <p class="uk-pm-card-desc">{{ isEn ? item.descriptionEn : item.description }}</p>
            </button>
          </div>
          <div v-if="state.genre === 'custom'" class="uk-pm-input-wrap">
            <label class="uk-pm-label" for="uk-custom-genre">
              {{ isEn ? 'Enter your custom genre' : 'オリジナルジャンルを入力' }}
            </label>
            <input
              id="uk-custom-genre"
              v-model="state.customGenre"
              type="text"
              class="uk-pm-input"
              :placeholder="isEn ? 'e.g. Rhythm action, fishing mini-game, tower defense' : '例：リズムアクション、釣りミニゲーム、タワーディフェンス'"
              @input="activePresetId = null"
            />
          </div>
        </section>

        <!-- 3. Theme -->
        <section class="uk-pm-section">
          <div class="uk-pm-section-head">
            <span class="uk-pm-step">3</span>
            <h2>{{ isEn ? 'Theme & World' : 'テーマ・世界観' }}</h2>
          </div>
          <div class="uk-pm-chips">
            <button
              v-for="item in THEME_OPTIONS"
              :key="item.id"
              type="button"
              class="uk-pm-chip"
              :class="{ selected: state.theme === item.id }"
              @click="state.theme = item.id; activePresetId = null"
            >
              <span>{{ item.icon }}</span>
              <span>{{ isEn ? item.labelEn : item.label }}</span>
            </button>
          </div>
          <div class="uk-pm-input-wrap">
            <label class="uk-pm-label" for="uk-custom-theme">
              {{ isEn ? 'Extra setting details (optional)' : '世界観の補足（任意）' }}
            </label>
            <input
              id="uk-custom-theme"
              v-model="state.customTheme"
              type="text"
              class="uk-pm-input"
              :placeholder="isEn ? 'e.g. Sunset shopping street, sunken ruins, candy factory' : '例：夕焼けの商店街、海底遺跡、お菓子工場など'"
              @input="activePresetId = null"
            />
          </div>
        </section>

        <!-- 4. Graphics & Sound -->
        <section class="uk-pm-section">
          <div class="uk-pm-section-head">
            <span class="uk-pm-step">4</span>
            <h2>{{ isEn ? 'Graphics & Audio Style' : 'グラフィックと音のスタイル' }}</h2>
          </div>
          <div class="uk-pm-sublabel">{{ isEn ? 'Graphics' : 'グラフィック' }}</div>
          <div class="uk-pm-grid-2">
            <button
              v-for="item in GRAPHICS_OPTIONS"
              :key="item.id"
              type="button"
              class="uk-pm-card"
              :class="{ selected: state.graphicsStyle === item.id }"
              @click="state.graphicsStyle = item.id; activePresetId = null"
            >
              <div class="uk-pm-card-top">
                <span class="uk-pm-card-icon">{{ item.icon }}</span>
                <span class="uk-pm-card-title">{{ isEn ? item.labelEn : item.label }}</span>
              </div>
              <p class="uk-pm-card-desc">{{ isEn ? item.descriptionEn : item.description }}</p>
            </button>
          </div>

          <div class="uk-pm-sublabel" style="margin-top: 16px;">{{ isEn ? 'Audio' : 'サウンド' }}</div>
          <div class="uk-pm-grid-2">
            <button
              v-for="item in SOUND_OPTIONS"
              :key="item.id"
              type="button"
              class="uk-pm-card"
              :class="{ selected: state.soundStyle === item.id }"
              @click="state.soundStyle = item.id; activePresetId = null"
            >
              <div class="uk-pm-card-top">
                <span class="uk-pm-card-icon">{{ item.icon }}</span>
                <span class="uk-pm-card-title">{{ isEn ? item.labelEn : item.label }}</span>
              </div>
              <p class="uk-pm-card-desc">{{ isEn ? item.descriptionEn : item.description }}</p>
            </button>
          </div>
        </section>

        <!-- 5. Volume & Difficulty -->
        <section class="uk-pm-section">
          <div class="uk-pm-section-head">
            <span class="uk-pm-step">5</span>
            <h2>{{ isEn ? 'Scope & Difficulty' : 'ゲームボリューム・難易度' }}</h2>
          </div>
          <div class="uk-pm-sublabel">{{ isEn ? 'Scope' : 'ボリューム' }}</div>
          <div class="uk-pm-grid-2">
            <button
              v-for="item in VOLUME_OPTIONS"
              :key="item.id"
              type="button"
              class="uk-pm-card"
              :class="{ selected: state.volume === item.id }"
              @click="state.volume = item.id; activePresetId = null"
            >
              <div class="uk-pm-card-top">
                <span class="uk-pm-card-icon">{{ item.icon }}</span>
                <span class="uk-pm-card-title">{{ isEn ? item.labelEn : item.label }}</span>
              </div>
              <p class="uk-pm-card-desc">{{ isEn ? item.descriptionEn : item.description }}</p>
            </button>
          </div>

          <div class="uk-pm-sublabel" style="margin-top: 16px;">{{ isEn ? 'Difficulty' : '難易度' }}</div>
          <div class="uk-pm-segment">
            <button
              v-for="item in DIFFICULTY_OPTIONS"
              :key="item.id"
              type="button"
              class="uk-pm-segment-btn"
              :class="{ selected: state.difficulty === item.id }"
              @click="state.difficulty = item.id; activePresetId = null"
            >
              <span>{{ item.icon }}</span>
              <span>{{ isEn ? item.labelEn : item.label }}</span>
            </button>
          </div>
        </section>

        <!-- 6. Features & Free Notes -->
        <section class="uk-pm-section">
          <div class="uk-pm-section-head">
            <span class="uk-pm-step">6</span>
            <h2>{{ isEn ? 'Extra Features (Optional)' : 'こだわりの要素（任意）' }}</h2>
          </div>
          <div class="uk-pm-chips">
            <button
              v-for="item in FEATURE_OPTIONS"
              :key="item.id"
              type="button"
              class="uk-pm-chip uk-pm-chip-toggle"
              :class="{ selected: state.features.includes(item.id) }"
              @click="toggleFeature(item.id)"
            >
              <span class="uk-pm-check">{{ state.features.includes(item.id) ? '✓' : '+' }}</span>
              <span>{{ isEn ? item.labelEn : item.label }}</span>
            </button>
          </div>

          <div class="uk-pm-input-wrap">
            <label class="uk-pm-label" for="uk-notes">
              {{ isEn ? 'Freeform Notes (rules, characters, ideas)' : '自由記述（ルール・キャラ設定・アイデアなど）' }}
            </label>
            <textarea
              id="uk-notes"
              v-model="state.notes"
              rows="3"
              class="uk-pm-textarea"
              :placeholder="isEn ? 'e.g. A flying rabbit collects as many carrots as possible within 60 seconds.' : '例：主人公は空を飛べるうさぎ。制限時間60秒でニンジンをいくつ集められるか競う。'"
              @input="activePresetId = null"
            />
          </div>
        </section>
      </div>

      <!-- Right Column: Sticky Live Preview -->
      <aside class="uk-pm-preview-col">
        <div class="uk-pm-preview-card">
          <div class="uk-pm-preview-head">
            <div class="uk-pm-preview-title-wrap">
              <span class="uk-pm-preview-title">{{ isEn ? 'Generated Prompt' : '生成プロンプト' }}</span>
              <span class="uk-pm-mode-badge" :class="state.mode">
                {{
                  state.mode === 'local'
                    ? (isEn ? 'For Local AI' : 'ローカル AI 向け')
                    : (isEn ? 'For Web Chat' : 'Web チャット向け')
                }}
              </span>
            </div>
            <span class="uk-pm-stats">
              {{ isEn ? `${promptLineCount} lines / ${promptCharCount} chars` : `${promptLineCount} 行 / ${promptCharCount} 文字` }}
            </span>
          </div>

          <div class="uk-pm-actions">
            <button type="button" class="uk-pm-copy-btn" :class="{ copied: copiedPrompt }" @click="copyPrompt">
              {{
                copiedPrompt
                  ? (isEn ? '✓ Copied!' : '✓ コピーしました！')
                  : (isEn ? '📋 Copy Prompt' : '📋 プロンプトをコピー')
              }}
            </button>
            <button type="button" class="uk-pm-sub-btn" :class="{ copied: copiedUrl }" @click="copyShareUrl">
              {{
                copiedUrl
                  ? (isEn ? '✓ URL Copied' : '✓ URLコピー済')
                  : (isEn ? '🔗 Share Settings URL' : '🔗 設定URLを共有')
              }}
            </button>
            <button type="button" class="uk-pm-sub-btn uk-pm-reset-btn" @click="resetAll">
              {{ isEn ? 'Reset' : 'リセット' }}
            </button>
          </div>

          <pre class="uk-pm-output"><code>{{ generatedPrompt }}</code></pre>

          <div class="uk-pm-preview-foot">
            <template v-if="state.mode === 'local'">
              <template v-if="isEn">
                <strong>How to use:</strong> Open a project created with <code>uk new my_game</code> in Claude Code / Cursor / Antigravity / Codex and paste the prompt above. See the <a :href="`${basePrefix}/guide/ai-agents`">AI Agent Development Guide</a> for details.
              </template>
              <template v-else>
                <strong>使い方:</strong> <code>uk new my_game</code> で作成したプロジェクトを Claude Code / Cursor / Antigravity / Codex 等で開き、上のプロンプトをそのまま貼り付けてください。詳しくは <a href="/guide/ai-agents">AI エージェント開発ガイド</a> を参照。
              </template>
            </template>
            <template v-else>
              <template v-if="isEn">
                <strong>How to use:</strong> Paste into ChatGPT / Claude / Gemini, copy the generated code, and click <strong>"📋 Paste &amp; Run"</strong> in <a :href="`${basePrefix}/try/`"><strong>Try Usakame (Browser Playground)</strong></a> (see <a :href="`${basePrefix}/guide/browser-gamedev`">Make Games in Your Browser</a>). To run locally, save as <code>game.rb</code> and run <code>uk run game.rb</code> (<a :href="`${basePrefix}/guide/getting-started`">Install Guide</a>).
              </template>
              <template v-else>
                <strong>使い方:</strong> ChatGPT / Claude / Gemini 等に貼り付けて出力されたコードを、そのまま <a href="/try/"><strong>Try Usakame（ブラウザ実行）</strong></a> の「📋 貼り付けて実行」で今すぐ遊べます（詳しい手順は <a href="/guide/browser-gamedev">ブラウザだけでゲームを作るガイド</a>）。ローカル実行する場合は <code>game.rb</code> に保存して <code>uk run game.rb</code>（<a href="/guide/getting-started">インストールガイド</a>）。
              </template>
            </template>
          </div>
        </div>
      </aside>
    </div>
  </div>
</template>

<style scoped>
.uk-pm-page {
  max-width: 1280px;
  margin: 0 auto;
  padding: 28px 24px 64px;
}

.uk-pm-hero {
  margin-bottom: 28px;
}

.uk-pm-eyebrow {
  display: inline-block;
  font-size: 0.78rem;
  font-weight: 700;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--vp-c-brand-1);
  background: var(--vp-c-brand-soft);
  border: 1px solid rgba(41, 173, 255, 0.35);
  border-radius: 999px;
  padding: 3px 12px;
  margin-bottom: 10px;
}

.uk-pm-title {
  margin: 0 0 10px;
  font-size: 2rem;
  font-weight: 800;
  line-height: 1.25;
  letter-spacing: -0.02em;
  background: linear-gradient(120deg, #29adff 10%, #ffa300 65%, #ff004d 100%);
  -webkit-background-clip: text;
  background-clip: text;
  color: transparent;
}

.uk-pm-lead {
  margin: 0 0 18px;
  color: var(--vp-c-text-2);
  font-size: 0.98rem;
  line-height: 1.7;
  max-width: 780px;
}

.uk-pm-presets {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  padding: 12px 16px;
  border-radius: 12px;
  background: var(--vp-c-bg-soft);
  border: 1px solid var(--vp-c-border);
}

.uk-pm-presets-label {
  font-size: 0.84rem;
  font-weight: 700;
  color: var(--vp-c-text-2);
  white-space: nowrap;
}

.uk-pm-presets-list {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.uk-pm-preset-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 6px 12px;
  border-radius: 999px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 0.84rem;
  font-weight: 600;
  cursor: pointer;
  transition: border-color 0.15s ease, background 0.15s ease, transform 0.12s ease;
}

.uk-pm-preset-btn:hover {
  border-color: var(--vp-c-brand-1);
  transform: translateY(-1px);
}

.uk-pm-preset-btn.active {
  background: rgba(255, 163, 0, 0.16);
  border-color: #ffa300;
  color: #ffa300;
}

:root:not(.dark) .uk-pm-preset-btn.active {
  color: #b86e00;
}

.uk-pm-preset-icon {
  font-size: 0.95rem;
}

.uk-pm-layout {
  display: grid;
  grid-template-columns: minmax(0, 1.05fr) minmax(0, 0.95fr);
  gap: 28px;
  align-items: start;
}

.uk-pm-form {
  display: flex;
  flex-direction: column;
  gap: 20px;
}

.uk-pm-section {
  padding: 18px 20px;
  border-radius: 14px;
  background: var(--vp-c-bg-soft);
  border: 1px solid var(--vp-c-border);
}

.uk-pm-section-head {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 14px;
}

.uk-pm-section-head h2 {
  margin: 0;
  padding: 0;
  border: none;
  font-size: 1.08rem;
  font-weight: 700;
  color: var(--vp-c-text-1);
}

.uk-pm-step {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border-radius: 7px;
  background: var(--vp-c-brand-soft);
  color: var(--vp-c-brand-1);
  border: 1px solid rgba(41, 173, 255, 0.4);
  font-size: 0.82rem;
  font-weight: 800;
  flex-shrink: 0;
}

.uk-pm-sublabel {
  font-size: 0.82rem;
  font-weight: 700;
  color: var(--vp-c-text-2);
  margin-bottom: 8px;
}

.uk-pm-grid-2 {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}

.uk-pm-card {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  text-align: left;
  gap: 5px;
  padding: 12px 14px;
  border-radius: 10px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  cursor: pointer;
  transition: border-color 0.15s ease, background 0.15s ease, box-shadow 0.15s ease;
}

.uk-pm-card:hover {
  border-color: var(--vp-c-brand-1);
}

.uk-pm-card.selected {
  border-color: var(--vp-c-brand-1);
  background: var(--vp-c-brand-soft);
  box-shadow: 0 0 0 1px var(--vp-c-brand-1) inset;
}

.uk-pm-card-top {
  display: flex;
  align-items: center;
  gap: 7px;
  font-weight: 700;
  font-size: 0.9rem;
  line-height: 1.35;
}

.uk-pm-card-icon {
  font-size: 1.05rem;
  flex-shrink: 0;
}

.uk-pm-card-desc {
  margin: 0;
  font-size: 0.78rem;
  line-height: 1.5;
  color: var(--vp-c-text-2);
}

.uk-pm-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.uk-pm-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 7px 13px;
  border-radius: 999px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 0.84rem;
  font-weight: 600;
  cursor: pointer;
  transition: border-color 0.15s ease, background 0.15s ease;
}

.uk-pm-chip:hover {
  border-color: var(--vp-c-brand-1);
}

.uk-pm-chip.selected {
  border-color: var(--vp-c-brand-1);
  background: var(--vp-c-brand-soft);
  color: var(--vp-c-brand-1);
}

.uk-pm-check {
  font-weight: 800;
  font-size: 0.85rem;
}

.uk-pm-segment {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
}

.uk-pm-segment-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 9px 10px;
  border-radius: 9px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 0.86rem;
  font-weight: 600;
  cursor: pointer;
  transition: border-color 0.15s ease, background 0.15s ease;
}

.uk-pm-segment-btn:hover {
  border-color: var(--vp-c-brand-1);
}

.uk-pm-segment-btn.selected {
  border-color: var(--vp-c-brand-1);
  background: var(--vp-c-brand-soft);
  color: var(--vp-c-brand-1);
}

.uk-pm-input-wrap {
  margin-top: 12px;
}

.uk-pm-label {
  display: block;
  font-size: 0.8rem;
  font-weight: 600;
  color: var(--vp-c-text-2);
  margin-bottom: 6px;
}

.uk-pm-input,
.uk-pm-textarea {
  width: 100%;
  box-sizing: border-box;
  padding: 10px 12px;
  border-radius: 8px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 0.88rem;
  font-family: inherit;
  line-height: 1.5;
  transition: border-color 0.15s ease;
}

.uk-pm-input:focus,
.uk-pm-textarea:focus {
  outline: none;
  border-color: var(--vp-c-brand-1);
}

.uk-pm-textarea {
  resize: vertical;
  min-height: 76px;
}

/* Right Preview Column */
.uk-pm-preview-col {
  position: sticky;
  top: calc(var(--vp-nav-height, 64px) + 20px);
}

.uk-pm-preview-card {
  display: flex;
  flex-direction: column;
  border-radius: 14px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg-soft);
  overflow: hidden;
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.22);
}

.uk-pm-preview-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 12px 16px;
  background: var(--vp-c-bg-alt);
  border-bottom: 1px solid var(--vp-c-border);
}

.uk-pm-preview-title-wrap {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.uk-pm-preview-title {
  font-size: 0.92rem;
  font-weight: 700;
  color: var(--vp-c-text-1);
}

.uk-pm-mode-badge {
  font-size: 0.74rem;
  font-weight: 700;
  padding: 2px 9px;
  border-radius: 999px;
}

.uk-pm-mode-badge.local {
  background: var(--vp-c-brand-soft);
  color: var(--vp-c-brand-1);
  border: 1px solid rgba(41, 173, 255, 0.35);
}

.uk-pm-mode-badge.web {
  background: rgba(255, 163, 0, 0.16);
  color: #ffa300;
  border: 1px solid rgba(255, 163, 0, 0.4);
}

:root:not(.dark) .uk-pm-mode-badge.web {
  color: #b86e00;
}

.uk-pm-stats {
  font-size: 0.76rem;
  color: var(--vp-c-text-2);
  white-space: nowrap;
}

.uk-pm-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  padding: 12px 16px;
  border-bottom: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg-soft);
}

.uk-pm-copy-btn {
  flex: 1 1 auto;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 10px 16px;
  border-radius: 8px;
  border: 1px solid #29adff;
  background: #29adff;
  color: #0d1117;
  font-size: 0.9rem;
  font-weight: 800;
  cursor: pointer;
  transition: transform 0.12s ease, opacity 0.15s ease, background 0.15s ease;
}

.uk-pm-copy-btn:hover {
  opacity: 0.92;
  transform: translateY(-1px);
}

.uk-pm-copy-btn.copied {
  background: #00e436;
  border-color: #00e436;
  color: #0d1117;
}

.uk-pm-sub-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 9px 12px;
  border-radius: 8px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 0.82rem;
  font-weight: 600;
  cursor: pointer;
  transition: border-color 0.15s ease, color 0.15s ease;
}

.uk-pm-sub-btn:hover {
  border-color: var(--vp-c-brand-1);
}

.uk-pm-sub-btn.copied {
  border-color: #00e436;
  color: #00e436;
}

.uk-pm-reset-btn {
  color: var(--vp-c-text-2);
}

.uk-pm-output {
  margin: 0;
  padding: 16px;
  max-height: 58vh;
  overflow: auto;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-family: var(--vp-font-family-mono);
  font-size: 0.8rem;
  line-height: 1.65;
  white-space: pre-wrap;
  word-break: break-word;
}

.uk-pm-preview-foot {
  padding: 12px 16px;
  font-size: 0.8rem;
  line-height: 1.6;
  color: var(--vp-c-text-2);
  border-top: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg-alt);
}

.uk-pm-preview-foot a {
  color: var(--vp-c-brand-1);
  font-weight: 600;
  text-decoration: underline;
}

.uk-pm-preview-foot code {
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--vp-c-bg-soft);
  font-size: 0.78rem;
}

@media (max-width: 960px) {
  .uk-pm-layout {
    grid-template-columns: 1fr;
  }

  .uk-pm-preview-col {
    position: static;
  }

  .uk-pm-output {
    max-height: 440px;
  }
}

@media (max-width: 600px) {
  .uk-pm-page {
    padding: 20px 14px 48px;
  }

  .uk-pm-title {
    font-size: 1.55rem;
  }

  .uk-pm-section {
    padding: 14px;
  }

  .uk-pm-grid-2 {
    grid-template-columns: 1fr;
  }

  .uk-pm-segment {
    grid-template-columns: 1fr;
  }
}
</style>
