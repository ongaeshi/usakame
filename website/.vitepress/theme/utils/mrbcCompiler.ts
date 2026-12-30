import { normalizeRubyConfigSyntax, packBundle, splitRubySourceAndTail } from './ukBundle'

export interface CompileMrbResult {
  ok: boolean
  mrbBytes?: Uint8Array
  error?: string
  compileMs: number
}

export interface CompileBundleResult {
  ok: boolean
  bundleBytes?: Uint8Array
  mrbSize?: number
  tailSize?: number
  error?: string
  compileMs: number
}

interface MrbcExports {
  memory: WebAssembly.Memory
  _initialize?: () => void
  mrbc_alloc: (size: number) => number
  mrbc_free: (ptr: number) => void
  mrbc_free_result: () => void
  mrbc_compile: (srcPtr: number, srcLen: number, filenamePtr: number) => number
  mrbc_result_ptr: () => number
  mrbc_result_len: () => number
  mrbc_error_ptr: () => number
  mrbc_error_len: () => number
}

interface MrbcInstanceState {
  exports: MrbcExports
  getStderr: () => string
  clearStderr: () => void
}

const textEncoder = new TextEncoder()
const textDecoder = new TextDecoder('utf-8')

let cachedModulePromise: Promise<WebAssembly.Module> | null = null
let activeInstance: MrbcInstanceState | null = null

async function loadMrbcModule(wasmUrl = '/try/mrbc.wasm'): Promise<WebAssembly.Module> {
  if (!cachedModulePromise) {
    cachedModulePromise = (async () => {
      const resp = await fetch(wasmUrl)
      if (!resp.ok) {
        throw new Error(`Failed to fetch ${wasmUrl} (HTTP ${resp.status})`)
      }
      const bytes = await resp.arrayBuffer()
      return WebAssembly.compile(bytes)
    })().catch((err) => {
      cachedModulePromise = null
      throw err
    })
  }
  return cachedModulePromise
}

async function createMrbcInstance(wasmUrl = '/try/mrbc.wasm'): Promise<MrbcInstanceState> {
  const mod = await loadMrbcModule(wasmUrl)
  let memory: WebAssembly.Memory
  let stderrBuf = ''

  const wasi = {
    args_sizes_get: (argcPtr: number, argvBufSizePtr: number) => {
      const dv = new DataView(memory.buffer)
      dv.setUint32(argcPtr, 0, true)
      dv.setUint32(argvBufSizePtr, 0, true)
      return 0
    },
    args_get: () => 0,
    environ_sizes_get: (cntPtr: number, bufSizePtr: number) => {
      const dv = new DataView(memory.buffer)
      dv.setUint32(cntPtr, 0, true)
      dv.setUint32(bufSizePtr, 0, true)
      return 0
    },
    environ_get: () => 0,
    fd_close: () => 0,
    fd_fdstat_get: () => 0,
    fd_prestat_get: () => 8, // EBADF
    fd_prestat_dir_name: () => 8,
    fd_seek: () => 0,
    fd_read: () => 0,
    fd_write: (fd: number, iovsPtr: number, iovsLen: number, nwrittenPtr: number) => {
      const dv = new DataView(memory.buffer)
      let total = 0
      for (let i = 0; i < iovsLen; i++) {
        const ptr = dv.getUint32(iovsPtr + i * 8, true)
        const len = dv.getUint32(iovsPtr + i * 8 + 4, true)
        const chunk = new Uint8Array(memory.buffer, ptr, len)
        if (fd === 1 || fd === 2) {
          stderrBuf += textDecoder.decode(chunk, { stream: true })
        }
        total += len
      }
      dv.setUint32(nwrittenPtr, total, true)
      return 0
    },
    clock_time_get: () => 0,
    random_get: (buf: number, len: number) => {
      new Uint8Array(memory.buffer, buf, len).fill(0)
      return 0
    },
    proc_exit: (code: number) => {
      throw new Error(`Compiler exited with status ${code}`)
    },
  }

  const instance = await WebAssembly.instantiate(mod, {
    wasi_snapshot_preview1: wasi,
  })
  const exports = instance.exports as unknown as MrbcExports
  memory = exports.memory
  if (typeof exports._initialize === 'function') {
    exports._initialize()
  }

  return {
    exports,
    getStderr: () => stderrBuf.trim(),
    clearStderr: () => {
      stderrBuf = ''
    },
  }
}

async function getMrbcInstance(wasmUrl = '/try/mrbc.wasm'): Promise<MrbcInstanceState> {
  if (!activeInstance) {
    activeInstance = await createMrbcInstance(wasmUrl)
  }
  return activeInstance
}

/** Preload mrbc.wasm in the background for instant compilation. */
export async function warmupMrbcCompiler(wasmUrl = '/try/mrbc.wasm'): Promise<void> {
  await getMrbcInstance(wasmUrl)
}

/**
 * Compile pure Ruby source (without `__END__` tail) into `.mrb` bytecode.
 */
export async function compileRubyToMrb(
  rubyCode: string,
  filename = 'game.rb',
  wasmUrl = '/try/mrbc.wasm',
): Promise<CompileMrbResult> {
  const t0 = performance.now()
  const inst = await getMrbcInstance(wasmUrl)
  const { exports } = inst
  inst.clearStderr()

  const srcBytes = textEncoder.encode(rubyCode)
  const fnBytes = textEncoder.encode(`${filename}\0`)

  const srcPtr = exports.mrbc_alloc(srcBytes.length || 1)
  const fnPtr = exports.mrbc_alloc(fnBytes.length)

  if (!srcPtr || !fnPtr) {
    if (srcPtr) exports.mrbc_free(srcPtr)
    if (fnPtr) exports.mrbc_free(fnPtr)
    return {
      ok: false,
      error: 'Out of memory in mrbc.wasm',
      compileMs: performance.now() - t0,
    }
  }

  new Uint8Array(exports.memory.buffer, srcPtr, srcBytes.length).set(srcBytes)
  new Uint8Array(exports.memory.buffer, fnPtr, fnBytes.length).set(fnBytes)

  try {
    const rc = exports.mrbc_compile(srcPtr, srcBytes.length, fnPtr)
    exports.mrbc_free(srcPtr)
    exports.mrbc_free(fnPtr)

    if (rc === 0) {
      const resPtr = exports.mrbc_result_ptr()
      const resLen = exports.mrbc_result_len()
      const mrbBytes = new Uint8Array(exports.memory.buffer, resPtr, resLen).slice()
      exports.mrbc_free_result()
      return {
        ok: true,
        mrbBytes,
        compileMs: performance.now() - t0,
      }
    }

    const errPtr = exports.mrbc_error_ptr()
    const errLen = exports.mrbc_error_len()
    const errMsg = textDecoder.decode(new Uint8Array(exports.memory.buffer, errPtr, errLen))
    exports.mrbc_free_result()
    const stderr = inst.getStderr()
    return {
      ok: false,
      error: errMsg || stderr || 'Compile error',
      compileMs: performance.now() - t0,
    }
  } catch (trapErr) {
    // Codegen error triggered longjmp -> WASM trap. Capture stderr and reset instance.
    const stderr = inst.getStderr()
    activeInstance = null
    return {
      ok: false,
      error: stderr || (trapErr instanceof Error ? trapErr.message : String(trapErr)),
      compileMs: performance.now() - t0,
    }
  }
}

/**
 * Compile a full Usakame `.rb` script (including optional `__END__` assets)
 * directly into a `__uk_bundle.bin` Uint8Array.
 */
export async function compileRubyToBundle(
  fullSource: string,
  filename = 'game.rb',
  wasmUrl = '/try/mrbc.wasm',
): Promise<CompileBundleResult> {
  const { code, tail } = splitRubySourceAndTail(fullSource)
  const normalizedCode = normalizeRubyConfigSyntax(code)
  const compiled = await compileRubyToMrb(normalizedCode, filename, wasmUrl)

  if (!compiled.ok || !compiled.mrbBytes) {
    return {
      ok: false,
      error: compiled.error ?? 'Unknown compile error',
      compileMs: compiled.compileMs,
    }
  }

  const bundleBytes = packBundle(tail, compiled.mrbBytes)
  return {
    ok: true,
    bundleBytes,
    mrbSize: compiled.mrbBytes.length,
    tailSize: textEncoder.encode(tail).length,
    compileMs: compiled.compileMs,
  }
}
