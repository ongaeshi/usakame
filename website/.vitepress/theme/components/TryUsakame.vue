<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useData } from 'vitepress'
import { TRY_SAMPLES, type TrySample } from '../data/trySamples'
import { compileRubyToBundle, warmupMrbcCompiler } from '../utils/mrbcCompiler'
import {
  MAX_RECOMMENDED_URL_LENGTH,
  applyLinePatch,
  buildExternalSrcShareUrl,
  buildShareUrl,
  buildSnsPostText,
  buildXIntentUrl,
  decompressBase64UrlToText,
  formatFileTimestamp,
  parseHashPayload,
  resolveExternalSource,
  sanitizeFileStem,
  type CompactLinePatch,
  type ExternalSourceResolution,
  type ShareLocale,
} from '../utils/shareUrl'

const { lang } = useData()
const isEn = computed(() => lang.value.startsWith('en'))
const locale = computed<ShareLocale>(() => (isEn.value ? 'en' : 'ja'))
const basePrefix = computed(() => (isEn.value ? '/en' : ''))
const gistGuideHref = computed(() =>
  isEn.value
    ? '/en/guide/browser-gamedev#_5-share-long-scripts-via-github-gist'
    : '/guide/browser-gamedev#_5-コードが長いときは-github-gist-に置いて共有する',
)

interface LogEntry {
  id: number
  time: string
  level: 'info' | 'success' | 'warn' | 'error'
  text: string
}

interface ScoreCandidate {
  id: string
  label: string
  text: string
  source: 'storage' | 'console'
}

interface CapturedScreenshot {
  blob: Blob
  url: string
  width: number
  height: number
}

const selectedSampleId = ref<string>(TRY_SAMPLES[0].id)
const code = ref<string>(TRY_SAMPLES[0].code)
const currentFileName = ref<string>('game.rb')

// External Remix base state (when opened via ?game= or ?src=)
const externalSource = ref<ExternalSourceResolution | null>(null)
const externalBaseCode = ref<string | null>(null)

// Player state
const playerStageRef = ref<HTMLDivElement | null>(null)
const iframeRef = ref<HTMLIFrameElement | null>(null)
const iframeKey = ref<number>(0)
const playerRunning = ref<boolean>(true)
const playerReady = ref<boolean>(false)
const isPlayerFullscreen = ref<boolean>(false)
const isPseudoFullscreen = ref<boolean>(false)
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

// Screenshot & Video Recording state
const MAX_RECORDING_SECONDS = 30
const isCapturingScreenshot = ref<boolean>(false)
const isRecording = ref<boolean>(false)
const isRecordingPending = ref<boolean>(false)
const recordingElapsedSec = ref<number>(0)

// SNS Share Modal state
const snsModalOpen = ref<boolean>(false)
const snsTitle = ref<string>('')
const snsComment = ref<string>('')
const snsHashtags = ref<string>('#usakamerb')
const snsGeneratedUrl = ref<string>('')
const snsShareModeLabel = ref<string>('')
const snsUrlTooLong = ref<boolean>(false)
const snsAutoUrlLength = ref<number>(0)
const snsUrlGenerating = ref<boolean>(false)
const snsManualGistUrl = ref<string>('')
const snsScoreCandidates = ref<ScoreCandidate[]>([])
const snsScreenshot = ref<CapturedScreenshot | null>(null)
const snsScreenshotLoading = ref<boolean>(false)
const snsScreenshotError = ref<string>('')
const snsBanner = ref<{ kind: 'info' | 'success' | 'warn' | 'error'; text: string } | null>(null)
const canNativeShareWithFile = ref<boolean>(false)
const pageOrigin = ref<string>('https://usakame.ongaeshi.me')
const pageBaseOriginPath = ref<string>('https://usakame.ongaeshi.me/try/')

let logSeq = 1
let pendingBundle: { bytes: Uint8Array; mode: 'run' | 'hot-reload' } | null = null
let bannerTimer: ReturnType<typeof setTimeout> | null = null
let snsBannerTimer: ReturnType<typeof setTimeout> | null = null
let lastRunSignature: string | null = null
let screenshotReqSeq = 1
let recordingTimer: ReturnType<typeof setInterval> | null = null
let lastAutoSuggestedScore = ''
let savedScrollY = 0

const pendingScreenshots = new Map<
  number,
  {
    resolve: (res: { blob: Blob; width: number; height: number }) => void
    reject: (err: Error) => void
    timer: ReturnType<typeof setTimeout>
  }
>()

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

const recordingTimeLabel = computed(() => {
  const sec = Math.max(0, recordingElapsedSec.value)
  const m = Math.floor(sec / 60)
  const s = sec % 60
  return `${m}:${String(s).padStart(2, '0')}`
})

const manualGistResolution = computed(() => {
  if (!snsUrlTooLong.value || !snsManualGistUrl.value.trim()) {
    return { ok: true as const, url: '' }
  }
  return buildExternalSrcShareUrl(
    pageBaseOriginPath.value,
    snsManualGistUrl.value,
    pageOrigin.value,
    locale.value,
  )
})

const effectiveShareUrl = computed(() => {
  if (snsUrlTooLong.value) {
    return manualGistResolution.value.ok ? manualGistResolution.value.url : ''
  }
  return snsGeneratedUrl.value
})

const snsPostText = computed(() =>
  buildSnsPostText({
    title: snsTitle.value,
    comment: snsComment.value,
    shareUrl: effectiveShareUrl.value,
    hashtags: snsHashtags.value,
    locale: locale.value,
  }),
)

const xIntentUrl = computed(() => buildXIntentUrl(snsPostText.value))

function showSnsBanner(
  kind: 'info' | 'success' | 'warn' | 'error',
  text: string,
  ms = 6000,
) {
  snsBanner.value = { kind, text }
  if (snsBannerTimer) clearTimeout(snsBannerTimer)
  snsBannerTimer = setTimeout(() => {
    snsBanner.value = null
  }, ms)
}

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
        showBanner('error', isEn.value ? `Compile error: ${res.error}` : `コンパイルエラー: ${res.error}`, 5000)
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
      resetRecordingUiState()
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

function getNativeFullscreenElement(): Element | null {
  if (typeof document === 'undefined') return null
  const doc = document as Document & { webkitFullscreenElement?: Element | null }
  return doc.fullscreenElement || doc.webkitFullscreenElement || null
}

function applyBodyScrollLock(locked: boolean) {
  if (typeof document === 'undefined') return
  document.documentElement.classList.toggle('uk-try-fs-lock', locked)
  document.body.classList.toggle('uk-try-fs-lock', locked)
}

function postFullscreenStateToPlayer(active: boolean) {
  if (typeof window === 'undefined') return
  iframeRef.value?.contentWindow?.postMessage(
    { type: 'uk-fullscreen-state', active },
    window.location.origin,
  )
}

function syncPlayerFullscreenState() {
  const nativeFs = Boolean(getNativeFullscreenElement())
  const active = nativeFs || isPseudoFullscreen.value
  isPlayerFullscreen.value = active
  applyBodyScrollLock(isPseudoFullscreen.value)
  postFullscreenStateToPlayer(active)
}

function setPseudoFullscreen(active: boolean) {
  if (typeof window === 'undefined') return
  if (active === isPseudoFullscreen.value) {
    syncPlayerFullscreenState()
    return
  }
  if (active) {
    savedScrollY = window.scrollY || 0
  }
  isPseudoFullscreen.value = active
  syncPlayerFullscreenState()
  if (active) {
    sendPlayerCommand('uk-focus')
  } else {
    requestAnimationFrame(() => {
      window.scrollTo(0, savedScrollY)
    })
  }
}

function enterPlayerFullscreen(options?: { pseudoOnly?: boolean }) {
  if (typeof document === 'undefined' || !playerRunning.value) return
  if (options?.pseudoOnly) {
    setPseudoFullscreen(true)
    return
  }
  const stage = playerStageRef.value as (HTMLDivElement & {
    webkitRequestFullscreen?: () => Promise<void> | void
  }) | null
  const doc = document as Document & { webkitFullscreenEnabled?: boolean }
  const canNative = Boolean(
    stage &&
      (doc.fullscreenEnabled || doc.webkitFullscreenEnabled) &&
      (stage.requestFullscreen || stage.webkitRequestFullscreen),
  )
  if (canNative && stage) {
    const reqFn = stage.requestFullscreen || stage.webkitRequestFullscreen
    if (reqFn) {
      try {
        const ret = reqFn.call(stage)
        if (ret && typeof (ret as Promise<void>).catch === 'function') {
          ;(ret as Promise<void>).catch(() => {
            setPseudoFullscreen(true)
          })
        }
        return
      } catch {
        setPseudoFullscreen(true)
        return
      }
    }
  }
  setPseudoFullscreen(true)
}

function exitPlayerFullscreen() {
  if (typeof document === 'undefined') return
  const doc = document as Document & {
    webkitFullscreenElement?: Element | null
    webkitExitFullscreen?: () => Promise<void> | void
  }
  if (doc.fullscreenElement || doc.webkitFullscreenElement) {
    const exitFn = doc.exitFullscreen || doc.webkitExitFullscreen
    if (exitFn) {
      try {
        const ret = exitFn.call(doc)
        if (ret && typeof (ret as Promise<void>).catch === 'function') {
          ;(ret as Promise<void>).catch(() => {})
        }
      } catch {
        // ignore
      }
    }
  }
  if (isPseudoFullscreen.value) {
    setPseudoFullscreen(false)
  } else {
    syncPlayerFullscreenState()
  }
}

function togglePlayerFullscreen() {
  if (isPlayerFullscreen.value) {
    exitPlayerFullscreen()
  } else {
    enterPlayerFullscreen()
  }
}

function stopPlayer() {
  if (isPlayerFullscreen.value) {
    exitPlayerFullscreen()
  }
  resetRecordingUiState()
  playerRunning.value = false
  playerReady.value = false
  pendingBundle = null
  pushLog('info', 'Player stopped.')
}

function sendPlayerCommand(type: 'uk-toggle-fullscreen' | 'uk-toggle-pad' | 'uk-focus') {
  iframeRef.value?.contentWindow?.postMessage({ type }, window.location.origin)
}

function triggerBlobDownload(blob: Blob, filename: string) {
  if (typeof document === 'undefined') return
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = filename
  document.body.appendChild(a)
  a.click()
  document.body.removeChild(a)
  setTimeout(() => URL.revokeObjectURL(url), 1000)
}

function makeMediaFilename(ext: string): string {
  const stem = sanitizeFileStem(screenInfo.value.title || currentFileName.value.replace(/\.rb$/i, ''), 'usakame')
  return `${stem}_${formatFileTimestamp()}.${ext}`
}

async function copyPngToClipboard(blob: Blob): Promise<boolean> {
  if (
    typeof navigator === 'undefined' ||
    !navigator.clipboard?.write ||
    typeof ClipboardItem === 'undefined'
  ) {
    return false
  }
  try {
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })])
    return true
  } catch {
    return false
  }
}

function requestScreenshotFromPlayer(): Promise<{ blob: Blob; width: number; height: number }> {
  return new Promise((resolve, reject) => {
    if (typeof window === 'undefined') {
      reject(new Error(isEn.value ? 'Not running in a browser environment' : 'ブラウザ環境ではありません'))
      return
    }
    const win = iframeRef.value?.contentWindow
    if (!win || !playerRunning.value || !playerReady.value) {
      reject(new Error(isEn.value ? 'Player is not running' : 'プレイヤーが起動していません'))
      return
    }
    const requestId = screenshotReqSeq++
    const timer = setTimeout(() => {
      pendingScreenshots.delete(requestId)
      reject(new Error(isEn.value ? 'Screenshot capture timed out' : 'スクショ撮影がタイムアウトしました'))
    }, 8000)
    pendingScreenshots.set(requestId, { resolve, reject, timer })
    win.postMessage({ type: 'uk-capture-screenshot', requestId }, window.location.origin)
  })
}

function revokeSnsScreenshot() {
  if (snsScreenshot.value) {
    try {
      URL.revokeObjectURL(snsScreenshot.value.url)
    } catch {
      // ignore
    }
    snsScreenshot.value = null
  }
}

async function takeAndDownloadScreenshot() {
  if (isCapturingScreenshot.value) return
  isCapturingScreenshot.value = true
  try {
    const res = await requestScreenshotFromPlayer()
    const filename = makeMediaFilename('png')
    triggerBlobDownload(res.blob, filename)
    const copied = await copyPngToClipboard(res.blob)
    if (copied) {
      pushLog(
        'success',
        isEn.value
          ? `Saved screenshot & copied to clipboard (${res.width}x${res.height})`
          : `スクショを保存 & クリップボードにコピーしました (${res.width}x${res.height})`,
      )
      showBanner(
        'success',
        isEn.value
          ? `📸 Saved screenshot & copied to clipboard (${res.width}×${res.height})`
          : `📸 スクショを保存 ＆ クリップボードにコピーしました (${res.width}×${res.height})`,
      )
    } else {
      pushLog(
        'success',
        isEn.value
          ? `Saved screenshot PNG: ${filename} (${res.width}x${res.height})`
          : `スクショを PNG 保存しました: ${filename} (${res.width}x${res.height})`,
      )
      showBanner(
        'success',
        isEn.value
          ? `📸 Saved screenshot PNG (${res.width}×${res.height})`
          : `📸 スクショを PNG 保存しました (${res.width}×${res.height})`,
      )
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err)
    pushLog('error', isEn.value ? `Screenshot error: ${msg}` : `スクショ撮影エラー: ${msg}`)
    showBanner('error', isEn.value ? `Failed to capture screenshot: ${msg}` : `スクショ撮影に失敗しました: ${msg}`, 5000)
  } finally {
    isCapturingScreenshot.value = false
  }
}

function clearRecordingTimer() {
  if (recordingTimer) {
    clearInterval(recordingTimer)
    recordingTimer = null
  }
}

function resetRecordingUiState() {
  clearRecordingTimer()
  isRecording.value = false
  isRecordingPending.value = false
  recordingElapsedSec.value = 0
}

function toggleRecording() {
  if (typeof window === 'undefined') return
  const win = iframeRef.value?.contentWindow
  if (!win || !playerRunning.value || !playerReady.value) {
    showBanner('warn', isEn.value ? 'Player is not running' : 'プレイヤーが起動していません')
    return
  }
  if (isRecording.value) {
    win.postMessage({ type: 'uk-record-stop' }, window.location.origin)
    return
  }
  if (isRecordingPending.value) return
  isRecordingPending.value = true
  win.postMessage({ type: 'uk-record-start' }, window.location.origin)
}

function detectScoreCandidates(): ScoreCandidate[] {
  if (typeof window === 'undefined') return []
  const candidates: ScoreCandidate[] = []
  const seen = new Set<string>()

  const pushUnique = (item: ScoreCandidate) => {
    const key = `${item.source}:${item.text}`
    if (seen.has(key)) return
    seen.add(key)
    candidates.push(item)
  }

  // 1. Scan localStorage `try_*` keys containing score/highscore/best_score
  try {
    const storageItems: { priority: number; item: ScoreCandidate }[] = []
    for (let i = 0; i < window.localStorage.length; i++) {
      const k = window.localStorage.key(i)
      if (!k || !k.startsWith('try_')) continue
      const shortKey = k.slice(4)
      if (!/(high[\s_-]*score|best[\s_-]*score|hi[\s_-]*score|score)/i.test(shortKey)) {
        continue
      }
      const rawVal = window.localStorage.getItem(k)
      if (rawVal === null || !rawVal.trim()) continue

      let numStr: string | null = null
      const trimmed = rawVal.trim()
      if (/^\d+(?:\.\d+)?$/.test(trimmed)) {
        numStr = trimmed
      } else {
        try {
          const parsed = JSON.parse(trimmed)
          if (typeof parsed === 'number' && Number.isFinite(parsed)) {
            numStr = String(parsed)
          } else if (parsed && typeof parsed === 'object') {
            for (const [pk, pv] of Object.entries(parsed)) {
              if (/(high|best|score)/i.test(pk) && (typeof pv === 'number' || (typeof pv === 'string' && /^\d+$/.test(pv)))) {
                numStr = String(pv)
                break
              }
            }
          }
        } catch {
          const m = trimmed.match(/(\d[\d,]*)/)
          if (m) numStr = m[1].replace(/,/g, '')
        }
      }

      if (numStr && Number(numStr) > 0) {
        const isHigh = /high|best|hi/i.test(shortKey)
        const text = isEn.value
          ? (isHigh ? `High Score: ${numStr}` : `Score: ${numStr}`)
          : (isHigh ? `ハイスコア: ${numStr}` : `スコア: ${numStr}`)
        storageItems.push({
          priority: isHigh ? 0 : 1,
          item: {
            id: `storage:${shortKey}`,
            label: `${text} (${shortKey})`,
            text,
            source: 'storage',
          },
        })
      }
    }
    storageItems.sort((a, b) => a.priority - b.priority)
    for (const s of storageItems) {
      pushUnique(s.item)
    }
  } catch {
    // ignore storage access errors
  }

  // 2. Scan recent console logs for score mentions
  const scoreRegex = /(high\s*score|best\s*score|hi[\s-]*score|ハイスコア|ベストスコア|score|スコア)\s*[:=：]?\s*(\d[\d,]*)/i
  for (let i = logs.value.length - 1; i >= 0 && candidates.length < 6; i--) {
    const entry = logs.value[i]
    const m = entry.text.match(scoreRegex)
    if (!m) continue
    const isHigh = /high|best|hi|ハイ|ベスト/i.test(m[1])
    const labelHead = isEn.value
      ? (isHigh ? 'High Score' : 'Score')
      : (isHigh ? 'ハイスコア' : 'スコア')
    const numStr = m[2].replace(/,/g, '')
    if (!numStr || Number(numStr) <= 0) continue
    const text = `${labelHead}: ${numStr}`
    pushUnique({
      id: `console:${i}:${numStr}`,
      label: isEn.value ? `${text} (Console)` : `${text} (コンソール)`,
      text,
      source: 'console',
    })
  }

  return candidates.slice(0, 5)
}

async function captureSnsPreviewScreenshot() {
  if (!playerRunning.value || !playerReady.value) {
    snsScreenshotError.value = isEn.value
      ? 'Player is stopped. Run the game to capture a screenshot.'
      : 'プレイヤーが停止中です。ゲームを実行するとスクショを撮影できます。'
    return
  }
  snsScreenshotLoading.value = true
  snsScreenshotError.value = ''
  try {
    const res = await requestScreenshotFromPlayer()
    revokeSnsScreenshot()
    const url = URL.createObjectURL(res.blob)
    snsScreenshot.value = {
      blob: res.blob,
      url,
      width: res.width,
      height: res.height,
    }
  } catch (err) {
    snsScreenshotError.value = err instanceof Error ? err.message : String(err)
  } finally {
    snsScreenshotLoading.value = false
  }
}

async function generateSnsShareUrl() {
  if (typeof window === 'undefined') return
  pageOrigin.value = window.location.origin
  pageBaseOriginPath.value = `${window.location.origin}${window.location.pathname}`
  snsUrlGenerating.value = true
  try {
    const res = await buildShareUrl({
      baseOriginPath: pageBaseOriginPath.value,
      code: code.value,
      externalSource: externalSource.value,
      externalBaseCode: externalBaseCode.value,
      locale: locale.value,
    })
    snsAutoUrlLength.value = res.url.length
    snsShareModeLabel.value = res.modeLabel
    if (res.tooLong) {
      snsUrlTooLong.value = true
      snsGeneratedUrl.value = ''
    } else {
      snsUrlTooLong.value = false
      snsGeneratedUrl.value = res.url
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err)
    snsUrlTooLong.value = false
    snsGeneratedUrl.value = ''
    showSnsBanner(
      'error',
      isEn.value ? `Failed to generate share URL: ${msg}` : `共有 URL の生成に失敗しました: ${msg}`,
    )
  } finally {
    snsUrlGenerating.value = false
  }
}

async function openSnsModal() {
  snsModalOpen.value = true
  snsBanner.value = null
  snsTitle.value = screenInfo.value.title || currentFileName.value.replace(/\.rb$/i, '') || 'Usakame Game'
  if (!snsHashtags.value.trim()) {
    snsHashtags.value = '#usakamerb'
  }

  const candidates = detectScoreCandidates()
  snsScoreCandidates.value = candidates
  if (candidates.length > 0 && (!snsComment.value.trim() || snsComment.value === lastAutoSuggestedScore)) {
    snsComment.value = candidates[0].text
    lastAutoSuggestedScore = candidates[0].text
  }

  await Promise.all([
    generateSnsShareUrl(),
    captureSnsPreviewScreenshot(),
  ])
}

function closeSnsModal() {
  snsModalOpen.value = false
  snsBanner.value = null
}

function applyScoreCandidate(candidate: ScoreCandidate) {
  snsComment.value = candidate.text
  lastAutoSuggestedScore = candidate.text
}

function downloadSnsScreenshot() {
  if (!snsScreenshot.value) return
  const filename = makeMediaFilename('png')
  triggerBlobDownload(snsScreenshot.value.blob, filename)
  showSnsBanner('success', isEn.value ? `💾 Saved ${filename}` : `💾 ${filename} を保存しました`)
}

async function copySnsScreenshotOnly() {
  if (!snsScreenshot.value) return
  const copied = await copyPngToClipboard(snsScreenshot.value.blob)
  if (copied) {
    showSnsBanner(
      'success',
      isEn.value
        ? '📋 Screenshot copied to clipboard (paste with Ctrl+V / Cmd+V in your post)'
        : '📋 スクショ画像をクリップボードにコピーしました（SNS の投稿欄で Ctrl+V / Cmd+V で貼り付けできます）',
    )
  } else {
    const filename = makeMediaFilename('png')
    triggerBlobDownload(snsScreenshot.value.blob, filename)
    showSnsBanner(
      'warn',
      isEn.value
        ? `Clipboard image copy is not supported in this browser; saved ${filename} instead`
        : `このブラウザでは画像の直接コピーに未対応のため、${filename} を保存しました`,
    )
  }
}

function onOpenXIntent() {
  showSnsBanner(
    'info',
    isEn.value
      ? 'Opened X post composer. Paste your copied screenshot (Ctrl+V / Cmd+V) or attach the saved PNG.'
      : 'X の投稿画面を開きました。コピーしたスクショは投稿欄で貼り付け（Ctrl+V / ペースト）または保存した PNG を添付してください',
    8000,
  )
}

async function shareWithNativeSheet() {
  if (typeof navigator === 'undefined' || typeof navigator.share !== 'function') return
  try {
    const shareData: ShareData = {
      title: snsTitle.value || 'Try Usakame',
      text: snsPostText.value,
    }
    if (snsScreenshot.value && typeof File !== 'undefined') {
      const file = new File([snsScreenshot.value.blob], makeMediaFilename('png'), {
        type: 'image/png',
      })
      if (typeof navigator.canShare === 'function' && navigator.canShare({ files: [file] })) {
        shareData.files = [file]
      }
    }
    await navigator.share(shareData)
  } catch (err) {
    if (err instanceof Error && err.name === 'AbortError') return
    const msg = err instanceof Error ? err.message : String(err)
    showSnsBanner(
      'warn',
      isEn.value ? `Could not open share sheet: ${msg}` : `共有シートを開けませんでした: ${msg}`,
      5000,
    )
  }
}

async function copySnsPostText() {
  const ok = await copyText(snsPostText.value)
  if (ok) {
    showSnsBanner(
      'success',
      isEn.value
        ? '📋 Copied post text (ready to paste into Bluesky / Mastodon / Discord, etc.)'
        : '📋 投稿文をコピーしました（Bluesky / Mastodon / Discord 等に貼り付けできます）',
    )
  } else {
    showSnsBanner('warn', isEn.value ? 'Failed to copy post text' : '投稿文のコピーに失敗しました')
  }
}

async function copySnsUrlOnly() {
  if (!effectiveShareUrl.value) return
  const ok = await copyText(effectiveShareUrl.value)
  if (ok) {
    showSnsBanner(
      'success',
      isEn.value
        ? `🔗 Copied play URL (${effectiveShareUrl.value.length} chars)`
        : `🔗 プレイ URL をコピーしました (${effectiveShareUrl.value.length} 文字)`,
    )
  } else {
    showSnsBanner('warn', isEn.value ? 'Failed to copy URL' : 'URL のコピーに失敗しました')
  }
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
  pushLog('info', `Loaded template: ${isEn.value ? sample.nameEn : sample.name}`)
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
    const { url: shareUrl, modeLabel, tooLong } = await buildShareUrl({
      baseOriginPath,
      code: code.value,
      externalSource: externalSource.value,
      externalBaseCode: externalBaseCode.value,
      locale: locale.value,
    })

    if (tooLong) {
      pushLog(
        'warn',
        isEn.value
          ? `Share URL is too long (${shareUrl.length} chars). Open "📣 Share" to use a GitHub Gist URL, or click "💾 Save" to share the file.`
          : `共有 URL が長すぎます (${shareUrl.length} 文字)。「📣 SNS でシェア」から GitHub Gist 共有手順を確認するか、「💾 保存」でファイル共有してください。`,
      )
      showBanner(
        'warn',
        isEn.value
          ? `URL is too long (${shareUrl.length} chars). Use GitHub Gist in "📣 Share" or download with "💾 Save".`
          : `URL が長すぎます (${shareUrl.length} 文字)。「📣 SNS でシェア」から Gist 共有または「💾 保存」をご利用ください。`,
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
      const msg = isEn.value
        ? `Copied ${modeLabel} (${shareUrl.length} chars)`
        : `${modeLabel} をコピーしました (${shareUrl.length} 文字)`
      pushLog('success', msg)
      showBanner('success', msg)
    } else {
      showBanner('warn', isEn.value ? 'Failed to copy to clipboard' : 'クリップボードへのコピーに失敗しました')
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err)
    pushLog('error', isEn.value ? `Share URL error: ${msg}` : `シェア URL 生成エラー: ${msg}`)
    showBanner('error', isEn.value ? `Failed to generate share URL: ${msg}` : `シェア URL の生成に失敗しました: ${msg}`, 5000)
  }
}

async function pasteAndRunFromClipboard() {
  if (typeof navigator === 'undefined' || !navigator.clipboard?.readText) {
    showBanner(
      'warn',
      isEn.value
        ? 'Clipboard read is not supported in this browser. Paste into the editor with Ctrl+V / Cmd+V.'
        : 'このブラウザではクリップボード読み取りに対応していません。エディタに Ctrl+V で貼り付けてください。',
      5000,
    )
    return
  }
  try {
    let text = await navigator.clipboard.readText()
    if (!text || !text.trim()) {
      showBanner('warn', isEn.value ? 'Clipboard is empty' : 'クリップボードが空です')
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
    const lines = text.split('\n').length
    pushLog(
      'info',
      isEn.value
        ? `Pasted ${lines} lines from clipboard`
        : `クリップボードから ${lines} 行を貼り付けました`,
    )
    await compileAndRun({ freshRestart: true })
  } catch {
    showBanner(
      'warn',
      isEn.value
        ? 'Clipboard read permission denied. Click inside the editor and press Ctrl+A then Ctrl+V.'
        : 'クリップボードの読み取りが拒否されました。エディタ内で Ctrl+A → Ctrl+V してください。',
      5000,
    )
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
  const lines = text.split('\n').length
  pushLog(
    'info',
    isEn.value
      ? `Loaded local file: ${file.name} (${lines} lines)`
      : `Loaded local file: ${file.name} (${lines} 行)`,
  )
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
    if (isPlayerFullscreen.value) {
      postFullscreenStateToPlayer(true)
    }
    if (pendingBundle) {
      const { bytes, mode } = pendingBundle
      pendingBundle = null
      sendBundleToIframe(bytes, mode)
    }
  } else if (data.type === 'uk-request-fullscreen') {
    enterPlayerFullscreen({ pseudoOnly: Boolean(data.pseudoOnly) })
  } else if (data.type === 'uk-exit-fullscreen') {
    exitPlayerFullscreen()
  } else if (data.type === 'uk-toggle-fullscreen') {
    togglePlayerFullscreen()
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
  } else if (data.type === 'uk-screenshot') {
    const reqId = Number(data.requestId)
    const entry = pendingScreenshots.get(reqId)
    if (entry) {
      clearTimeout(entry.timer)
      pendingScreenshots.delete(reqId)
      const blob = new Blob([data.buffer], { type: 'image/png' })
      entry.resolve({
        blob,
        width: Number(data.width) || screenInfo.value.width,
        height: Number(data.height) || screenInfo.value.height,
      })
    }
  } else if (data.type === 'uk-screenshot-error') {
    const reqId = Number(data.requestId)
    const entry = pendingScreenshots.get(reqId)
    if (entry) {
      clearTimeout(entry.timer)
      pendingScreenshots.delete(reqId)
      entry.reject(
        new Error(
          String(
            data.error ||
              (isEn.value ? 'Failed to capture screenshot' : 'スクショ撮影に失敗しました'),
          ),
        ),
      )
    }
  } else if (data.type === 'uk-record-started') {
    isRecordingPending.value = false
    isRecording.value = true
    recordingElapsedSec.value = 0
    clearRecordingTimer()
    const startedAt = Date.now()
    recordingTimer = setInterval(() => {
      const elapsed = Math.floor((Date.now() - startedAt) / 1000)
      recordingElapsedSec.value = Math.min(MAX_RECORDING_SECONDS, elapsed)
      if (elapsed >= MAX_RECORDING_SECONDS) {
        clearRecordingTimer()
        iframeRef.value?.contentWindow?.postMessage({ type: 'uk-record-stop' }, window.location.origin)
      }
    }, 250)
    const audioLabel = isEn.value
      ? (data.hasAudio ? 'with audio' : 'video only')
      : (data.hasAudio ? '音声付き' : '映像のみ')
    pushLog(
      'info',
      isEn.value
        ? `Recording started (${data.mimeType || 'video/webm'} / ${audioLabel} / max ${MAX_RECORDING_SECONDS}s)`
        : `録画を開始しました (${data.mimeType || 'video/webm'} / ${audioLabel} / 最大 ${MAX_RECORDING_SECONDS} 秒)`,
    )
  } else if (data.type === 'uk-record-complete') {
    resetRecordingUiState()
    const mimeType = String(data.mimeType || 'video/webm')
    const ext = String(data.ext || (mimeType.toLowerCase().includes('mp4') ? 'mp4' : 'webm'))
    const blob = new Blob([data.buffer], { type: mimeType })
    const filename = makeMediaFilename(ext)
    triggerBlobDownload(blob, filename)
    const kb = (blob.size / 1024).toFixed(0)
    const sec = ((Number(data.durationMs) || 0) / 1000).toFixed(1)
    const autoNote = data.autoStopped
      ? (isEn.value ? ` (auto-stopped at ${MAX_RECORDING_SECONDS}s)` : `（最大 ${MAX_RECORDING_SECONDS} 秒で自動停止）`)
      : ''
    pushLog(
      'success',
      isEn.value
        ? `Saved gameplay video: ${filename} (${sec}s / ${kb} KB)${autoNote}`
        : `プレイ動画を保存しました: ${filename} (${sec}s / ${kb} KB)${autoNote}`,
    )
    showBanner(
      'success',
      isEn.value
        ? `🎬 Saved gameplay video: ${filename} (${sec}s / ${kb} KB)${autoNote}`
        : `🎬 プレイ動画を保存しました: ${filename} (${sec}秒 / ${kb} KB)${autoNote}`,
      5000,
    )
  } else if (data.type === 'uk-record-error') {
    resetRecordingUiState()
    const msg = String(data.error || (isEn.value ? 'Recording failed' : '録画に失敗しました'))
    pushLog('error', isEn.value ? `Recording error: ${msg}` : `録画エラー: ${msg}`)
    showBanner('error', isEn.value ? `Recording error: ${msg}` : `録画エラー: ${msg}`, 5000)
  }
}

function handleWindowKeydown(ev: KeyboardEvent) {
  if (ev.key === 'Escape') {
    if (snsModalOpen.value) {
      closeSnsModal()
    } else if (isPseudoFullscreen.value) {
      exitPlayerFullscreen()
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

  const extRes = resolveExternalSource(window.location.search, window.location.origin, locale.value)
  const hashPayload = parseHashPayload(window.location.hash)

  if (!extRes.ok) {
    pushLog('error', extRes.error)
    showBanner('error', extRes.error, 6000)
    return
  }

  if (extRes.source) {
    pushLog(
      'info',
      isEn.value ? `Loading external source: ${extRes.source.url}` : `外部ソースを読み込み中: ${extRes.source.url}`,
    )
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
        pushLog(
          'success',
          isEn.value
            ? `Applied Remix patch (${patch.h.length} hunks)`
            : `Remix パッチを適用しました (${patch.h.length} 箇所)`,
        )
      } else {
        setEditorCode(baseText)
        const lines = baseText.split('\n').length
        pushLog(
          'success',
          isEn.value
            ? `Loaded external source (${lines} lines)`
            : `外部ソースを読み込みました (${lines} 行)`,
        )
      }
      return
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      pushLog(
        'error',
        isEn.value ? `Failed to load external source: ${msg}` : `外部ソースの読み込みに失敗しました: ${msg}`,
      )
      showBanner(
        'error',
        isEn.value ? `Failed to load external source: ${msg}` : `外部ソースの読み込みに失敗: ${msg}`,
        6000,
      )
      return
    }
  }

  if (hashPayload?.type === 'code') {
    try {
      const decoded = await decompressBase64UrlToText(hashPayload.data)
      setEditorCode(decoded)
      const lines = decoded.split('\n').length
      pushLog(
        'success',
        isEn.value
          ? `Loaded code from share URL (${lines} lines)`
          : `共有 URL からコードを読み込みました (${lines} 行)`,
      )
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      pushLog(
        'error',
        isEn.value ? `Failed to decode share URL: ${msg}` : `共有 URL の展開に失敗しました: ${msg}`,
      )
      showBanner(
        'error',
        isEn.value ? 'Failed to decode code from share URL' : '共有 URL のコード展開に失敗しました',
        5000,
      )
    }
  }
}

onMounted(async () => {
  pageOrigin.value = window.location.origin
  pageBaseOriginPath.value = `${window.location.origin}${window.location.pathname}`
  try {
    if (
      typeof navigator !== 'undefined' &&
      typeof navigator.share === 'function' &&
      typeof navigator.canShare === 'function' &&
      typeof File !== 'undefined'
    ) {
      const dummy = new File([new Uint8Array([0])], 'shot.png', { type: 'image/png' })
      canNativeShareWithFile.value = navigator.canShare({ files: [dummy] })
    }
  } catch {
    canNativeShareWithFile.value = false
  }
  window.addEventListener('message', handleWindowMessage)
  window.addEventListener('keydown', handleWindowKeydown)
  document.addEventListener('fullscreenchange', syncPlayerFullscreenState)
  document.addEventListener('webkitfullscreenchange', syncPlayerFullscreenState as EventListener)
  // Start loading mrbc.wasm immediately in parallel with CodeMirror & URL parsing
  const warmupPromise = warmupMrbcCompiler().catch(() => {})
  await initCodeMirror()
  await loadInitialSourceFromUrl()
  await warmupPromise
  await compileAndRun({ freshRestart: true, silent: true })
})

onBeforeUnmount(() => {
  window.removeEventListener('message', handleWindowMessage)
  window.removeEventListener('keydown', handleWindowKeydown)
  document.removeEventListener('fullscreenchange', syncPlayerFullscreenState)
  document.removeEventListener('webkitfullscreenchange', syncPlayerFullscreenState as EventListener)
  applyBodyScrollLock(false)
  if (bannerTimer) clearTimeout(bannerTimer)
  if (snsBannerTimer) clearTimeout(snsBannerTimer)
  resetRecordingUiState()
  for (const entry of pendingScreenshots.values()) {
    clearTimeout(entry.timer)
    entry.reject(new Error('Component unmounted'))
  }
  pendingScreenshots.clear()
  revokeSnsScreenshot()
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
          :aria-label="isEn ? 'Select a sample template' : 'サンプルテンプレートを選択'"
          @change="onSelectSample"
        >
          <option v-for="s in TRY_SAMPLES" :key="s.id" :value="s.id">
            {{ isEn ? s.nameEn : s.name }}
          </option>
        </select>
        <span v-if="isRemixMode" class="uk-remix-pill" :class="{ modified: isRemixModified }">
          Remix: {{ externalSource?.label }}{{ isRemixModified ? (isEn ? ' (edited)' : ' (編集中)') : '' }}
        </span>
      </div>

      <div class="uk-try-toolbar-actions">
        <button
          type="button"
          class="uk-try-btn uk-try-btn-primary"
          :disabled="isCompiling"
          :title="isEn ? 'Compile and run (Ctrl+Enter / Cmd+Enter)' : 'コンパイルして実行 (Ctrl+Enter / Cmd+Enter)'"
          @click="compileAndRun()"
        >
          {{
            isCompiling
              ? (isEn ? '⏳ Compiling...' : '⏳ コンパイル中...')
              : (isEn ? '▶ Run (Ctrl+Enter)' : '▶ 実行 (Ctrl+Enter)')
          }}
        </button>
        <button
          type="button"
          class="uk-try-btn"
          :title="isEn ? 'Paste full Ruby script from clipboard and run' : 'クリップボードの Ruby コードを丸ごと貼り付けて実行'"
          @click="pasteAndRunFromClipboard"
        >
          {{ isEn ? '📋 Paste & Run' : '📋 貼り付けて実行' }}
        </button>
        <button
          type="button"
          class="uk-try-btn uk-try-btn-accent"
          :title="isEn ? 'Share on SNS with screenshot, score & hashtags' : 'スクショ・スコア・ハッシュタグ付きで SNS へシェア'"
          @click="openSnsModal"
        >
          {{ isEn ? '📣 Share' : '📣 SNS でシェア' }}
        </button>
        <button
          type="button"
          class="uk-try-btn"
          :title="isEn ? 'Copy share URL to clipboard' : '共有 URL をクリップボードへコピー'"
          @click="shareCurrentCode"
        >
          {{ isEn ? '🔗 Share URL' : '🔗 シェア URL' }}
        </button>
        <button
          type="button"
          class="uk-try-btn"
          :title="isEn ? 'Open a local .rb file' : '.rb ファイルを開く'"
          @click="triggerFileOpen"
        >
          {{ isEn ? '📂 Open' : '📂 開く' }}
        </button>
        <button
          type="button"
          class="uk-try-btn"
          :title="isEn ? 'Save current code as game.rb' : '編集中のコードを game.rb として保存'"
          @click="downloadGameRb"
        >
          {{ isEn ? '💾 Save' : '💾 保存' }}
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
            <span class="uk-pane-meta">{{ isEn ? `${lineCount} lines` : `${lineCount} 行` }}</span>
          </span>
          <span class="uk-pane-meta">{{ lastBuildSummary }}</span>
        </div>

        <div class="uk-editor-wrap">
          <div ref="editorHostRef" class="uk-cm-host" />
          <div v-if="isDraggingFile" class="uk-drop-overlay">
            <div class="uk-drop-box">
              {{ isEn ? '📄 Drop a .rb file here to load' : '📄 ここに .rb ファイルをドロップして読み込み' }}
            </div>
          </div>
        </div>

        <!-- Console & Error Panel -->
        <div class="uk-console-panel">
          <div class="uk-console-header">
            <span>{{ isEn ? 'Console / Errors' : 'コンソール / エラー出力' }}</span>
            <button type="button" class="uk-mini-link" @click="clearLogs">
              {{ isEn ? 'Clear' : 'クリア' }}
            </button>
          </div>
          <div class="uk-console-body">
            <div v-if="logs.length === 0" class="uk-console-empty">
              <template v-if="isEn">
                No output yet. Edit the code and press <code>Ctrl+Enter</code> to run immediately.
              </template>
              <template v-else>
                出力はまだありません。コードを編集して <code>Ctrl+Enter</code> で即座に実行できます。
              </template>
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
              :title="isEn ? 'Save & copy a crisp pixel-art PNG screenshot' : '現在の画面をドット絵高精細 PNG で保存 ＆ コピー'"
              :disabled="!playerRunning || !playerReady || isCapturingScreenshot"
              @click="takeAndDownloadScreenshot"
            >
              {{
                isCapturingScreenshot
                  ? (isEn ? '⏳ Capturing...' : '⏳ 撮影中...')
                  : (isEn ? '📸 Shot' : '📸 スクショ')
              }}
            </button>
            <button
              type="button"
              class="uk-try-btn uk-try-btn-sm"
              :class="{ 'uk-try-btn-recording': isRecording }"
              :title="
                isRecording
                  ? (isEn ? 'Stop recording and save video file' : '録画を停止して動画ファイルを保存')
                  : (isEn ? 'Record gameplay video with audio (up to 30s)' : '音声付きプレイ動画を録画（最大30秒）')
              "
              :disabled="!playerRunning || !playerReady || isRecordingPending"
              @click="toggleRecording"
            >
              <template v-if="isRecording">⏹ {{ isEn ? 'Stop' : '停止' }} ({{ recordingTimeLabel }})</template>
              <template v-else-if="isRecordingPending">{{ isEn ? '⏳ Starting...' : '⏳ 準備中...' }}</template>
              <template v-else>{{ isEn ? '🔴 Rec' : '🔴 録画' }}</template>
            </button>
            <button
              type="button"
              class="uk-try-btn uk-try-btn-sm"
              :title="isEn ? 'Toggle virtual gamepad' : '仮想パッドの表示切替'"
              :disabled="!playerRunning"
              @click="sendPlayerCommand('uk-toggle-pad')"
            >
              🎮 PAD
            </button>
            <button
              type="button"
              class="uk-try-btn uk-try-btn-sm"
              :class="{ 'uk-try-btn-primary': isPlayerFullscreen }"
              :title="isEn ? 'Toggle fullscreen' : 'フルスクリーン切替'"
              :aria-pressed="isPlayerFullscreen ? 'true' : 'false'"
              :disabled="!playerRunning"
              @click="togglePlayerFullscreen"
            >
              {{
                isPlayerFullscreen
                  ? (isEn ? '✕ Exit Full' : '✕ 全画面解除')
                  : (isEn ? '⛶ Full' : '⛶ 全画面')
              }}
            </button>
            <button
              type="button"
              class="uk-try-btn uk-try-btn-sm"
              :title="isEn ? 'Restart from beginning' : '最初からリセット再起動'"
              @click="resetPlayer"
            >
              {{ isEn ? '↻ Reset' : '↻ リセット' }}
            </button>
            <button
              v-if="playerRunning"
              type="button"
              class="uk-try-btn uk-try-btn-sm uk-try-btn-danger"
              :title="isEn ? 'Stop player' : '実行を停止'"
              @click="stopPlayer"
            >
              {{ isEn ? '■ Stop' : '■ 停止' }}
            </button>
            <button
              v-else
              type="button"
              class="uk-try-btn uk-try-btn-sm uk-try-btn-primary"
              @click="resetPlayer"
            >
              {{ isEn ? '▶ Resume' : '▶ 再開' }}
            </button>
          </div>
        </div>

        <div
          ref="playerStageRef"
          class="uk-player-stage"
          :class="{
            'is-fullscreen': isPlayerFullscreen,
            'is-pseudo-fullscreen': isPseudoFullscreen,
          }"
        >
          <iframe
            v-if="playerRunning"
            ref="iframeRef"
            :key="iframeKey"
            src="/try/player.html?v=3"
            title="Try Usakame WASM Player"
            class="uk-player-iframe"
            allow="autoplay; gamepad; fullscreen"
            allowfullscreen
          />
          <div v-else class="uk-player-stopped">
            <p>{{ isEn ? 'Player is stopped' : 'プレイヤーは停止中です' }}</p>
            <button type="button" class="uk-try-btn uk-try-btn-primary" @click="resetPlayer">
              {{ isEn ? '▶ Run Game' : '▶ ゲームを実行する' }}
            </button>
          </div>
        </div>

        <div class="uk-player-guide">
          <div class="uk-guide-row">
            <template v-if="isEn">
              <strong>Controls:</strong> Arrow keys (Move) / <code>Z</code> (Button 1) / <code>X</code> (Button 2) / Gamepad &amp; Virtual Pad supported
            </template>
            <template v-else>
              <strong>操作:</strong> 矢印キー（移動） / <code>Z</code>（ボタン1） / <code>X</code>（ボタン2） / ゲームパッド・仮想パッド対応
            </template>
          </div>
          <div class="uk-guide-row">
            <template v-if="isEn">
              <strong>AI Workflow:</strong>
              Generate a prompt in <a :href="`${basePrefix}/prompt/`">Prompt Maker</a>, send it to Gemini or ChatGPT, copy the generated <code>game.rb</code>, and click
              <strong>"📋 Paste &amp; Run"</strong> above to play instantly (<a :href="`${basePrefix}/guide/browser-gamedev`">step-by-step guide</a>).
            </template>
            <template v-else>
              <strong>AI 連携:</strong>
              <a href="/prompt/">プロンプトメーカー</a> で作成したプロンプトを Gemini や ChatGPT に投げ、生成された <code>game.rb</code> をコピーして上の
              <strong>「📋 貼り付けて実行」</strong> を押すだけで今すぐ遊べます（<a href="/guide/browser-gamedev">詳しい手順ガイド</a>）。
            </template>
          </div>
        </div>
      </section>
    </div>

    <!-- SNS Share Modal -->
    <div
      v-if="snsModalOpen"
      class="uk-modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="uk-sns-modal-title"
      @click.self="closeSnsModal"
    >
      <div class="uk-modal-card">
        <div class="uk-modal-header">
          <h2 id="uk-sns-modal-title" class="uk-modal-title">
            {{ isEn ? '📣 Share on Social Media' : '📣 SNS でシェア' }}
          </h2>
          <button
            type="button"
            class="uk-modal-close"
            :aria-label="isEn ? 'Close modal' : 'モーダルを閉じる'"
            @click="closeSnsModal"
          >
            ✕
          </button>
        </div>

        <div v-if="snsBanner" class="uk-modal-banner" :class="`is-${snsBanner.kind}`">
          {{ snsBanner.text }}
        </div>

        <div class="uk-modal-body">
          <!-- Screenshot preview column -->
          <div class="uk-sns-media-col">
            <div class="uk-sns-section-label">
              <span>{{ isEn ? 'Latest Screenshot Preview' : '最新スクショプレビュー' }}</span>
              <span v-if="snsScreenshot" class="uk-pane-meta">
                {{ snsScreenshot.width }}×{{ snsScreenshot.height }} PNG
              </span>
            </div>

            <div class="uk-sns-shot-frame">
              <div v-if="snsScreenshotLoading" class="uk-sns-shot-placeholder">
                {{ isEn ? '📸 Capturing screenshot...' : '📸 スクショを撮影中...' }}
              </div>
              <img
                v-else-if="snsScreenshot"
                :src="snsScreenshot.url"
                :alt="isEn ? `Screenshot of ${snsTitle || 'Usakame'}` : `${snsTitle || 'Usakame'} のスクリーンショット`"
                class="uk-sns-shot-img"
              />
              <div v-else class="uk-sns-shot-placeholder">
                {{ snsScreenshotError || (isEn ? 'No screenshot captured yet' : 'スクショはまだ撮影されていません') }}
              </div>
            </div>

            <div class="uk-sns-shot-actions">
              <button
                type="button"
                class="uk-try-btn uk-try-btn-sm"
                :disabled="!playerRunning || !playerReady || snsScreenshotLoading"
                @click="captureSnsPreviewScreenshot"
              >
                {{ isEn ? '🔄 Retake' : '🔄 撮り直す' }}
              </button>
              <button
                type="button"
                class="uk-try-btn uk-try-btn-sm"
                :disabled="!snsScreenshot"
                @click="downloadSnsScreenshot"
              >
                {{ isEn ? '💾 Save PNG' : '💾 PNG 保存' }}
              </button>
              <button
                type="button"
                class="uk-try-btn uk-try-btn-sm"
                :disabled="!snsScreenshot"
                @click="copySnsScreenshotOnly"
              >
                {{ isEn ? '📋 Copy Image' : '📋 画像をコピー' }}
              </button>
            </div>
            <p class="uk-sns-shot-hint">
              {{
                isEn
                  ? 'To attach the image on X or other sites, click "📋 Copy Image" or "💾 Save PNG" first (long-press the image on mobile).'
                  : 'X 等に画像を貼るには先に「📋 画像をコピー」または「💾 PNG 保存」（スマホは画像長押し）してから投稿してください。'
              }}
            </p>
          </div>

          <!-- Form & preview column -->
          <div class="uk-sns-form-col">
            <div class="uk-sns-field">
              <label for="uk-sns-title-input" class="uk-sns-label">
                {{ isEn ? 'Game Title' : 'ゲームタイトル' }}
              </label>
              <input
                id="uk-sns-title-input"
                v-model="snsTitle"
                type="text"
                class="uk-sns-input"
                :placeholder="isEn ? 'Enter game title' : 'ゲームタイトルを入力'"
              />
            </div>

            <div class="uk-sns-field">
              <label for="uk-sns-comment-input" class="uk-sns-label">
                {{ isEn ? 'Score / Comment' : 'スコア / ひとこと' }}
              </label>
              <input
                id="uk-sns-comment-input"
                v-model="snsComment"
                type="text"
                class="uk-sns-input"
                :placeholder="isEn ? 'e.g. New High Score 1200! Give it a try!' : '例: ハイスコア 1200 達成！ ぜひ遊んでみてね'"
              />
              <div v-if="snsScoreCandidates.length > 0" class="uk-sns-candidates">
                <span class="uk-sns-candidates-title">{{ isEn ? 'Detected scores:' : 'スコア候補:' }}</span>
                <button
                  v-for="cand in snsScoreCandidates"
                  :key="cand.id"
                  type="button"
                  class="uk-sns-chip"
                  @click="applyScoreCandidate(cand)"
                >
                  ✨ {{ cand.label }}
                </button>
              </div>
            </div>

            <div class="uk-sns-field">
              <label for="uk-sns-tags-input" class="uk-sns-label">
                {{ isEn ? 'Hashtags' : 'ハッシュタグ' }}
              </label>
              <input
                id="uk-sns-tags-input"
                v-model="snsHashtags"
                type="text"
                class="uk-sns-input"
                placeholder="#usakamerb"
              />
            </div>

            <div class="uk-sns-field">
              <div class="uk-sns-label-row">
                <label class="uk-sns-label">{{ isEn ? 'Share URL' : '共有 URL' }}</label>
                <span v-if="snsUrlGenerating" class="uk-pane-meta">
                  {{ isEn ? 'Generating...' : '生成中...' }}
                </span>
                <span v-else-if="!snsUrlTooLong && effectiveShareUrl" class="uk-pane-meta">
                  {{
                    isEn
                      ? `${snsShareModeLabel} (${effectiveShareUrl.length} chars)`
                      : `${snsShareModeLabel}（${effectiveShareUrl.length} 文字）`
                  }}
                </span>
              </div>

              <div v-if="snsUrlTooLong" class="uk-sns-gist-box">
                <p class="uk-sns-gist-warn">
                  <template v-if="isEn">
                    ⚠️ Code share URL exceeds the recommended limit ({{ MAX_RECOMMENDED_URL_LENGTH.toLocaleString() }} chars; currently {{ snsAutoUrlLength.toLocaleString() }} chars).
                    For longer games, follow the
                    <a
                      :href="gistGuideHref"
                      target="_blank"
                      rel="noopener noreferrer"
                    >
                      GitHub Gist sharing guide
                    </a>
                    and paste the Raw URL below to share a short <code>?src=...</code> link.
                  </template>
                  <template v-else>
                    ⚠️ コード共有 URL が推奨上限（{{ MAX_RECOMMENDED_URL_LENGTH.toLocaleString() }} 文字）を超えています（現在 {{ snsAutoUrlLength.toLocaleString() }} 文字）。
                    長いゲームは
                    <a
                      :href="gistGuideHref"
                      target="_blank"
                      rel="noopener noreferrer"
                    >
                      GitHub Gist を使った共有手順
                    </a>
                    に沿って Raw URL を用意し、下に貼り付けると短い <code>?src=...</code> URL で共有できます。
                  </template>
                </p>
                <input
                  v-model="snsManualGistUrl"
                  type="url"
                  class="uk-sns-input"
                  placeholder="https://gist.githubusercontent.com/<user>/<id>/raw/game.rb"
                  :aria-label="isEn ? 'Enter GitHub Gist Raw URL' : 'GitHub Gist Raw URL を入力'"
                />
                <div
                  v-if="!manualGistResolution.ok"
                  class="uk-sns-field-error"
                >
                  {{ manualGistResolution.error }}
                </div>
                <div
                  v-else-if="manualGistResolution.url"
                  class="uk-sns-url-readonly"
                >
                  {{ manualGistResolution.url }}
                </div>
              </div>

              <div v-else class="uk-sns-url-readonly">
                {{ snsUrlGenerating ? (isEn ? 'Generating URL...' : 'URL を生成しています...') : (effectiveShareUrl || '—') }}
              </div>
            </div>

            <div class="uk-sns-field">
              <div class="uk-sns-label-row">
                <label class="uk-sns-label">{{ isEn ? 'Post Preview' : '投稿文プレビュー' }}</label>
                <span class="uk-pane-meta">
                  {{ isEn ? `${snsPostText.length} chars` : `${snsPostText.length} 文字` }}
                </span>
              </div>
              <pre class="uk-sns-preview-text">{{ snsPostText }}</pre>
            </div>
          </div>
        </div>

        <div class="uk-modal-footer">
          <button
            v-if="canNativeShareWithFile"
            type="button"
            class="uk-try-btn uk-try-btn-primary"
            @click="shareWithNativeSheet"
          >
            {{ isEn ? '📤 Share with Image' : '📤 画像付きでシェア' }}
          </button>
          <a
            :href="xIntentUrl"
            target="_blank"
            rel="noopener noreferrer"
            class="uk-try-btn uk-sns-x-btn"
            :class="{ 'uk-try-btn-primary': !canNativeShareWithFile }"
            @click="onOpenXIntent"
          >
            {{ isEn ? '𝕏 Post on X' : '𝕏 X で投稿' }}
          </a>
          <button
            type="button"
            class="uk-try-btn"
            @click="copySnsPostText"
          >
            {{ isEn ? '📋 Copy Post Text' : '📋 投稿文をコピー' }}
          </button>
          <button
            type="button"
            class="uk-try-btn"
            :disabled="!effectiveShareUrl"
            @click="copySnsUrlOnly"
          >
            {{ isEn ? '🔗 Copy Play URL' : '🔗 プレイ URL のみコピー' }}
          </button>
        </div>
      </div>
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

.uk-try-btn-accent {
  border-color: rgba(255, 163, 0, 0.55);
  background: rgba(255, 163, 0, 0.14);
  color: #ffd17a;
}

.uk-try-btn-accent:hover:not(:disabled) {
  border-color: #ffa300;
  background: rgba(255, 163, 0, 0.24);
  color: #ffe3ad;
}

.uk-try-btn-recording {
  border-color: #ff4d79;
  background: rgba(255, 0, 77, 0.24);
  color: #ff99b8;
  animation: uk-rec-pulse 1.2s ease-in-out infinite;
}

.uk-try-btn-recording:hover:not(:disabled) {
  border-color: #ff004d;
  background: rgba(255, 0, 77, 0.34);
  color: #fff1e8;
}

@keyframes uk-rec-pulse {
  0%,
  100% {
    box-shadow: 0 0 0 0 rgba(255, 0, 77, 0.45);
  }
  50% {
    box-shadow: 0 0 0 4px rgba(255, 0, 77, 0);
  }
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
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 6px 8px;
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
  flex-wrap: wrap;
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

.uk-player-stage.is-pseudo-fullscreen {
  position: fixed;
  inset: 0;
  z-index: 9999;
  width: 100%;
  height: 100vh;
  height: 100dvh;
  min-height: 0;
  margin: 0;
  padding: 0;
  background: #0d1117;
  touch-action: none;
  overscroll-behavior: none;
}

.uk-player-stage:fullscreen,
.uk-player-stage:-webkit-full-screen {
  width: 100%;
  height: 100%;
  min-height: 0;
  background: #0d1117;
  touch-action: none;
  overscroll-behavior: none;
}

:global(html.uk-try-fs-lock),
:global(body.uk-try-fs-lock) {
  overflow: hidden !important;
  overscroll-behavior: none !important;
  touch-action: none !important;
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

  .uk-player-stage:not(.is-pseudo-fullscreen):not(:fullscreen) {
    height: 400px;
  }
}

/* SNS Share Modal */
.uk-modal-backdrop {
  position: fixed;
  inset: 0;
  z-index: 200;
  background: rgba(5, 8, 14, 0.76);
  backdrop-filter: blur(4px);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 16px;
}

.uk-modal-card {
  width: 100%;
  max-width: 860px;
  max-height: calc(100dvh - 32px);
  display: flex;
  flex-direction: column;
  background: var(--vp-c-bg-alt);
  color: var(--vp-c-text-1);
  border: 1px solid var(--vp-c-border);
  border-radius: 12px;
  box-shadow: 0 20px 56px rgba(0, 0, 0, 0.65);
  overflow: hidden;
}

.uk-modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 16px;
  background: var(--vp-c-bg-soft);
  border-bottom: 1px solid var(--vp-c-border);
}

.uk-modal-title {
  margin: 0;
  font-size: 1rem;
  font-weight: 800;
  color: var(--vp-c-text-1);
  border: none;
  padding: 0;
}

.uk-modal-close {
  background: transparent;
  border: 1px solid var(--vp-c-border);
  color: var(--vp-c-text-2);
  border-radius: 6px;
  width: 30px;
  height: 30px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  font-size: 0.9rem;
}

.uk-modal-close:hover {
  border-color: var(--vp-c-brand-1);
  color: var(--vp-c-text-1);
}

.uk-modal-banner {
  padding: 9px 16px;
  font-size: 0.82rem;
  font-weight: 600;
  border-bottom: 1px solid var(--vp-c-border);
}

.uk-modal-banner.is-success {
  background: rgba(0, 228, 54, 0.14);
  color: #79f29a;
}

.uk-modal-banner.is-info {
  background: rgba(41, 173, 255, 0.14);
  color: #7fd4ff;
}

.uk-modal-banner.is-warn {
  background: rgba(255, 163, 0, 0.16);
  color: #ffcc66;
}

.uk-modal-banner.is-error {
  background: rgba(255, 0, 77, 0.16);
  color: #ff77a8;
}

.uk-modal-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 16px;
  display: grid;
  grid-template-columns: minmax(0, 0.92fr) minmax(0, 1.08fr);
  gap: 18px;
}

.uk-sns-media-col,
.uk-sns-form-col {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
}

.uk-sns-section-label,
.uk-sns-label-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 0.8rem;
  font-weight: 700;
  color: var(--vp-c-text-1);
}

.uk-sns-shot-frame {
  width: 100%;
  aspect-ratio: 4 / 3;
  background: #080b10;
  border: 1px solid var(--vp-c-border);
  border-radius: 8px;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
  padding: 6px;
}

.uk-sns-shot-img {
  max-width: 100%;
  max-height: 100%;
  object-fit: contain;
  image-rendering: pixelated;
  image-rendering: crisp-edges;
  display: block;
}

.uk-sns-shot-placeholder {
  font-size: 0.82rem;
  color: var(--vp-c-text-2);
  text-align: center;
  padding: 12px;
}

.uk-sns-shot-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.uk-sns-shot-hint {
  margin: 0;
  font-size: 0.74rem;
  line-height: 1.45;
  color: var(--vp-c-text-2);
}

.uk-sns-field {
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.uk-sns-label {
  font-size: 0.8rem;
  font-weight: 700;
  color: var(--vp-c-text-1);
}

.uk-sns-input {
  width: 100%;
  padding: 7px 10px;
  border-radius: 6px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 0.86rem;
  outline: none;
}

.uk-sns-input:focus {
  border-color: var(--vp-c-brand-1);
}

.uk-sns-candidates {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin-top: 2px;
}

.uk-sns-candidates-title {
  font-size: 0.74rem;
  color: var(--vp-c-text-2);
}

.uk-sns-chip {
  padding: 3px 8px;
  border-radius: 999px;
  border: 1px solid rgba(41, 173, 255, 0.4);
  background: rgba(41, 173, 255, 0.12);
  color: #7fd4ff;
  font-size: 0.75rem;
  font-weight: 600;
  cursor: pointer;
}

.uk-sns-chip:hover {
  border-color: #29adff;
  background: rgba(41, 173, 255, 0.22);
}

.uk-sns-url-readonly {
  padding: 7px 10px;
  border-radius: 6px;
  border: 1px solid var(--vp-c-border);
  background: #0b0f17;
  color: var(--vp-c-text-2);
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-size: 0.74rem;
  line-height: 1.4;
  word-break: break-all;
  max-height: 62px;
  overflow-y: auto;
}

.uk-sns-gist-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px;
  border-radius: 8px;
  border: 1px solid rgba(255, 163, 0, 0.45);
  background: rgba(255, 163, 0, 0.08);
}

.uk-sns-gist-warn {
  margin: 0;
  font-size: 0.78rem;
  line-height: 1.5;
  color: #ffd17a;
}

.uk-sns-gist-warn a {
  color: #5cc3ff;
  text-decoration: underline;
}

.uk-sns-field-error {
  font-size: 0.76rem;
  color: #ff77a8;
}

.uk-sns-preview-text {
  margin: 0;
  padding: 10px 12px;
  border-radius: 8px;
  border: 1px solid var(--vp-c-border);
  background: #0b0f17;
  color: var(--vp-c-text-1);
  font-family: inherit;
  font-size: 0.82rem;
  line-height: 1.55;
  white-space: pre-wrap;
  word-break: break-all;
  max-height: 140px;
  overflow-y: auto;
}

.uk-modal-footer {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding: 12px 16px;
  background: var(--vp-c-bg-soft);
  border-top: 1px solid var(--vp-c-border);
}

.uk-sns-x-btn {
  text-decoration: none;
}

@media (max-width: 720px) {
  .uk-modal-backdrop {
    padding: 8px;
    align-items: flex-end;
  }

  .uk-modal-card {
    max-height: calc(100dvh - 16px);
    border-radius: 12px 12px 8px 8px;
  }

  .uk-modal-body {
    grid-template-columns: 1fr;
    padding: 12px;
    gap: 14px;
  }

  .uk-modal-footer {
    flex-direction: column;
    align-items: stretch;
  }

  .uk-modal-footer .uk-try-btn {
    justify-content: center;
  }
}
</style>
