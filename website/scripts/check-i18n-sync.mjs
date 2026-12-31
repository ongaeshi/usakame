import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const websiteDir = path.resolve(__dirname, '..');
const repoRoot = path.resolve(websiteDir, '..');

/**
 * Single-Source-of-Truth (Japanese) -> English translation pairs.
 * Each English file records the SHA-256 hash of its normalized (LF) Japanese source
 * either as a YAML frontmatter key (`sourceSha256: <hash>`) for VitePress pages or
 * as a top HTML comment (`<!-- source-sha256: <hash> -->`) for plain Markdown docs.
 */
const PAIRS = [
  { ja: 'README.md', en: 'README.en.md', style: 'comment' },
  { ja: 'docs/api.md', en: 'docs/en/api.md', style: 'comment' },
  { ja: 'docs/mrubyedge_api.md', en: 'docs/en/mrubyedge_api.md', style: 'comment' },
  { ja: 'docs/autonomous_gamedev.md', en: 'docs/en/autonomous_gamedev.md', style: 'comment' },
  { ja: 'website/index.md', en: 'website/en/index.md', style: 'frontmatter' },
  { ja: 'website/guide/browser-gamedev.md', en: 'website/en/guide/browser-gamedev.md', style: 'frontmatter' },
  { ja: 'website/guide/getting-started.md', en: 'website/en/guide/getting-started.md', style: 'frontmatter' },
  { ja: 'website/guide/ai-agents.md', en: 'website/en/guide/ai-agents.md', style: 'frontmatter' },
  { ja: 'website/try/index.md', en: 'website/en/try/index.md', style: 'frontmatter' },
  { ja: 'website/prompt/index.md', en: 'website/en/prompt/index.md', style: 'frontmatter' },
  { ja: 'website/tutorial/index.md', en: 'website/en/tutorial/index.md', style: 'frontmatter' },
  { ja: 'website/tutorial/step1-loop-and-input.md', en: 'website/en/tutorial/step1-loop-and-input.md', style: 'frontmatter' },
  { ja: 'website/tutorial/step2-sprites-and-animation.md', en: 'website/en/tutorial/step2-sprites-and-animation.md', style: 'frontmatter' },
  { ja: 'website/tutorial/step3-tilemap-and-camera.md', en: 'website/en/tutorial/step3-tilemap-and-camera.md', style: 'frontmatter' },
  { ja: 'website/tutorial/step4-sound-ui-and-save.md', en: 'website/en/tutorial/step4-sound-ui-and-save.md', style: 'frontmatter' },
  { ja: 'website/tutorial/step5-export-and-publish.md', en: 'website/en/tutorial/step5-export-and-publish.md', style: 'frontmatter' },
  { ja: 'website/reference/cli.md', en: 'website/en/reference/cli.md', style: 'frontmatter' },
];

function computeNormalizedSha256(filePath) {
  const raw = fs.readFileSync(filePath, 'utf8');
  const normalized = raw.replace(/\r\n/g, '\n');
  return crypto.createHash('sha256').update(normalized, 'utf8').digest('hex');
}

function extractRecordedHash(content) {
  const normalized = content.replace(/\r\n/g, '\n');

  // 1. Check YAML frontmatter `sourceSha256: <hash>`
  if (normalized.startsWith('---\n')) {
    const endIdx = normalized.indexOf('\n---', 4);
    if (endIdx !== -1) {
      const fm = normalized.slice(4, endIdx);
      const fmMatch = fm.match(/^sourceSha256:\s*['"]?([a-f0-9]{64}|pending)['"]?\s*$/m);
      if (fmMatch) return fmMatch[1];
    }
  }

  // 2. Check HTML comment `<!-- source-sha256: <hash> -->`
  const commentMatch = normalized.match(/<!--\s*source-sha256:\s*([a-f0-9]{64}|pending)\s*-->/i);
  if (commentMatch) return commentMatch[1].toLowerCase();

  return null;
}

function updateRecordedHash(filePath, hash, preferredStyle) {
  const raw = fs.readFileSync(filePath, 'utf8');
  const eol = raw.includes('\r\n') ? '\r\n' : '\n';
  const normalized = raw.replace(/\r\n/g, '\n');
  let updated = normalized;

  if (normalized.startsWith('---\n')) {
    const endIdx = normalized.indexOf('\n---', 4);
    if (endIdx !== -1) {
      const fm = normalized.slice(4, endIdx);
      const rest = normalized.slice(endIdx);
      if (/^sourceSha256:\s*.*$/m.test(fm)) {
        const nextFm = fm.replace(/^sourceSha256:\s*.*$/m, `sourceSha256: ${hash}`);
        updated = `---\n${nextFm}${rest}`;
      } else if (preferredStyle === 'frontmatter') {
        const nextFm = `${fm}\nsourceSha256: ${hash}`;
        updated = `---\n${nextFm}${rest}`;
      } else if (/<!--\s*source-sha256:\s*[^>]+-->/i.test(normalized)) {
        updated = normalized.replace(
          /<!--\s*source-sha256:\s*[^>]+-->/i,
          `<!-- source-sha256: ${hash} -->`
        );
      } else {
        const nextFm = `${fm}\nsourceSha256: ${hash}`;
        updated = `---\n${nextFm}${rest}`;
      }
    }
  } else if (/<!--\s*source-sha256:\s*[^>]+-->/i.test(normalized)) {
    updated = normalized.replace(
      /<!--\s*source-sha256:\s*[^>]+-->/i,
      `<!-- source-sha256: ${hash} -->`
    );
  } else {
    updated = `<!-- source-sha256: ${hash} -->\n${normalized}`;
  }

  fs.writeFileSync(filePath, eol === '\r\n' ? updated.replace(/\n/g, '\r\n') : updated, 'utf8');
}

function main() {
  const args = process.argv.slice(2);
  const doUpdate = args.includes('--update') || args.includes('-u');
  const filters = args.filter((a) => !a.startsWith('-'));

  const targetPairs =
    filters.length > 0
      ? PAIRS.filter((p) => filters.some((f) => p.ja.includes(f) || p.en.includes(f)))
      : PAIRS;

  if (targetPairs.length === 0) {
    console.error(`[i18n] No matching translation pairs for filter: ${filters.join(', ')}`);
    process.exit(1);
  }

  let upToDate = 0;
  let outdated = 0;
  let missing = 0;
  let updatedCount = 0;

  for (const pair of targetPairs) {
    const jaPath = path.join(repoRoot, pair.ja);
    const enPath = path.join(repoRoot, pair.en);

    if (!fs.existsSync(jaPath)) {
      console.error(`[MISSING SOURCE] ${pair.ja}`);
      missing += 1;
      continue;
    }

    const currentHash = computeNormalizedSha256(jaPath);

    if (!fs.existsSync(enPath)) {
      console.log(`[MISSING TARGET] ${pair.en} (source: ${pair.ja})`);
      missing += 1;
      continue;
    }

    if (doUpdate) {
      updateRecordedHash(enPath, currentHash, pair.style);
      console.log(`[UPDATED]        ${pair.en} <- ${pair.ja} (${currentHash.slice(0, 12)})`);
      updatedCount += 1;
      upToDate += 1;
      continue;
    }

    const enContent = fs.readFileSync(enPath, 'utf8');
    const recordedHash = extractRecordedHash(enContent);

    if (!recordedHash) {
      console.log(`[MISSING HASH]   ${pair.en} (source: ${pair.ja} @ ${currentHash.slice(0, 12)})`);
      outdated += 1;
    } else if (recordedHash === currentHash) {
      console.log(`[UP TO DATE]     ${pair.en}`);
      upToDate += 1;
    } else {
      console.log(
        `[OUTDATED]       ${pair.en} (recorded: ${recordedHash.slice(0, 12)}, source ${pair.ja}: ${currentHash.slice(0, 12)})`
      );
      outdated += 1;
    }
  }

  console.log('');
  if (doUpdate) {
    console.log(`[i18n] Updated ${updatedCount}/${targetPairs.length} translation hash(es).`);
  } else {
    console.log(
      `[i18n] Summary: ${upToDate} UP TO DATE, ${outdated} OUTDATED/UNTRACKED, ${missing} MISSING (total: ${targetPairs.length})`
    );
  }

  if (!doUpdate && (outdated > 0 || missing > 0)) {
    console.log('[i18n] After updating English translations, run: npm run i18n:update');
    process.exit(1);
  }
}

main();
