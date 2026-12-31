/**
 * Static URL sharing, external game loading, and diff-based Remix patching
 * for Try Usakame.
 *
 * Supported URL forms:
 *   - `#code=<deflate-raw+base64url>`          (standalone shared script)
 *   - `?game=<id>`                              (load from Usakame Games)
 *   - `?src=<allowed-url>`                      (load external .rb file)
 *   - `?game=<id>#patch=<deflate-raw+base64url>` (diff Remix against base game)
 *   - `?src=<url>#patch=<deflate-raw+base64url>` (diff Remix against external src)
 */

const textEncoder = new TextEncoder()
const textDecoder = new TextDecoder('utf-8')

export const MAX_RECOMMENDED_URL_LENGTH = 8000

const ALLOWED_EXTERNAL_HOSTS = new Set([
  'usakame.ongaeshi.me',
  'usakame-games.ongaeshi.me',
  'raw.githubusercontent.com',
  'gist.githubusercontent.com',
])

export function uint8ToBase64Url(bytes: Uint8Array): string {
  let binary = ''
  const chunkSize = 0x8000
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const chunk = bytes.subarray(i, Math.min(i + chunkSize, bytes.length))
    binary += String.fromCharCode(...chunk)
  }
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/g, '')
}

export function base64UrlToUint8(str: string): Uint8Array {
  let b64 = str.replace(/-/g, '+').replace(/_/g, '/')
  while (b64.length % 4 !== 0) {
    b64 += '='
  }
  const binary = atob(b64)
  const out = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i++) {
    out[i] = binary.charCodeAt(i)
  }
  return out
}

async function readStreamToUint8(stream: ReadableStream<Uint8Array>): Promise<Uint8Array> {
  const reader = stream.getReader()
  const chunks: Uint8Array[] = []
  let total = 0
  while (true) {
    const { done, value } = await reader.read()
    if (done) break
    if (value) {
      chunks.push(value)
      total += value.length
    }
  }
  const merged = new Uint8Array(total)
  let offset = 0
  for (const c of chunks) {
    merged.set(c, offset)
    offset += c.length
  }
  return merged
}

export async function compressTextToBase64Url(text: string): Promise<string> {
  const input = textEncoder.encode(text)
  if (typeof CompressionStream === 'undefined') {
    throw new Error('CompressionStream is not supported in this browser')
  }
  const cs = new CompressionStream('deflate-raw')
  const writer = cs.writable.getWriter()
  writer.write(input)
  writer.close()
  const compressed = await readStreamToUint8(cs.readable)
  return uint8ToBase64Url(compressed)
}

export async function decompressBase64UrlToText(encoded: string): Promise<string> {
  const bytes = base64UrlToUint8(encoded)
  if (typeof DecompressionStream === 'undefined') {
    throw new Error('DecompressionStream is not supported in this browser')
  }
  const ds = new DecompressionStream('deflate-raw')
  const writer = ds.writable.getWriter()
  writer.write(bytes)
  writer.close()
  const decompressed = await readStreamToUint8(ds.readable)
  return textDecoder.decode(decompressed)
}

/**
 * Compact line-based patch format:
 *   [startLine, deleteCount, insertedLines[]]
 *   v: 1, h: Hunk[]
 */
export type LineHunk = [number, number, string[]]

export interface CompactLinePatch {
  v: 1
  h: LineHunk[]
}

/**
 * Compute a compact line-level diff between `baseText` and `editedText`.
 * Trims common prefix/suffix first and uses greedy resync matching so even
 * 2,000+ line scripts diff in a few milliseconds without O(N^2) memory spikes.
 */
export function createLinePatch(baseText: string, editedText: string): CompactLinePatch {
  const a = baseText.replace(/\r\n/g, '\n').split('\n')
  const b = editedText.replace(/\r\n/g, '\n').split('\n')

  const hunks: LineHunk[] = []
  let i = 0
  let j = 0

  // Skip common prefix
  while (i < a.length && j < b.length && a[i] === b[j]) {
    i++
    j++
  }

  // Skip common suffix
  let aEnd = a.length
  let bEnd = b.length
  while (aEnd > i && bEnd > j && a[aEnd - 1] === b[bEnd - 1]) {
    aEnd--
    bEnd--
  }

  // Build index of remaining lines in `b` for fast anchor resync
  const bPositions = new Map<string, number[]>()
  for (let k = j; k < bEnd; k++) {
    const line = b[k]
    const arr = bPositions.get(line)
    if (arr) {
      arr.push(k)
    } else {
      bPositions.set(line, [k])
    }
  }

  while (i < aEnd || j < bEnd) {
    if (i < aEnd && j < bEnd && a[i] === b[j]) {
      i++
      j++
      continue
    }

    const startA = i
    const startB = j

    // Look ahead for the nearest resync point where at least 2 consecutive lines match
    // (or 1 unique line match near the end)
    let foundA = aEnd
    let foundB = bEnd
    let bestCost = Number.MAX_SAFE_INTEGER

    const maxLookahead = Math.min(aEnd - startA, 160)
    for (let da = 0; da < maxLookahead; da++) {
      if (da >= bestCost) break
      const line = a[startA + da]
      const candidates = bPositions.get(line)
      if (!candidates) continue

      for (const posB of candidates) {
        if (posB < startB || posB >= bEnd) continue
        const db = posB - startB
        const cost = da + db
        if (cost >= bestCost) break

        // Require 2-line match unless it's the final line of the changed region
        const nextMatch =
          startA + da + 1 >= aEnd ||
          posB + 1 >= bEnd ||
          a[startA + da + 1] === b[posB + 1]
        if (nextMatch) {
          bestCost = cost
          foundA = startA + da
          foundB = posB
          break
        }
      }
    }

    hunks.push([startA, foundA - startA, b.slice(startB, foundB)])
    i = foundA
    j = foundB
  }

  return { v: 1, h: hunks }
}

/**
 * Apply a `CompactLinePatch` produced by `createLinePatch` to `baseText`.
 */
export function applyLinePatch(baseText: string, patch: CompactLinePatch): string {
  if (!patch || patch.v !== 1 || !Array.isArray(patch.h)) {
    throw new Error('Invalid patch format')
  }
  const a = baseText.replace(/\r\n/g, '\n').split('\n')
  const out: string[] = []
  let cursor = 0

  for (const hunk of patch.h) {
    const [start, delCount, inserts] = hunk
    if (start < cursor || start > a.length || delCount < 0 || start + delCount > a.length) {
      throw new Error('Patch does not match base source')
    }
    for (let k = cursor; k < start; k++) {
      out.push(a[k])
    }
    for (const line of inserts) {
      out.push(line)
    }
    cursor = start + delCount
  }

  for (let k = cursor; k < a.length; k++) {
    out.push(a[k])
  }

  return out.join('\n')
}

export interface ExternalSourceResolution {
  url: string
  label: string
  queryParam: 'game' | 'src'
  rawValue: string
}

export type ShareLocale = 'ja' | 'en'

/**
 * Validate and resolve `?game=<id>` or `?src=<url>` query parameters.
 */
export function resolveExternalSource(
  search: string,
  currentOrigin: string,
  locale: ShareLocale = 'ja',
): { ok: true; source: ExternalSourceResolution | null } | { ok: false; error: string } {
  const params = new URLSearchParams(search)
  const gameId = params.get('game')?.trim()
  const srcUrl = params.get('src')?.trim()

  if (gameId) {
    if (!/^[a-zA-Z0-9_-]+$/.test(gameId)) {
      return { ok: false, error: `Invalid game ID: "${gameId}"` }
    }
    return {
      ok: true,
      source: {
        url: `https://usakame-games.ongaeshi.me/games/${gameId}/game.rb`,
        label: `game:${gameId}`,
        queryParam: 'game',
        rawValue: gameId,
      },
    }
  }

  if (srcUrl) {
    try {
      const parsed = new URL(srcUrl, currentOrigin)
      const isSameOrigin = parsed.origin === currentOrigin
      const isAllowedHost =
        parsed.protocol === 'https:' && ALLOWED_EXTERNAL_HOSTS.has(parsed.hostname)
      if (!isSameOrigin && !isAllowedHost) {
        return {
          ok: false,
          error:
            locale === 'en'
              ? `External domain not allowed: ${parsed.hostname} (only same-origin, usakame-games.ongaeshi.me, raw.githubusercontent.com, gist.githubusercontent.com are supported)`
              : `許可されていない外部ドメインです: ${parsed.hostname}（同一オリジン・usakame-games.ongaeshi.me・raw.githubusercontent.com 等のみ対応）`,
        }
      }
      const filename = parsed.pathname.split('/').filter(Boolean).pop() || 'game.rb'
      return {
        ok: true,
        source: {
          url: parsed.toString(),
          label: filename,
          queryParam: 'src',
          rawValue: srcUrl,
        },
      }
    } catch {
      return {
        ok: false,
        error: locale === 'en' ? `Invalid URL: ${srcUrl}` : `不正な URL です: ${srcUrl}`,
      }
    }
  }

  return { ok: true, source: null }
}

/**
 * Parse `#code=...` or `#patch=...` from `window.location.hash`.
 */
export function parseHashPayload(hash: string): { type: 'code' | 'patch'; data: string } | null {
  const trimmed = hash.replace(/^#/, '')
  if (!trimmed) return null
  if (trimmed.startsWith('code=')) {
    return { type: 'code', data: trimmed.slice(5) }
  }
  if (trimmed.startsWith('patch=')) {
    return { type: 'patch', data: trimmed.slice(6) }
  }
  return null
}

export interface GeneratedShareUrl {
  url: string
  modeLabel: string
  tooLong: boolean
}

/**
 * Build a Try Usakame share URL (`#code=...`, `?game=...`, `?src=...`, or `#patch=...`).
 */
export async function buildShareUrl(params: {
  baseOriginPath: string
  code: string
  externalSource: ExternalSourceResolution | null
  externalBaseCode: string | null
  locale?: ShareLocale
}): Promise<GeneratedShareUrl> {
  const { baseOriginPath, code, externalSource, externalBaseCode, locale = 'ja' } = params
  let url = ''
  let modeLabel = ''

  if (externalSource && externalBaseCode !== null) {
    const qs = `?${externalSource.queryParam}=${encodeURIComponent(externalSource.rawValue)}`
    if (externalBaseCode === code) {
      url = `${baseOriginPath}${qs}`
      modeLabel = locale === 'en' ? 'Base Game URL' : '元ゲーム URL'
    } else {
      const patch = createLinePatch(externalBaseCode, code)
      const encoded = await compressTextToBase64Url(JSON.stringify(patch))
      url = `${baseOriginPath}${qs}#patch=${encoded}`
      modeLabel =
        locale === 'en'
          ? `Diff Remix URL (${patch.h.length} hunk${patch.h.length === 1 ? '' : 's'})`
          : `差分 Remix URL（${patch.h.length} 箇所の差分）`
    }
  } else {
    const encoded = await compressTextToBase64Url(code)
    url = `${baseOriginPath}#code=${encoded}`
    modeLabel = locale === 'en' ? 'Code Share URL' : 'コード共有 URL'
  }

  return {
    url,
    modeLabel,
    tooLong: url.length > MAX_RECOMMENDED_URL_LENGTH,
  }
}

/**
 * Validate and build a `?src=...` share URL from a user-entered Gist Raw URL (or full Try URL).
 */
export function buildExternalSrcShareUrl(
  baseOriginPath: string,
  rawInput: string,
  currentOrigin: string,
  locale: ShareLocale = 'ja',
): { ok: true; url: string } | { ok: false; error: string } {
  const trimmed = rawInput.trim()
  if (!trimmed) {
    return { ok: true, url: '' }
  }

  // Allow pasting a full Try Usakame URL that already contains `?src=...` or `?game=...`
  try {
    const maybeFull = new URL(trimmed)
    if (
      (maybeFull.hostname === 'usakame.ongaeshi.me' || maybeFull.origin === currentOrigin) &&
      (maybeFull.searchParams.has('src') || maybeFull.searchParams.has('game'))
    ) {
      const resolved = resolveExternalSource(maybeFull.search, currentOrigin, locale)
      if (!resolved.ok) return resolved
      if (resolved.source) {
        const qs = `?${resolved.source.queryParam}=${encodeURIComponent(resolved.source.rawValue)}`
        return { ok: true, url: `${baseOriginPath}${qs}` }
      }
    }
    if (maybeFull.hostname === 'gist.github.com') {
      return {
        ok: false,
        error:
          locale === 'en'
            ? 'Please paste the Raw URL from the "Raw" button on your Gist page (https://gist.githubusercontent.com/...).'
            : 'Gist ページの右上「Raw」ボタンの URL（https://gist.githubusercontent.com/...）を貼り付けてください。',
      }
    }
  } catch {
    return {
      ok: false,
      error:
        locale === 'en'
          ? 'Please enter a valid https:// URL.'
          : '有効な https:// URL を入力してください。',
    }
  }

  const check = resolveExternalSource(`?src=${encodeURIComponent(trimmed)}`, currentOrigin, locale)
  if (!check.ok) {
    return check
  }
  return {
    ok: true,
    url: `${baseOriginPath}?src=${encodeURIComponent(trimmed)}`,
  }
}

export interface SnsPostOptions {
  title: string
  comment: string
  shareUrl: string
  hashtags: string
  locale?: ShareLocale
}

/**
 * Assemble a ready-to-post SNS text block with title, optional score/comment,
 * optional share URL, and normalized hashtags.
 */
export function buildSnsPostText(opts: SnsPostOptions): string {
  const lines: string[] = []
  const title = opts.title.trim()
  const comment = opts.comment.trim()
  const shareUrl = opts.shareUrl.trim()
  const rawTags = opts.hashtags.trim()
  const locale = opts.locale ?? 'ja'

  if (locale === 'en') {
    if (title) {
      lines.push(`Play "${title}" in Try Usakame!`)
    } else {
      lines.push('Play Ruby games in Try Usakame!')
    }
  } else if (title) {
    lines.push(`「${title}」を Try Usakame でプレイ！`)
  } else {
    lines.push('Try Usakame で Ruby ゲームをプレイ！')
  }

  if (comment) {
    lines.push(comment)
  }

  if (shareUrl) {
    lines.push(shareUrl)
  }

  if (rawTags) {
    const normalizedTags = rawTags
      .split(/[\s,、]+/)
      .filter(Boolean)
      .map((t) => (t.startsWith('#') ? t : `#${t}`))
      .join(' ')
    if (normalizedTags) {
      lines.push(normalizedTags)
    }
  }

  return lines.join('\n')
}

export function buildXIntentUrl(text: string): string {
  return `https://x.com/intent/tweet?text=${encodeURIComponent(text)}`
}

export function sanitizeFileStem(name: string, fallback = 'usakame'): string {
  const cleaned = name
    .trim()
    .replace(/[\\/:*?"<>|\x00-\x1f]+/g, '_')
    .replace(/\s+/g, '_')
    .replace(/^_+|_+$/g, '')
  return cleaned || fallback
}

export function formatFileTimestamp(date = new Date()): string {
  const pad = (n: number) => String(n).padStart(2, '0')
  return (
    `${date.getFullYear()}${pad(date.getMonth() + 1)}${pad(date.getDate())}_` +
    `${pad(date.getHours())}${pad(date.getMinutes())}${pad(date.getSeconds())}`
  )
}
