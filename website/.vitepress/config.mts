import { defineConfig } from 'vitepress'

const SITE_URL = 'https://usakame.ongaeshi.me'
const SITE_TITLE = 'Usakame (uk)'
const SITE_DESCRIPTION_JA =
  'Ruby 1ファイルにロジック・スプライト・タイルマップ・サウンドを完結できる Rust + mrubyedge 製ゲームエンジン'
const SITE_DESCRIPTION_EN =
  'A Rust + mrubyedge game engine where logic, sprites, tilemaps, and sound live in a single Ruby file'

export default defineConfig({
  title: SITE_TITLE,
  description: SITE_DESCRIPTION_JA,
  lang: 'ja-JP',
  cleanUrls: true,
  lastUpdated: true,
  appearance: 'dark',

  head: [
    ['link', { rel: 'icon', type: 'image/svg+xml', href: '/favicon.svg' }],
    ['meta', { name: 'theme-color', content: '#1d2b53' }],
    ['meta', { property: 'og:type', content: 'website' }],
    ['meta', { property: 'og:site_name', content: SITE_TITLE }],
    ['meta', { property: 'og:title', content: 'Usakame (uk) — Ruby 1ファイルで完結するゲームエンジン' }],
    ['meta', { property: 'og:description', content: SITE_DESCRIPTION_JA }],
    ['meta', { property: 'og:url', content: `${SITE_URL}/` }],
    ['meta', { property: 'og:image', content: `${SITE_URL}/og-image.png` }],
    ['meta', { name: 'twitter:card', content: 'summary_large_image' }],
    ['meta', { name: 'twitter:title', content: 'Usakame (uk) — Ruby 1ファイルで完結するゲームエンジン' }],
    ['meta', { name: 'twitter:description', content: SITE_DESCRIPTION_JA }],
    ['meta', { name: 'twitter:image', content: `${SITE_URL}/og-image.png` }],
  ],

  locales: {
    root: {
      label: '日本語',
      lang: 'ja-JP',
      themeConfig: {
        nav: [
          {
            text: 'はじめる',
            items: [
              { text: 'ブラウザだけでゲームを作る（インストール不要）', link: '/guide/browser-gamedev' },
              { text: 'インストール & クイックスタート', link: '/guide/getting-started' },
              { text: 'AI エージェント開発ガイド', link: '/guide/ai-agents' },
            ],
          },
          { text: 'Try Usakame', link: '/try/' },
          { text: 'チュートリアル', link: '/tutorial/' },
          { text: 'AIエージェント開発', link: '/guide/ai-agents' },
          { text: 'プロンプト作成', link: '/prompt/' },
          {
            text: 'リファレンス',
            items: [
              { text: 'CLI コマンド早見表', link: '/reference/cli' },
              { text: 'エンジン API 仕様書', link: '/reference/api' },
              { text: 'mrubyedge Ruby 対応表', link: '/reference/mrubyedge-api' },
              { text: '自律ゲーム開発ガイド', link: '/reference/autonomous-gamedev' },
              { text: 'ライセンスと権利表記', link: '/reference/licenses' },
            ],
          },
          { text: 'ゲームを遊ぶ', link: 'https://usakame-games.ongaeshi.me/' },
        ],

        sidebar: {
          '/guide/': [
            {
              text: 'ガイド',
              items: [
                { text: 'ブラウザだけでゲームを作る', link: '/guide/browser-gamedev' },
                { text: 'インストール & クイックスタート', link: '/guide/getting-started' },
                { text: 'AI エージェント開発ガイド', link: '/guide/ai-agents' },
              ],
            },
            {
              text: '次のステップ',
              items: [
                { text: 'AI ゲーム制作プロンプトメーカー', link: '/prompt/' },
                { text: '手で書いて学ぶ実践チュートリアル', link: '/tutorial/' },
                { text: 'CLI コマンド早見表', link: '/reference/cli' },
              ],
            },
          ],
          '/tutorial/': [
            {
              text: '実践チュートリアル（全5ステップ）',
              items: [
                { text: 'はじめに（完成イメージと進め方）', link: '/tutorial/' },
                { text: 'Step 1: 最小のゲームループと入力', link: '/tutorial/step1-loop-and-input' },
                { text: 'Step 2: ドット絵とアニメーションを描く', link: '/tutorial/step2-sprites-and-animation' },
                { text: 'Step 3: タイルマップと視差背景', link: '/tutorial/step3-tilemap-and-camera' },
                { text: 'Step 4: 音・BGM・UI・ハイスコア保存', link: '/tutorial/step4-sound-ui-and-save' },
                { text: 'Step 5: Web とデスクトップへ配布する', link: '/tutorial/step5-export-and-publish' },
              ],
            },
          ],
          '/reference/': [
            {
              text: 'リファレンス',
              items: [
                { text: 'CLI コマンド早見表', link: '/reference/cli' },
                { text: 'エンジン API 仕様書', link: '/reference/api' },
                { text: 'mrubyedge Ruby 対応表', link: '/reference/mrubyedge-api' },
                { text: '自律ゲーム開発ガイド', link: '/reference/autonomous-gamedev' },
                { text: 'ライセンスと権利表記', link: '/reference/licenses' },
              ],
            },
          ],
        },

        outline: {
          label: '目次',
          level: [2, 3],
        },
        docFooter: {
          prev: '前のページ',
          next: '次のページ',
        },
        lastUpdated: {
          text: '最終更新',
        },
        returnToTopLabel: '先頭へ戻る',
        sidebarMenuLabel: 'メニュー',
        darkModeSwitchLabel: '外観',
        footer: {
          message: 'MIT License — 制作したゲームの著作権は作者に帰属し、商用利用・配布ともに自由です。',
          copyright: 'Copyright © 2026 ongaeshi (Usakame Project)',
        },
      },
    },

    en: {
      label: 'English',
      lang: 'en-US',
      link: '/en/',
      title: SITE_TITLE,
      description: SITE_DESCRIPTION_EN,
      head: [
        ['meta', { property: 'og:title', content: 'Usakame (uk) — Single-File Ruby Game Engine' }],
        ['meta', { property: 'og:description', content: SITE_DESCRIPTION_EN }],
        ['meta', { property: 'og:url', content: `${SITE_URL}/en/` }],
        ['meta', { name: 'twitter:title', content: 'Usakame (uk) — Single-File Ruby Game Engine' }],
        ['meta', { name: 'twitter:description', content: SITE_DESCRIPTION_EN }],
      ],
      themeConfig: {
        nav: [
          {
            text: 'Get Started',
            items: [
              { text: 'Make Games in Your Browser (No Install)', link: '/en/guide/browser-gamedev' },
              { text: 'Install & Quick Start', link: '/en/guide/getting-started' },
              { text: 'AI Agent Development Guide', link: '/en/guide/ai-agents' },
            ],
          },
          { text: 'Try Usakame', link: '/en/try/' },
          { text: 'Tutorial', link: '/en/tutorial/' },
          { text: 'AI Agents', link: '/en/guide/ai-agents' },
          { text: 'Prompt Maker', link: '/en/prompt/' },
          {
            text: 'Reference',
            items: [
              { text: 'CLI Command Cheat Sheet', link: '/en/reference/cli' },
              { text: 'Engine API Specification', link: '/en/reference/api' },
              { text: 'mrubyedge Ruby Compatibility', link: '/en/reference/mrubyedge-api' },
              { text: 'Autonomous Game Dev Guide', link: '/en/reference/autonomous-gamedev' },
              { text: 'Licenses & Attributions', link: '/en/reference/licenses' },
            ],
          },
          { text: 'Play Games', link: 'https://usakame-games.ongaeshi.me/' },
        ],

        sidebar: {
          '/en/guide/': [
            {
              text: 'Guides',
              items: [
                { text: 'Make Games in Your Browser', link: '/en/guide/browser-gamedev' },
                { text: 'Install & Quick Start', link: '/en/guide/getting-started' },
                { text: 'AI Agent Development Guide', link: '/en/guide/ai-agents' },
              ],
            },
            {
              text: 'Next Steps',
              items: [
                { text: 'AI Game Prompt Maker', link: '/en/prompt/' },
                { text: 'Hands-On Tutorial', link: '/en/tutorial/' },
                { text: 'CLI Command Cheat Sheet', link: '/en/reference/cli' },
              ],
            },
          ],
          '/en/tutorial/': [
            {
              text: 'Hands-On Tutorial (5 Steps)',
              items: [
                { text: 'Introduction & Overview', link: '/en/tutorial/' },
                { text: 'Step 1: Minimal Game Loop & Input', link: '/en/tutorial/step1-loop-and-input' },
                { text: 'Step 2: Pixel Art & Animation', link: '/en/tutorial/step2-sprites-and-animation' },
                { text: 'Step 3: Tilemaps & Parallax Backgrounds', link: '/en/tutorial/step3-tilemap-and-camera' },
                { text: 'Step 4: Sound, BGM, UI & Save Data', link: '/en/tutorial/step4-sound-ui-and-save' },
                { text: 'Step 5: Export to Web & Desktop', link: '/en/tutorial/step5-export-and-publish' },
              ],
            },
          ],
          '/en/reference/': [
            {
              text: 'Reference',
              items: [
                { text: 'CLI Command Cheat Sheet', link: '/en/reference/cli' },
                { text: 'Engine API Specification', link: '/en/reference/api' },
                { text: 'mrubyedge Ruby Compatibility', link: '/en/reference/mrubyedge-api' },
                { text: 'Autonomous Game Dev Guide', link: '/en/reference/autonomous-gamedev' },
                { text: 'Licenses & Attributions', link: '/en/reference/licenses' },
              ],
            },
          ],
        },

        outline: {
          label: 'On this page',
          level: [2, 3],
        },
        docFooter: {
          prev: 'Previous page',
          next: 'Next page',
        },
        lastUpdated: {
          text: 'Last updated',
        },
        returnToTopLabel: 'Return to top',
        sidebarMenuLabel: 'Menu',
        darkModeSwitchLabel: 'Appearance',
        footer: {
          message: 'MIT License — You retain 100% copyright over your games; commercial use and distribution are completely free.',
          copyright: 'Copyright © 2026 ongaeshi (Usakame Project)',
        },
      },
    },
  },

  themeConfig: {
    logo: '/favicon.svg',
    siteTitle: 'Usakame',
    search: {
      provider: 'local',
      options: {
        locales: {
          root: {
            translations: {
              button: {
                buttonText: 'ドキュメントを検索',
                buttonAriaLabel: 'ドキュメントを検索',
              },
              modal: {
                noResultsText: '該当する結果が見つかりませんでした',
                resetButtonTitle: '検索条件をクリア',
                footer: {
                  selectText: '選択',
                  navigateText: '移動',
                  closeText: '閉じる',
                },
              },
            },
          },
          en: {
            translations: {
              button: {
                buttonText: 'Search docs',
                buttonAriaLabel: 'Search documentation',
              },
              modal: {
                noResultsText: 'No matching results found',
                resetButtonTitle: 'Clear search query',
                footer: {
                  selectText: 'to select',
                  navigateText: 'to navigate',
                  closeText: 'to close',
                },
              },
            },
          },
        },
      },
    },
    socialLinks: [
      { icon: 'github', link: 'https://github.com/ongaeshi/usakame' },
    ],
  },
})
