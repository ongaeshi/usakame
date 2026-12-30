<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { TRY_SAMPLES, type TrySample } from '../data/trySamples'
import { compileRubyToBundle, warmupMrbcCompiler } from '../utils/mrbcCompiler'
import {
  MAX_RECOMMENDED_URL_LENGTH,
  applyLinePatch,
  compressTextToBase64Url,
  createLinePatch,
  decompressBase64UrlToText,
  parseHashPayload,
  resolveExternalSource,
  type CompactLinePatch,
  type ExternalSourceResolution,
} from '../utils/shareUrl'

interface LogEntry {
  id: number
  time: string
  level: 'info' | 'success' | 'warn' | 'error'
  text: string
}

const selectedSampleId = ref<string>(TRY_SAMPLES[0].id)
const code = ref<string>(TRY_SAMPLES[0].code)
const currentFileName = ref<string>('game.rb')

// External Remix base state (when opened via ?game= or ?src=)
const externalSource = ref<ExternalSourceResolution | null>(null)
const externalBaseCode = ref<string | null>(null)

// Player state
const iframeRef = ref<HTMLIFrameElement | null>(null)
const iframeKey = ref<number>(0)
const playerRunning = ref<boolean>(true)
const playerReady = ref<boolean>(false)
const screenInfo = ref<{ width: number; height: number; title: string }>({
  width: 256,
  height: 192,
  title: 'Star Catch',
})

// Build & UI state
const isCompiling = ref<boolean>(false)
const isDraggingFile = ref<boolean>(false)
const lastBuildSummary = ref<string>('Ready')
const statusBanner = ref<{ kind: 'info' | 'success' | 'warn' | 'error'; text: string } | null>(null)
const logs = ref<LogEntry[]>([])
const fileInputRef = ref<HTMLInputElement | null>(null)
const editorHostRef = ref<HTMLDivElement | null>(null)

let logSeq = 1
let pendingBundle: { bytes: Uint8Array; mode: 'run' | 'hot-reload' } | null = null
let bannerTimer: ReturnType<typeof setTimeout> | null = null
let lastRunSignature: string | null = null

function extractRunSignature(src: string): string {
  const m = src.match(/^\s*run\s+([A-Za-z0-9_:]+)/m)
  return m ? m[1] : ''
}

// CodeMirror EditorView instance (loaded client-side only for VitePress SSR safety)
let cmView: any = null
let cmSuppressChange = false

const lineCount = computed(() => code.value.split('\n').length)
const isRemixMode = computed(() => externalSource.value !== null && externalBaseCode.value !== null)
const isRemixModified = computed(
  () => isRemixMode.value && externalBaseCode.value !== code.value,
)

function nowTime(): string {
  const d = new Date()
  return [d.getHours(), d.getMinutes(), d.getSeconds()]
    .map((n) => String(n).padStart(2, '0'))
    .join(':')
}

function pushLog(level: LogEntry['level'], text: string) {
  logs.value.push({
    id: logSeq++,
    time: nowTime(),
    level,
    text,
  })
  if (logs.value.length > 200) {
    logs.value.splice(0, logs.value.length - 200)
  }
}

function clearLogs() {
  logs.value = []
}

function showBanner(kind: 'info' | 'success' | 'warn' | 'error', text: string, ms = 3600) {
  statusBanner.value = { kind, text }
  if (bannerTimer) clearTimeout(bannerTimer)
  bannerTimer = setTimeout(() => {
    statusBanner.value = null
  }, ms)
}

function setEditorCode(newCode: string) {
  code.value = newCode
  if (cmView) {
    const current = cmView.state.doc.toString()
    if (current !== newCode) {
      cmSuppressChange = true
      cmView.dispatch({
        changes: { from: 0, to: current.length, insert: newCode },
      })
      cmSuppressChange = false
    }
  }
}

function sendBundleToIframe(bytes: Uint8Array, mode: 'run' | 'hot-reload') {
  const win = iframeRef.value?.contentWindow
  if (!win || !playerReady.value) {
    pendingBundle = { bytes, mode }
    return
  }
  const copy = bytes.slice()
  win.postMessage(
    { type: 'uk-load-bundle', bundle: copy.buffer, mode },
    window.location.origin,
    [copy.buffer],
  )
}

async function compileAndRun(options: { freshRestart?: boolean; silent?: boolean } = {}) {
  const { freshRestart = false, silent = false } = options
  if (isCompiling.value) return

  isCompiling.value = true
  try {
    const res = await compileRubyToBundle(code.value, currentFileName.value)
    if (!res.ok || !res.bundleBytes) {
      lastBuildSummary.value = 'Compile Error'
      pushLog('error', `[Compile Error] ${res.error}`)
      if (!silent) {
        showBanner('error', `コンパイルエラー: ${res.error}`, 5000)
      }
      return
    }

    const kb = (res.bundleBytes.length / 1024).toFixed(1)
    const ms = Math.round(res.compileMs)
    lastBuildSummary.value = `OK (${kb} KB / ${ms} ms)`
    if (!silent) {
      pushLog('success', `Compiled ${currentFileName.value} -> ${kb} KB (${ms} ms)`)
    }

    const runSig = extractRunSignature(code.value)
    const needsFreshRestart =
      !playerRunning.value ||
      freshRestart ||
      (lastRunSignature !== null && lastRunSignature !== runSig)
    lastRunSignature = runSig

    if (needsFreshRestart) {
      pendingBundle = { bytes: res.bundleBytes, mode: 'run' }
      playerReady.value = false
      playerRunning.value = true
      iframeKey.value += 1
    } else {
      sendBundleToIframe(res.bundleBytes, 'hot-reload')
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err)
    lastBuildSummary.value = 'Error'
    pushLog('error', `[System Error] ${msg}`)
    showBanner('error', msg, 5000)
  } finally {
    isCompiling.value = false
  }
}

function resetPlayer() {
  compileAndRun({ freshRestart: true })
}

function stopPlayer() {
  playerRunning.value = false
  playerReady.value = false
  pendingBundle = null
  pushLog('info', 'Player stopped.')
}

function sendPlayerCommand(type: 'uk-toggle-fullscreen' | 'uk-toggle-pad' | 'uk-focus') {
  iframeRef.value?.contentWindow?.postMessage({ type }, window.location.origin)
}

function onSelectSample(event: Event) {
  const id = (event.target as HTMLSelectElement).value
  const sample = TRY_SAMPLES.find((s: TrySample) => s.id === id)
  if (!sample) return
  selectedSampleId.value = sample.id
  externalSource.value = null
  externalBaseCode.value = null
  currentFileName.value = `${sample.id}.rb`
  setEditorCode(sample.code)
  pushLog('info', `Loaded template: ${sample.name}`)
  compileAndRun({ freshRestart: true, silent: true })
}

async function copyText(text: string): Promise<boolean> {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text)
      return true
    } catch {
      // fallback
    }
  }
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

async function shareCurrentCode() {
  if (typeof window === 'undefined') return
  try {
    const baseOriginPath = `${window.location.origin}${window.location.pathname}`
    let shareUrl = ''
    let modeLabel = ''

    if (externalSource.value && externalBaseCode.value !== null) {
      const qs = `?${externalSource.value.queryParam}=${encodeURIComponent(externalSource.value.rawValue)}`
      if (externalBaseCode.value === code.value) {
        shareUrl = `${baseOriginPath}${qs}`
        modeLabel = '元ゲーム URL'
      } else {
        const patch = createLinePatch(externalBaseCode.value, code.value)
        const encoded = await compressTextToBase64Url(JSON.stringify(patch))
        shareUrl = `${baseOriginPath}${qs}#patch=${encoded}`
        modeLabel = `差分 Remix URL（${patch.h.length} 箇所の差分）`
      }
    } else {
      const encoded = await compressTextToBase64Url(code.value)
      shareUrl = `${baseOriginPath}#code=${encoded}`
      modeLabel = 'コード共有 URL'
    }

    if (shareUrl.length > MAX_RECOMMENDED_URL_LENGTH) {
      pushLog(
        'warn',
        `共有 URL が長すぎます (${shareUrl.length} 文字)。「game.rb 保存」でファイル共有することをおすすめします。`,
      )
      showBanner(
        'warn',
        `URL が長すぎます (${shareUrl.length} 文字)。右上の「game.rb 保存」でファイル共有してください。`,
        6000,
      )
      return
    }

    // Also update browser address bar hash without reloading
    try {
      window.history.replaceState(null, '', shareUrl)
    } catch {
      // ignore
    }

    const ok = await copyText(shareUrl)
    if (ok) {
      pushLog('success', `${modeLabel} をコピーしました (${shareUrl.length} 文字)`)
      showBanner('success', `${modeLabel} をコピーしました (${shareUrl.length} 文字)`)
    } else {
      showBanner('warn', 'クリップボードへのコピーに失敗しました')
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err)
    pushLog('error', `シェア URL 生成エラー: ${msg}`)
    showBanner('error', `シェア URL の生成に失敗しました: ${msg}`, 5000)
  }
}

async function pasteAndRunFromClipboard() {
  if (typeof navigator === 'undefined' || !navigator.clipboard?.readText) {
    showBanner('warn', 'このブラウザではクリップボード読み取りに対応していません。エディタに Ctrl+V で貼り付けてください。', 5000)
    return
  }
  try {
    let text = await navigator.clipboard.readText()
    if (!text || !text.trim()) {
      showBanner('warn', 'クリップボードが空です')
      return
    }
    // Strip markdown code fences if the user copied ```ruby ... ``` from ChatGPT/Claude
    const fenceMatch = text.trim().match(/^```(?:ruby|rb)?\r?\n([\s\S]*?)\r?\n```$/)
    if (fenceMatch) {
      text = fenceMatch[1]
    }
    externalSource.value = null
    externalBaseCode.value = null
    currentFileName.value = 'game.rb'
    setEditorCode(text)
    pushLog('info', `クリップボードから ${text.split('\n').length} 行を貼り付けました`)
    await compileAndRun({ freshRestart: true })
  } catch {
    showBanner('warn', 'クリップボードの読み取りが拒否されました。エディタ内で Ctrl+A → Ctrl+V してください。', 5000)
  }
}

function downloadGameRb() {
  const blob = new Blob([code.value], { type: 'text/plain;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = currentFileName.value.endsWith('.rb') ? currentFileName.value : 'game.rb'
  document.body.appendChild(a)
  a.click()
  document.body.removeChild(a)
  URL.revokeObjectURL(url)
  pushLog('info', `Downloaded ${a.download}`)
}

function triggerFileOpen() {
  fileInputRef.value?.click()
}

async function loadRubyFile(file: File) {
  const text = await file.text()
  externalSource.value = null
  externalBaseCode.value = null
  currentFileName.value = file.name || 'game.rb'
  setEditorCode(text)
  pushLog('info', `Loaded local file: ${file.name} (${text.split('\n').length} 行)`)
  await compileAndRun({ freshRestart: true })
}

async function onFileInputChange(ev: Event) {
  const input = ev.target as HTMLInputElement
  const file = input.files?.[0]
  if (file) {
    await loadRubyFile(file)
  }
  input.value = ''
}

function onDragOver(ev: DragEvent) {
  ev.preventDefault()
  isDraggingFile.value = true
}

function onDragLeave(ev: DragEvent) {
  if (ev.currentTarget === ev.target) {
    isDraggingFile.value = false
  }
}

async function onDropFile(ev: DragEvent) {
  ev.preventDefault()
  isDraggingFile.value = false
  const file = ev.dataTransfer?.files?.[0]
  if (!file) return
  await loadRubyFile(file)
}

function handleWindowMessage(ev: MessageEvent) {
  if (ev.origin !== window.location.origin) return
  const data = ev.data
  if (!data || typeof data !== 'object') return

  if (data.type === 'uk-player-ready') {
    playerReady.value = true
    if (pendingBundle) {
      const { bytes, mode } = pendingBundle
      pendingBundle = null
      sendBundleToIframe(bytes, mode)
    }
  } else if (data.type === 'uk-console') {
    const level: LogEntry['level'] =
      data.level === 'error' ? 'error' : data.level === 'warn' ? 'warn' : 'info'
    pushLog(level, String(data.message ?? ''))
  } else if (data.type === 'uk-screen-info') {
    screenInfo.value = {
      width: Number(data.width) || 256,
      height: Number(data.height) || 192,
      title: String(data.title || 'Usakame'),
    }
  }
}

async function initCodeMirror() {
  if (!editorHostRef.value) return
  const [
    { EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter },
    { EditorState },
    { defaultKeymap, history, historyKeymap, indentWithTab },
    { StreamLanguage, indentUnit },
    { ruby },
    { oneDark },
  ] = await Promise.all([
    import('@codemirror/view'),
    import('@codemirror/state'),
    import('@codemirror/commands'),
    import('@codemirror/language'),
    import('@codemirror/legacy-modes/mode/ruby'),
    import('@codemirror/theme-one-dark'),
  ])

  const runShortcut = keymap.of([
    {
      key: 'Mod-Enter',
      run: () => {
        compileAndRun()
        return true
      },
    },
    indentWithTab,
  ])

  const customTheme = EditorView.theme({
    '&': {
      height: '100%',
      fontSize: '13.5px',
      backgroundColor: '#0d1117',
    },
    '.cm-scroller': {
      fontFamily:
        'ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", monospace',
      lineHeight: '1.55',
      overflow: 'auto',
    },
    '.cm-gutters': {
      backgroundColor: '#131924',
      borderRight: '1px solid #24304a',
      color: '#6e7681',
    },
    '.cm-activeLine': {
      backgroundColor: 'rgba(41, 173, 255, 0.08)',
    },
    '.cm-activeLineGutter': {
      backgroundColor: 'rgba(41, 173, 255, 0.14)',
      color: '#29adff',
    },
  })

  const state = EditorState.create({
    doc: code.value,
    extensions: [
      lineNumbers(),
      highlightActiveLine(),
      highlightActiveLineGutter(),
      history(),
      indentUnit.of('  '),
      StreamLanguage.define(ruby),
      oneDark,
      customTheme,
      runShortcut,
      keymap.of([...defaultKeymap, ...historyKeymap]),
      EditorView.updateListener.of((update) => {
        if (update.docChanged && !cmSuppressChange) {
          code.value = update.state.doc.toString()
        }
      }),
    ],
  })

  cmView = new EditorView({
    state,
    parent: editorHostRef.value,
  })
}

async function loadInitialSourceFromUrl() {
  if (typeof window === 'undefined') return

  const extRes = resolveExternalSource(window.location.search, window.location.origin)
  const hashPayload = parseHashPayload(window.location.hash)

  if (!extRes.ok) {
    pushLog('error', extRes.error)
    showBanner('error', extRes.error, 6000)
    return
  }

  if (extRes.source) {
    pushLog('info', `外部ソースを読み込み中: ${extRes.source.url}`)
    try {
      const resp = await fetch(extRes.source.url)
      if (!resp.ok) {
        throw new Error(`HTTP ${resp.status} (${extRes.source.url})`)
      }
      const baseText = await resp.text()
      externalSource.value = extRes.source
      externalBaseCode.value = baseText
      currentFileName.value = extRes.source.label.endsWith('.rb')
        ? extRes.source.label
        : `${extRes.source.label.replace(/^game:/, '')}.rb`

      if (hashPayload?.type === 'patch') {
        const patchJson = await decompressBase64UrlToText(hashPayload.data)
        const patch = JSON.parse(patchJson) as CompactLinePatch
        const patched = applyLinePatch(baseText, patch)
        setEditorCode(patched)
        pushLog('success', `Remix パッチを適用しました (${patch.h.length} 箇所)`)
      } else {
        setEditorCode(baseText)
        pushLog('success', `外部ソースを読み込みました (${baseText.split('\n').length} 行)`)
      }
      return
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      pushLog('error', `外部ソースの読み込みに失敗しました: ${msg}`)
      showBanner('error', `外部ソースの読み込みに失敗: ${msg}`, 6000)
      return
    }
  }

  if (hashPayload?.type === 'code') {
    try {
      const decoded = await decompressBase64UrlToText(hashPayload.data)
      setEditorCode(decoded)
      pushLog('success', `共有 URL からコードを読み込みました (${decoded.split('\n').length} 行)`)
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      pushLog('error', `共有 URL の展開に失敗しました: ${msg}`)
      showBanner('error', '共有 URL のコード展開に失敗しました', 5000)
    }
  }
}

onMounted(async () => {
  window.addEventListener('message', handleWindowMessage)
  // Start loading mrbc.wasm immediately in parallel with CodeMirror & URL parsing
  const warmupPromise = warmupMrbcCompiler().catch(() => {})
  await initCodeMirror()
  await loadInitialSourceFromUrl()
  await warmupPromise
  await compileAndRun({ freshRestart: true, silent: true })
})

onBeforeUnmount(() => {
  window.removeEventListener('message', handleWindowMessage)
  if (bannerTimer) clearTimeout(bannerTimer)
  if (cmView) {
    cmView.destroy()
    cmView = null
  }
})
</script>

<template>
  <div class="uk-try-root">
    <!-- Top toolbar -->
    <header class="uk-try-toolbar">
      <div class="uk-try-toolbar-left">
        <span class="uk-try-brand">Try Usakame</span>
        <select
          class="uk-try-select"
          :value="selectedSampleId"
          aria-label="サンプルテンプレートを選択"
          @change="onSelectSample"
        >
          <option v-for="s in TRY_SAMPLES" :key="s.id" :value="s.id">
            {{ s.name }}
          </option>
        </select>
        <span v-if="isRemixMode" class="uk-remix-pill" :class="{ modified: isRemixModified }">
          Remix: {{ externalSource?.label }}{{ isRemixModified ? ' (編集中)' : '' }}
        </span>
      </div>

      <div class="uk-try-toolbar-actions">
        <button
          type="button"
          class="uk-try-btn uk-try-btn-primary"
          :disabled="isCompiling"
          title="コンパイルして実行 (Ctrl+Enter / Cmd+Enter)"
          @click="compileAndRun()"
        >
          {{ isCompiling ? '⏳ コンパイル中...' : '▶ 実行 (Ctrl+Enter)' }}
        </button>
        <button
          type="button"
          class="uk-try-btn"
          title="クリップボードの Ruby コードを丸ごと貼り付けて実行"
          @click="pasteAndRunFromClipboard"
        >
          📋 貼り付けて実行
        </button>
        <button
          type="button"
          class="uk-try-btn"
          title="共有 URL をクリップボードへコピー"
          @click="shareCurrentCode"
        >
          🔗 シェア URL
        </button>
        <button
          type="button"
          class="uk-try-btn"
          title=".rb ファイルを開く"
          @click="triggerFileOpen"
        >
          📂 開く
        </button>
        <button
          type="button"
          class="uk-try-btn"
          title="編集中のコードを game.rb として保存"
          @click="downloadGameRb"
        >
          💾 保存
        </button>
        <input
          ref="fileInputRef"
          type="file"
          accept=".rb,.txt"
          style="display: none"
          @change="onFileInputChange"
        />
      </div>
    </header>

    <!-- Status toast banner -->
    <div v-if="statusBanner" class="uk-try-banner" :class="`is-${statusBanner.kind}`">
      {{ statusBanner.text }}
    </div>

    <!-- Main 2-pane split -->
    <div class="uk-try-main">
      <!-- Left pane: Editor + Console -->
      <section
        class="uk-try-editor-pane"
        @dragover="onDragOver"
        @dragleave="onDragLeave"
        @drop="onDropFile"
      >
        <div class="uk-pane-header">
          <span class="uk-pane-title">
            {{ currentFileName }}
            <span class="uk-pane-meta">{{ lineCount }} 行</span>
          </span>
          <span class="uk-pane-meta">{{ lastBuildSummary }}</span>
        </div>

        <div class="uk-editor-wrap">
          <div ref="editorHostRef" class="uk-cm-host" />
          <div v-if="isDraggingFile" class="uk-drop-overlay">
            <div class="uk-drop-box">📄 ここに .rb ファイルをドロップして読み込み</div>
          </div>
        </div>

        <!-- Console & Error Panel -->
        <div class="uk-console-panel">
          <div class="uk-console-header">
            <span>コンソール / エラー出力</span>
            <button type="button" class="uk-mini-link" @click="clearLogs">クリア</button>
          </div>
          <div class="uk-console-body">
            <div v-if="logs.length === 0" class="uk-console-empty">
              出力はまだありません。コードを編集して <code>Ctrl+Enter</code> で即座に実行できます。
            </div>
            <div
              v-for="entry in logs"
              :key="entry.id"
              class="uk-log-line"
              :class="`level-${entry.level}`"
            >
              <span class="uk-log-time">[{{ entry.time }}]</span>
              <span class="uk-log-text">{{ entry.text }}</span>
            </div>
          </div>
        </div>
      </section>

      <!-- Right pane: WASM Player -->
      <section class="uk-try-player-pane">
        <div class="uk-pane-header">
          <span class="uk-pane-title">
            {{ screenInfo.title }}
            <span class="uk-pane-meta">{{ screenInfo.width }}×{{ screenInfo.height }}</span>
          </span>
          <div class="uk-player-btn-group">
            <button
              type="button"
              class="uk-try-btn uk-try-btn-sm"
              title="仮想パッドの表示切替"
              :disabled="!playerRunning"
              @click="sendPlayerCommand('uk-toggle-pad')"
            >
              🎮 PAD
            </button>
            <button
              type="button"
              class="uk-try-btn uk-try-btn-sm"
              title="フルスクリーン切替"
              :disabled="!playerRunning"
              @click="sendPlayerCommand('uk-toggle-fullscreen')"
            >
              ⛶ 全画面
            </button>
            <button
              type="button"
              class="uk-try-btn uk-try-btn-sm"
              title="最初からリセット再起動"
              @click="resetPlayer"
            >
              ↻ リセット
            </button>
            <button
              v-if="playerRunning"
              type="button"
              class="uk-try-btn uk-try-btn-sm uk-try-btn-danger"
              title="実行を停止"
              @click="stopPlayer"
            >
              ■ 停止
            </button>
            <button
              v-else
              type="button"
              class="uk-try-btn uk-try-btn-sm uk-try-btn-primary"
              @click="resetPlayer"
            >
              ▶ 再開
            </button>
          </div>
        </div>

        <div class="uk-player-stage">
          <iframe
            v-if="playerRunning"
            ref="iframeRef"
            :key="iframeKey"
            src="/try/player.html"
            title="Try Usakame WASM Player"
            class="uk-player-iframe"
            allow="autoplay; gamepad; fullscreen"
          />
          <div v-else class="uk-player-stopped">
            <p>プレイヤーは停止中です</p>
            <button type="button" class="uk-try-btn uk-try-btn-primary" @click="resetPlayer">
              ▶ ゲームを実行する
            </button>
          </div>
        </div>

        <div class="uk-player-guide">
          <div class="uk-guide-row">
            <strong>操作:</strong> 矢印キー（移動） / <code>Z</code>（ボタン1） / <code>X</code>（ボタン2） / ゲームパッド・仮想パッド対応
          </div>
          <div class="uk-guide-row">
            <strong>AI 連携:</strong>
            <a href="/prompt/">プロンプトメーカー</a> で作成したプロンプトを Gemini や ChatGPT に投げ、生成された <code>game.rb</code> をコピーして上の
            <strong>「📋 貼り付けて実行」</strong> を押すだけで今すぐ遊べます（<a href="/guide/browser-gamedev">詳しい手順ガイド</a>）。
          </div>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.uk-try-root {
  display: flex;
  flex-direction: column;
  height: calc(100dvh - var(--vp-nav-height, 64px));
  min-height: 620px;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
}

.uk-try-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 10px 16px;
  background: var(--vp-c-bg-alt);
  border-bottom: 1px solid var(--vp-c-border);
}

.uk-try-toolbar-left {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
}

.uk-try-brand {
  font-weight: 800;
  font-size: 0.98rem;
  letter-spacing: 0.02em;
  background: linear-gradient(120deg, #29adff 10%, #ffa300 65%, #ff004d 95%);
  -webkit-background-clip: text;
  background-clip: text;
  color: transparent;
}

.uk-try-select {
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  border: 1px solid var(--vp-c-border);
  border-radius: 6px;
  padding: 5px 10px;
  font-size: 0.85rem;
  cursor: pointer;
}

.uk-remix-pill {
  font-size: 0.78rem;
  font-weight: 600;
  padding: 3px 9px;
  border-radius: 999px;
  background: rgba(41, 173, 255, 0.16);
  color: #5cc3ff;
  border: 1px solid rgba(41, 173, 255, 0.35);
}

.uk-remix-pill.modified {
  background: rgba(255, 163, 0, 0.16);
  color: #ffb84d;
  border-color: rgba(255, 163, 0, 0.45);
}

.uk-try-toolbar-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.uk-try-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 6px 11px;
  border-radius: 6px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 0.82rem;
  font-weight: 600;
  cursor: pointer;
  transition: border-color 0.15s, background-color 0.15s;
}

.uk-try-btn:hover:not(:disabled) {
  border-color: var(--vp-c-brand-1);
  background: var(--vp-c-bg-soft);
}

.uk-try-btn:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.uk-try-btn-primary {
  background: var(--vp-c-brand-1);
  border-color: var(--vp-c-brand-1);
  color: #0d1117;
}

.uk-try-btn-primary:hover:not(:disabled) {
  background: var(--vp-c-brand-2);
  border-color: var(--vp-c-brand-2);
  color: #0d1117;
}

.uk-try-btn-danger:hover:not(:disabled) {
  border-color: #ff4d79;
  color: #ff77a8;
}

.uk-try-btn-sm {
  padding: 3px 8px;
  font-size: 0.76rem;
}

.uk-try-banner {
  padding: 7px 16px;
  font-size: 0.83rem;
  font-weight: 600;
  border-bottom: 1px solid var(--vp-c-border);
}

.uk-try-banner.is-success {
  background: rgba(0, 228, 54, 0.12);
  color: #79f29a;
}

.uk-try-banner.is-warn {
  background: rgba(255, 163, 0, 0.14);
  color: #ffcc66;
}

.uk-try-banner.is-error {
  background: rgba(255, 0, 77, 0.15);
  color: #ff77a8;
}

.uk-try-banner.is-info {
  background: rgba(41, 173, 255, 0.14);
  color: #7fd4ff;
}

.uk-try-main {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(0, 1.15fr) minmax(0, 0.85fr);
}

.uk-try-editor-pane {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  border-right: 1px solid var(--vp-c-border);
  position: relative;
}

.uk-try-player-pane {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  background: #0a0e14;
}

.uk-pane-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 7px 12px;
  background: var(--vp-c-bg-soft);
  border-bottom: 1px solid var(--vp-c-border);
  font-size: 0.82rem;
}

.uk-pane-title {
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.uk-pane-meta {
  font-weight: 500;
  font-size: 0.76rem;
  color: var(--vp-c-text-2);
}

.uk-player-btn-group {
  display: flex;
  align-items: center;
  gap: 5px;
  flex-shrink: 0;
}

.uk-editor-wrap {
  flex: 1;
  min-height: 0;
  position: relative;
  overflow: hidden;
}

.uk-cm-host {
  width: 100%;
  height: 100%;
}

.uk-drop-overlay {
  position: absolute;
  inset: 0;
  background: rgba(13, 17, 23, 0.85);
  border: 2px dashed #29adff;
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 20;
  pointer-events: none;
}

.uk-drop-box {
  padding: 16px 24px;
  border-radius: 10px;
  background: #161d2b;
  color: #5cc3ff;
  font-weight: 700;
}

.uk-console-panel {
  height: 155px;
  min-height: 110px;
  display: flex;
  flex-direction: column;
  border-top: 1px solid var(--vp-c-border);
  background: #0b0f17;
}

.uk-console-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 5px 12px;
  background: #121824;
  border-bottom: 1px solid var(--vp-c-border);
  font-size: 0.76rem;
  font-weight: 700;
  color: var(--vp-c-text-2);
}

.uk-mini-link {
  background: none;
  border: none;
  color: var(--vp-c-brand-1);
  font-size: 0.75rem;
  cursor: pointer;
  padding: 0 4px;
}

.uk-console-body {
  flex: 1;
  overflow-y: auto;
  padding: 8px 12px;
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-size: 12px;
  line-height: 1.5;
}

.uk-console-empty {
  color: #6e7681;
}

.uk-log-line {
  white-space: pre-wrap;
  word-break: break-word;
  margin-bottom: 3px;
}

.uk-log-time {
  color: #6e7681;
  margin-right: 6px;
}

.uk-log-line.level-info .uk-log-text {
  color: #c9d1d9;
}

.uk-log-line.level-success .uk-log-text {
  color: #79f29a;
}

.uk-log-line.level-warn .uk-log-text {
  color: #ffcc66;
}

.uk-log-line.level-error .uk-log-text {
  color: #ff77a8;
}

.uk-player-stage {
  flex: 1;
  min-height: 300px;
  position: relative;
  background: #0d1117;
}

.uk-player-iframe {
  width: 100%;
  height: 100%;
  border: none;
  display: block;
}

.uk-player-stopped {
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 12px;
  color: var(--vp-c-text-2);
}

.uk-player-guide {
  padding: 10px 14px;
  background: var(--vp-c-bg-alt);
  border-top: 1px solid var(--vp-c-border);
  font-size: 0.8rem;
  line-height: 1.55;
  color: var(--vp-c-text-2);
}

.uk-guide-row + .uk-guide-row {
  margin-top: 4px;
}

.uk-player-guide a {
  color: var(--vp-c-brand-1);
  text-decoration: underline;
}

@media (max-width: 960px) {
  .uk-try-root {
    height: auto;
    min-height: calc(100dvh - var(--vp-nav-height, 64px));
  }

  .uk-try-main {
    grid-template-columns: 1fr;
  }

  .uk-try-editor-pane {
    border-right: none;
    border-bottom: 1px solid var(--vp-c-border);
  }

  .uk-editor-wrap {
    height: 380px;
  }

  .uk-player-stage {
    height: 400px;
  }
}
</style>
