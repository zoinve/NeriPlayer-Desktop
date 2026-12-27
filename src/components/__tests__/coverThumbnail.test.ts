import { h } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { expect, it } from 'vitest'
import BilibiliCoverImage from '../BilibiliCoverImage.vue'

it('requests small NetEase art only for opted-in displays, even for a preset large cover', async () => {
  const src = '//p1.music.126.net/song.jpg?param=1200y1200&v=1'
  for (const neteaseSize of [96, 128, 160] as const) {
    const html = await renderToString(h(BilibiliCoverImage, { src, neteaseSize }))
    expect(html).toContain(`https://p1.music.126.net/song.jpg?param=${neteaseSize}y${neteaseSize}&amp;v=1`)
  }
  expect(await renderToString(h(BilibiliCoverImage, { src }))).toContain('param=1200y1200')
})

it('preserves Bilibili sizing in mixed lists and leaves unrelated hosts alone', async () => {
  const render = (src: string) => renderToString(h(BilibiliCoverImage, {
    src, thumbnail: [96, 96], neteaseSize: 128,
  }))
  expect(await render('https://i0.hdslb.com/bfs/demo.jpg')).toContain('demo.jpg@96w_96h')
  const other = 'https://music.126.net.example.com/demo.jpg?param=400y400'
  expect(await render(other)).toContain(other)
})
