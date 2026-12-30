import { defineConfig } from 'vitepress'

const SITE_URL = 'https://usakame.ongaeshi.me'
const SITE_TITLE = 'Usakame (uk)'
const SITE_DESCRIPTION =
  'Ruby 1ファイルにロジック・ドット絵・タイルマップ・チップチューンを完結できる Rust + mrubyedge 製レトロゲームエンジン'

export default defineConfig({
  title: SITE_TITLE,
  description: SITE_DESCRIPTION,
  lang: 'ja-JP',
  cleanUrls: true,
  lastUpdated: true,
  appearance: 'dark',

  head: [
    ['link', { rel: 'icon', type: 'image/svg+xml', href: '/favicon.svg' }],
    ['meta', { name: 'theme-color', content: '#1d2b53' }],
    ['meta', { property: 'og:type', content: 'website' }],
    ['meta', { property: 'og:site_name', content: SITE_TITLE }],
    ['meta', { property: 'og:title', content: 'Usakame (uk) — Ruby 1ファイルで完結するレトロゲームエンジン' }],
    ['meta', { property: 'og:description', content: SITE_DESCRIPTION }],
    ['meta', { property: 'og:url', content: `${SITE_URL}/` }],
    ['meta', { property: 'og:image', content: `${SITE_URL}/og-image.png` }],
    ['meta', { name: 'twitter:card', content: 'summary_large_image' }],
    ['meta', { name: 'twitter:title', content: 'Usakame (uk) — Ruby 1ファイルで完結するレトロゲームエンジン' }],
    ['meta', { name: 'twitter:description', content: SITE_DESCRIPTION }],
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
      },
    },
  },

  themeConfig: {
    logo: '/favicon.svg',
    siteTitle: 'Usakame',
    search: {
      provider: 'local',
      options: {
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
    },
    socialLinks: [
      { icon: 'github', link: 'https://github.com/ongaeshi/usakame' },
    ],
    footer: {
      message: 'MIT License — 制作したゲームの著作権は作者に帰属し、商用利用・配布ともに自由です。',
      copyright: 'Copyright © 2026 ongaeshi (Usakame Project)',
    },
  },
})
