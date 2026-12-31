<script setup lang="ts">
import { computed, ref } from 'vue'
import { useData } from 'vitepress'

const { lang } = useData()
const isEn = computed(() => lang.value.startsWith('en'))

const started = ref(false)
const frameKey = ref(0)

function startDemo() {
  started.value = true
}

function reloadDemo() {
  frameKey.value += 1
}

function stopDemo() {
  started.value = false
}
</script>

<template>
  <div class="uk-player-card">
    <div class="uk-player-bar">
      <span class="uk-player-title">Star Catch (WASM Live Demo)</span>
      <div v-if="started" class="uk-player-controls">
        <button type="button" class="uk-mini-btn" @click="reloadDemo">
          {{ isEn ? 'Reset' : 'リセット' }}
        </button>
        <button type="button" class="uk-mini-btn" @click="stopDemo">
          {{ isEn ? 'Stop' : '停止' }}
        </button>
      </div>
    </div>

    <div class="uk-player-stage">
      <template v-if="!started">
        <img
          src="/images/lp_demo.png"
          :alt="isEn ? 'Star Catch game preview screenshot' : 'Star Catch のゲーム画面プレビュー'"
          class="uk-preview-img"
        />
        <div class="uk-overlay">
          <button type="button" class="uk-play-btn" @click="startDemo">
            {{ isEn ? '▶ Click / Tap to Play' : '▶ クリック／タップしてプレイ開始' }}
          </button>
          <p class="uk-overlay-hint">
            {{
              isEn
                ? 'Move with ← → keys (or virtual pad on mobile). Audio stays muted until you start.'
                : '← → キー（スマホは仮想パッド）で移動。開始するまで音声は鳴りません。'
            }}
          </p>
        </div>
      </template>

      <iframe
        v-else
        :key="frameKey"
        src="/demo/index.html"
        title="Usakame Star Catch Live WASM Demo"
        class="uk-iframe"
        allow="autoplay; gamepad"
      />
    </div>

    <div class="uk-player-foot">
      <template v-if="isEn">
        Runs the static WASM player exported directly from the single <code>.rb</code> file on the left using <code>uk export web</code>.
      </template>
      <template v-else>
        <code>uk export web</code> で左の <code>.rb</code> 1ファイルから生成した静的 WASM プレイヤーがそのまま動作します。
      </template>
    </div>
  </div>
</template>

<style scoped>
.uk-player-card {
  border: 1px solid var(--vp-c-border);
  border-radius: 12px;
  overflow: hidden;
  background: var(--vp-c-bg-soft);
}

.uk-player-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 14px;
  background: var(--vp-c-bg-alt);
  border-bottom: 1px solid var(--vp-c-border);
  font-size: 0.85rem;
  font-weight: 600;
}

.uk-player-controls {
  display: flex;
  gap: 8px;
}

.uk-mini-btn {
  padding: 3px 10px;
  border-radius: 6px;
  border: 1px solid var(--vp-c-border);
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 0.78rem;
  cursor: pointer;
}

.uk-mini-btn:hover {
  border-color: var(--vp-c-brand-1);
}

.uk-player-stage {
  position: relative;
  width: 100%;
  aspect-ratio: 4 / 3;
  background: #0b0e14;
  overflow: hidden;
}

.uk-preview-img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  image-rendering: pixelated;
  display: block;
  filter: brightness(0.75);
}

.uk-overlay {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 12px;
  padding: 16px;
  background: rgba(13, 17, 23, 0.45);
  text-align: center;
}

.uk-play-btn {
  padding: 12px 22px;
  border: 2px solid #29adff;
  border-radius: 10px;
  background: rgba(29, 43, 83, 0.92);
  color: #fff1e8;
  font-size: 0.95rem;
  font-weight: 700;
  cursor: pointer;
  box-shadow: 0 6px 20px rgba(0, 0, 0, 0.45);
  transition: transform 0.12s ease, background 0.15s ease;
}

.uk-play-btn:hover {
  background: #29adff;
  color: #0d1117;
  transform: translateY(-1px);
}

.uk-overlay-hint {
  margin: 0;
  font-size: 0.78rem;
  color: #e6edf3;
  text-shadow: 0 1px 3px rgba(0, 0, 0, 0.8);
}

.uk-iframe {
  width: 100%;
  height: 100%;
  border: 0;
  display: block;
  background: #000;
}

.uk-player-foot {
  padding: 10px 14px;
  font-size: 0.8rem;
  color: var(--vp-c-text-2);
  border-top: 1px solid var(--vp-c-border);
  line-height: 1.5;
}
</style>
