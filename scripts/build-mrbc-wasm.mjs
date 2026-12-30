#!/usr/bin/env node
/**
 * Build standalone `mrbc.wasm` from `vendor/mruby-compiler2-sys` C sources.
 *
 * Supported toolchains (auto-detected, or override via MRBC_WASM_CC):
 *   1. `zig`  -> `zig cc -target wasm32-wasi ...` (works identically on Windows/Linux/macOS)
 *   2. `clang` + WASI_SYSROOT -> `clang --target=wasm32-wasi --sysroot=...`
 *   3. `emcc` -> `emcc ... -s STANDALONE_WASM=1`
 *
 * Usage:
 *   node scripts/build-mrbc-wasm.mjs [output_path]
 * Default output:
 *   website/public/try/mrbc.wasm
 */

import fs from 'node:fs'
import path from 'node:path'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const __filename = fileURLToPath(import.meta.url)
const __dirname = path.dirname(__filename)
const repoRoot = path.resolve(__dirname, '..')

const outPath = process.argv[2]
  ? path.resolve(process.cwd(), process.argv[2])
  : path.join(repoRoot, 'website', 'public', 'try', 'mrbc.wasm')

const vendorBase = path.join(repoRoot, 'vendor', 'mruby-compiler2-sys', 'vendor')
const mrcSrcDir = path.join(vendorBase, 'mruby-compiler2', 'src')
const prismSrcDir = path.join(vendorBase, 'mruby-compiler2', 'lib', 'prism', 'src')
const wrapperSrc = path.join(repoRoot, 'scripts', 'mrbc_wasm', 'mrbc_wasm.c')

function collectCFiles(dir) {
  const out = []
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) {
      out.push(...collectCFiles(full))
    } else if (entry.isFile() && entry.name.endsWith('.c')) {
      out.push(full)
    }
  }
  return out.sort()
}

function commandWorks(cmd, args) {
  const res = spawnSync(cmd, args, { stdio: 'pipe' })
  return !res.error && res.status === 0
}

function detectToolchain() {
  const forced = process.env.MRBC_WASM_CC
  if (forced) {
    return forced
  }
  if (commandWorks('zig', ['version'])) {
    return 'zig'
  }
  if (process.env.WASI_SYSROOT && commandWorks('clang', ['--version'])) {
    return 'wasi-clang'
  }
  if (commandWorks('emcc', ['--version'])) {
    return 'emcc'
  }
  return null
}

const cFiles = [
  ...collectCFiles(mrcSrcDir),
  ...collectCFiles(prismSrcDir),
  wrapperSrc,
]

const includeDirs = [
  path.join(repoRoot, 'scripts', 'mrbc_wasm', 'include'),
  path.join(vendorBase, 'include'),
  path.join(vendorBase, 'mruby-compiler2', 'include'),
  path.join(vendorBase, 'mruby-compiler2', 'lib', 'prism', 'include'),
]

const defines = [
  '-DMRB_NO_PRESYM',
  '-DMRB_INT64=1',
  '-DPRISM_XALLOCATOR',
  '-DPRISM_BUILD_MINIMAL',
  '-DPICORB_VM_MRUBYC',
  '-DMRBC_ALLOC_LIBC',
]

const exportedFns = [
  'mrbc_alloc',
  'mrbc_free',
  'mrbc_free_result',
  'mrbc_compile',
  'mrbc_result_ptr',
  'mrbc_result_len',
  'mrbc_error_ptr',
  'mrbc_error_len',
]

const toolchain = detectToolchain()
if (!toolchain) {
  console.error(
    'Error: No WASM C compiler found. Install `zig` (recommended), `wasi-sdk` (clang + WASI_SYSROOT), or `emcc`.'
  )
  process.exit(1)
}

fs.mkdirSync(path.dirname(outPath), { recursive: true })

const commonFlags = [
  '-Oz',
  '-s',
  '-w',
  ...defines,
  ...includeDirs.map((d) => `-I${d}`),
]

let cmd = ''
let args = []

if (toolchain === 'zig') {
  cmd = 'zig'
  args = [
    'cc',
    '-target',
    'wasm32-wasi',
    '-mexec-model=reactor',
    ...commonFlags,
    ...cFiles,
    '-o',
    outPath,
  ]
} else if (toolchain === 'wasi-clang') {
  cmd = 'clang'
  args = [
    '--target=wasm32-wasi',
    `--sysroot=${process.env.WASI_SYSROOT}`,
    '-mexec-model=reactor',
    ...commonFlags,
    ...cFiles,
    ...exportedFns.map((fn) => `-Wl,--export=${fn}`),
    '-o',
    outPath,
  ]
} else if (toolchain === 'emcc') {
  cmd = 'emcc'
  args = [
    ...commonFlags,
    ...cFiles,
    '-s',
    'STANDALONE_WASM=1',
    '--no-entry',
    '-s',
    `EXPORTED_FUNCTIONS=${JSON.stringify(exportedFns.map((f) => `_${f}`))}`,
    '-o',
    outPath,
  ]
} else {
  console.error(`Unsupported MRBC_WASM_CC toolchain: ${toolchain}`)
  process.exit(1)
}

console.log(`[build-mrbc-wasm] Toolchain: ${toolchain}`)
console.log(`[build-mrbc-wasm] Compiling ${cFiles.length} C files -> ${path.relative(repoRoot, outPath)}`)

const res = spawnSync(cmd, args, { stdio: 'inherit', cwd: repoRoot })
if (res.error) {
  console.error(`[build-mrbc-wasm] Failed to run ${cmd}:`, res.error.message)
  process.exit(1)
}
if (res.status !== 0) {
  process.exit(res.status ?? 1)
}

const stat = fs.statSync(outPath)
console.log(`[build-mrbc-wasm] Done! ${(stat.size / 1024).toFixed(1)} KB`)
