// Node 24: regenerate the Wayland sandbox oracle from the Vue implementation.
import { closestSong, fallbackQuery } from '../../src/modules/mods/app/songMatch.ts'
import { writeFileSync } from 'node:fs'
const song = (title, artist = '周杰伦', durationMs = 200000, album = '') =>
  ({ title, artist, durationMs, album })
const base = song('晴天')
const cases = []
function check(wanted, ...items) {
  cases.push([wanted, items, closestSong(wanted, items)])
}
for (const suffix of [' (Live)', ' (DJ 版)', ' - 抖音版', ' 伴奏', ' (女声版)', ' (完整版)', ' (Acoustic)', ' (Demo)', ' (cover)', ' (sped up)', ' (钢琴)', ' (TV size)'])
  check(base, song('晴天' + suffix))
check(base, song('晴天', '别人'))
check(base, song('晴天 (Live)'), base, base)
check(base, song('Other', 'Nobody'))
check(base)
check(song('周杰伦 - 晴天', '搬运工'), base)
check(song('晴天周杰伦', ''), base)
check(song('愛情轉移', '陳奕迅'), song('爱情转移', '陈奕迅'))
check(song('Shape of Yuo', 'Ed Sheerann'), song('Shape of You', 'Ed Sheeran'))
check(song('Ｓｏｎｇ', 'A feat. B、C'), song('song', 'A'))
check(song('Alive', 'DJ Snake'), song('Alive', 'DJ Snake'))
for (const delta of [0, 3001, 8001, 15001, 30001])
  check(song('Song A B', 'Singer', 200000, 'X'), song('Song A C', 'Singer', 200000 + delta, 'x'))
const wanted = song('晴天 (2003 Remaster)', '周杰伦 / Someone')
const query = `${wanted.title} ${wanted.artist}`
writeFileSync(new URL('match-cases.json', import.meta.url), JSON.stringify({
  cases, wanted, query, fallback: fallbackQuery(wanted, query),
}) + '\n')
console.log(`Vue oracle: ${cases.length} cases`)
