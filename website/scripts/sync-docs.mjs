import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const websiteDir = path.resolve(__dirname, '..');
const repoRoot = path.resolve(websiteDir, '..');
const jaOutDir = path.join(websiteDir, 'reference');
const enOutDir = path.join(websiteDir, 'en', 'reference');

const GITHUB_BLOB_BASE = 'https://github.com/ongaeshi/usakame/blob/main';

const SOURCES = [
  // Japanese (root) reference pages
  {
    locale: 'ja',
    src: path.join(repoRoot, 'docs', 'api.md'),
    dest: path.join(jaOutDir, 'api.md'),
    title: 'エンジン API 仕様書',
    description: 'Usakame エンジンの描画・入力・タイルマップ・背景・サウンド・セーブ・Web エクスポート API リファレンス',
    sourceRel: 'docs/api.md',
  },
  {
    locale: 'ja',
    src: path.join(repoRoot, 'docs', 'mrubyedge_api.md'),
    dest: path.join(jaOutDir, 'mrubyedge-api.md'),
    title: 'mrubyedge Ruby 対応表',
    description: 'Usakame で利用できる mrubyedge v2.2.0 組み込みクラス・メソッド一覧と CRuby との違い',
    sourceRel: 'docs/mrubyedge_api.md',
  },
  {
    locale: 'ja',
    src: path.join(repoRoot, 'docs', 'autonomous_gamedev.md'),
    dest: path.join(jaOutDir, 'autonomous-gamedev.md'),
    title: 'エージェント自律ゲーム開発ガイド',
    description: 'ヘッドレス多シード検証・不変条件フック・自動フレーム撮影を使った自律反復開発ガイド',
    sourceRel: 'docs/autonomous_gamedev.md',
  },
  {
    locale: 'ja',
    src: path.join(repoRoot, 'THIRD_PARTY_LICENSES.md'),
    dest: path.join(jaOutDir, 'licenses.md'),
    title: 'ライセンスと権利表記',
    description: 'Usakame エンジン本体、制作ゲームの権利、同梱アセット・サードパーティライブラリのライセンス一覧',
    sourceRel: 'THIRD_PARTY_LICENSES.md',
  },
  // English (/en/) reference pages
  {
    locale: 'en',
    src: path.join(repoRoot, 'docs', 'en', 'api.md'),
    dest: path.join(enOutDir, 'api.md'),
    title: 'Engine API Specification',
    description: 'Complete API reference for Usakame graphics, input, tilemaps, backgrounds, sound, saves, and web export',
    sourceRel: 'docs/en/api.md',
  },
  {
    locale: 'en',
    src: path.join(repoRoot, 'docs', 'en', 'mrubyedge_api.md'),
    dest: path.join(enOutDir, 'mrubyedge-api.md'),
    title: 'mrubyedge Ruby Compatibility',
    description: 'Complete list of mrubyedge v2.2.0 built-in Ruby classes, methods, and differences from CRuby in Usakame',
    sourceRel: 'docs/en/mrubyedge_api.md',
  },
  {
    locale: 'en',
    src: path.join(repoRoot, 'docs', 'en', 'autonomous_gamedev.md'),
    dest: path.join(enOutDir, 'autonomous-gamedev.md'),
    title: 'Autonomous Game Development Guide',
    description: 'Guide to autonomous AI iteration using headless multi-seed stats, invariant hooks, and contact-sheet captures',
    sourceRel: 'docs/en/autonomous_gamedev.md',
  },
  {
    locale: 'en',
    src: path.join(repoRoot, 'THIRD_PARTY_LICENSES.md'),
    dest: path.join(enOutDir, 'licenses.md'),
    title: 'Licenses & Attributions',
    description: 'Usakame engine license, creator ownership rights, bundled assets, and third-party library attributions',
    sourceRel: 'THIRD_PARTY_LICENSES.md',
  },
];

function stripSourceHashComment(content) {
  return content.replace(/^\s*<!--\s*source-sha256:\s*[a-f0-9A-F-]+\s*-->\s*\n/, '');
}

function rewriteLinks(content, sourceRel, locale) {
  const refPrefix = locale === 'en' ? '/en/reference' : '/reference';
  let out = stripSourceHashComment(content.replace(/\r\n/g, '\n'));

  // Rewrite markdown links [label](target)
  out = out.replace(/\[([^\]]+)\]\(([^)]+)\)/g, (match, label, rawTarget) => {
    const target = rawTarget.trim();
    if (
      target.startsWith('http://') ||
      target.startsWith('https://') ||
      target.startsWith('#') ||
      target.startsWith('mailto:') ||
      target.startsWith('/')
    ) {
      return match;
    }

    // Internal docs cross-references
    if (target === 'api.md' || target === 'docs/api.md' || target === 'docs/en/api.md') {
      return `[${label}](${refPrefix}/api)`;
    }
    if (
      target === 'mrubyedge_api.md' ||
      target === 'docs/mrubyedge_api.md' ||
      target === 'docs/en/mrubyedge_api.md'
    ) {
      return `[${label}](${refPrefix}/mrubyedge-api)`;
    }
    if (
      target === 'autonomous_gamedev.md' ||
      target === 'docs/autonomous_gamedev.md' ||
      target === 'docs/en/autonomous_gamedev.md'
    ) {
      return `[${label}](${refPrefix}/autonomous-gamedev)`;
    }
    if (target === 'THIRD_PARTY_LICENSES.md' || target === '../THIRD_PARTY_LICENSES.md') {
      return `[${label}](${refPrefix}/licenses)`;
    }

    // Resolve repository-relative paths to GitHub blob URLs
    const srcDirRel = path.posix.dirname(sourceRel.replace(/\\/g, '/'));
    const resolved = path.posix.normalize(
      srcDirRel === '.' ? target : path.posix.join(srcDirRel, target)
    );
    return `[${label}](${GITHUB_BLOB_BASE}/${resolved})`;
  });

  // Escape raw HTML-like tags outside fenced code blocks if needed (e.g. `<id_or_symbol>` in headings/prose)
  // Only transform lines outside ``` fences and outside inline `...` code spans
  const lines = out.split('\n');
  let inFence = false;
  const processed = lines.map((line) => {
    if (line.trim().startsWith('```')) {
      inFence = !inFence;
      return line;
    }
    if (inFence) return line;

    // Preserve inline code spans while escaping non-HTML angle brackets like <name> or <1文字>
    const parts = line.split(/(`[^`]*`)/g);
    return parts
      .map((part, idx) => {
        if (idx % 2 === 1) return part; // inline code
        // Allow <br>, <link ...>, <script ...>, <a ...>, </a>
        return part.replace(/<(?!\/?(?:br|a|img|code|pre|kbd|sup|sub|span|div|details|summary)\b)([^>\n]+)>/g, '&lt;$1&gt;');
      })
      .join('');
  });

  return processed.join('\n');
}

function main() {
  fs.mkdirSync(jaOutDir, { recursive: true });
  fs.mkdirSync(enOutDir, { recursive: true });

  for (const item of SOURCES) {
    if (!fs.existsSync(item.src)) {
      throw new Error(`Source file not found: ${item.src}`);
    }
    const raw = fs.readFileSync(item.src, 'utf8');
    const body = rewriteLinks(raw, item.sourceRel, item.locale);
    const notice =
      item.locale === 'en'
        ? `> [!NOTE]\n> This page is automatically synced at build time from [\`${item.sourceRel}\`](${GITHUB_BLOB_BASE}/${item.sourceRel}) in the repository.\n`
        : `> [!NOTE]\n> このページはリポジトリの原本 [\`${item.sourceRel}\`](${GITHUB_BLOB_BASE}/${item.sourceRel}) からビルド時に自動同期されています。\n`;

    const frontmatter = [
      '---',
      `title: ${JSON.stringify(item.title)}`,
      `description: ${JSON.stringify(item.description)}`,
      'editLink: false',
      '---',
      '',
    ].join('\n');

    // Insert sync notice right after the first H1 heading if present
    const finalContent = body.replace(/^(# .+\n)/, `$1\n${notice}\n`);
    fs.writeFileSync(item.dest, frontmatter + finalContent, 'utf8');
    const destRel = path.relative(repoRoot, item.dest).replace(/\\/g, '/');
    console.log(`[sync-docs] ${item.sourceRel} -> ${destRel}`);
  }
}

main();
