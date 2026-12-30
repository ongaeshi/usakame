/**
 * JavaScript/TypeScript port of Usakame's `__uk_bundle.bin` format and Ruby
 * preprocessing helpers from `src/bundle.rs`.
 *
 * Binary format:
 *   [tail_bytes (UTF-8)][mrb_bytes][tail_len: u64 LE][mrb_len: u64 LE]["USAKAME1"]
 */

const BUNDLE_MAGIC = new Uint8Array([0x55, 0x53, 0x41, 0x4b, 0x41, 0x4d, 0x45, 0x31]) // "USAKAME1"
const FOOTER_SIZE = 24

const textEncoder = new TextEncoder()
const textDecoder = new TextDecoder('utf-8')

/**
 * Split Ruby source at a standalone `__END__` line into `{ code, tail }`.
 * Mirrors `split_ruby_source_and_tail` in `src/bundle.rs`.
 */
export function splitRubySourceAndTail(fullSource: string): { code: string; tail: string } {
  let offset = 0
  const len = fullSource.length

  while (offset < len) {
    const nl = fullSource.indexOf('\n', offset)
    const lineEnd = nl === -1 ? len : nl + 1
    const rawLine = fullSource.slice(offset, lineEnd)
    const trimmed = rawLine.replace(/[\r\n]+$/, '')

    if (
      trimmed === '__END__' ||
      (trimmed.startsWith('__END__') && /^[\s#]*$/.test(trimmed.slice(7)))
    ) {
      return {
        code: fullSource.slice(0, offset),
        tail: fullSource.slice(lineEnd),
      }
    }

    offset = lineEnd
  }

  return { code: fullSource, tail: '' }
}

function isAsciiIdentStart(ch: string): boolean {
  const c = ch.charCodeAt(0)
  return (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || c === 95
}

function isAsciiIdentChar(ch: string): boolean {
  const c = ch.charCodeAt(0)
  return (c >= 48 && c <= 57) || (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || c === 95
}

/**
 * Normalize `config(width: 256, ...)` or `config width: 256, ...` to
 * `config({width: 256, ...})` so mrubyedge C-extension receives a Hash directly.
 * Mirrors `normalize_ruby_config_syntax` in `src/bundle.rs`.
 */
export function normalizeRubyConfigSyntax(code: string): string {
  let result = ''
  let cursor = 0

  while (true) {
    const pos = code.indexOf('config', cursor)
    if (pos === -1) break

    const absPos = pos
    if (absPos > 0 && isAsciiIdentChar(code[absPos - 1])) {
      result += code.slice(cursor, absPos + 1)
      cursor = absPos + 1
      continue
    }

    const afterConfig = code.slice(absPos + 6)
    const trimmedAfter = afterConfig.trimStart()

    if (!trimmedAfter.startsWith('(')) {
      const lastNl = code.lastIndexOf('\n', absPos - 1)
      const lineStart = lastNl === -1 ? 0 : lastNl + 1
      const beforeOnLine = code.slice(lineStart, absPos).trim()
      const validStmtPos = beforeOnLine.length === 0 || beforeOnLine.endsWith(';')

      const lineBreakMatch = afterConfig.search(/[\r\n]/)
      const restOfLine = lineBreakMatch === -1 ? afterConfig : afterConfig.slice(0, lineBreakMatch)
      const hasLeadingSpace = restOfLine.startsWith(' ') || restOfLine.startsWith('\t')
      const trimmedLine = restOfLine.replace(/^[ \t]+/, '')

      let startsWithKwarg = false
      if (trimmedLine.length > 0 && isAsciiIdentStart(trimmedLine[0])) {
        let idx = 1
        while (idx < trimmedLine.length && isAsciiIdentChar(trimmedLine[idx])) {
          idx++
        }
        startsWithKwarg = idx < trimmedLine.length && trimmedLine[idx] === ':'
      }

      if (validStmtPos && hasLeadingSpace && startsWithKwarg) {
        let commentPos = -1
        let inStr: string | null = null
        for (let j = 0; j < restOfLine.length; j++) {
          const ch = restOfLine[j]
          if (inStr !== null) {
            if (ch === inStr && (j === 0 || restOfLine[j - 1] !== '\\')) {
              inStr = null
            }
          } else if (ch === '"' || ch === "'") {
            inStr = ch
          } else if (ch === '#') {
            commentPos = j
            break
          }
        }
        const argsEnd = commentPos === -1 ? restOfLine.length : commentPos
        const rawArgs = restOfLine.slice(0, argsEnd)
        const trimmedArgs = rawArgs.trim()
        const leadingWsLen = rawArgs.length - rawArgs.trimStart().length
        const argsConsumed = leadingWsLen + trimmedArgs.length

        result += code.slice(cursor, absPos + 6)
        result += `({${trimmedArgs}})`
        cursor = absPos + 6 + argsConsumed
        continue
      }

      result += code.slice(cursor, absPos + 6)
      cursor = absPos + 6
      continue
    }

    const openParenIdx = absPos + 6 + (afterConfig.length - trimmedAfter.length)
    let depth = 0
    let closeParenIdx = -1
    let inString: string | null = null

    for (let i = openParenIdx; i < code.length; i++) {
      const ch = code[i]
      if (inString !== null) {
        if (ch === inString && (i === 0 || code[i - 1] !== '\\')) {
          inString = null
        }
      } else if (ch === '"' || ch === "'") {
        inString = ch
      } else if (ch === '(') {
        depth++
      } else if (ch === ')') {
        depth--
        if (depth === 0) {
          closeParenIdx = i
          break
        }
      }
    }

    if (closeParenIdx !== -1) {
      const inner = code.slice(openParenIdx + 1, closeParenIdx)
      const trimmedInner = inner.trim()
      if (
        trimmedInner.length > 0 &&
        !(trimmedInner.startsWith('{') && trimmedInner.endsWith('}'))
      ) {
        result += code.slice(cursor, openParenIdx + 1)
        result += `{${inner}})`
        cursor = closeParenIdx + 1
        continue
      }
    }

    result += code.slice(cursor, absPos + 6)
    cursor = absPos + 6
  }

  result += code.slice(cursor)
  return result
}

/**
 * Pack `tailData` (`__END__` assets) and compiled `.mrb` bytecode into
 * Usakame's `__uk_bundle.bin` binary format.
 */
export function packBundle(tailData: string, mrbBytes: Uint8Array): Uint8Array {
  const tailBytes = textEncoder.encode(tailData)
  const totalLen = tailBytes.length + mrbBytes.length + FOOTER_SIZE
  const out = new Uint8Array(totalLen)

  out.set(tailBytes, 0)
  out.set(mrbBytes, tailBytes.length)

  const footerStart = tailBytes.length + mrbBytes.length
  const dv = new DataView(out.buffer, out.byteOffset, out.byteLength)
  dv.setBigUint64(footerStart, BigInt(tailBytes.length), true)
  dv.setBigUint64(footerStart + 8, BigInt(mrbBytes.length), true)
  out.set(BUNDLE_MAGIC, footerStart + 16)

  return out
}

/**
 * Unpack a `__uk_bundle.bin` buffer back into `{ tailData, mrbBytes }`.
 */
export function unpackBundle(bytes: Uint8Array): { tailData: string; mrbBytes: Uint8Array } | null {
  if (bytes.length < FOOTER_SIZE) return null
  const footerStart = bytes.length - FOOTER_SIZE
  for (let i = 0; i < 8; i++) {
    if (bytes[footerStart + 16 + i] !== BUNDLE_MAGIC[i]) return null
  }
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
  const tailLen = Number(dv.getBigUint64(footerStart, true))
  const mrbLen = Number(dv.getBigUint64(footerStart + 8, true))
  const totalPayload = tailLen + mrbLen + FOOTER_SIZE
  if (bytes.length < totalPayload) return null

  const start = bytes.length - totalPayload
  const tailData = textDecoder.decode(bytes.subarray(start, start + tailLen))
  const mrbBytes = bytes.slice(start + tailLen, start + tailLen + mrbLen)
  return { tailData, mrbBytes }
}
