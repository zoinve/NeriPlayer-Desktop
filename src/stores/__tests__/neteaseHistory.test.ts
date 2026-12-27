import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useNeteaseHistoryStore } from '../neteaseHistory'
import { deferred } from './storeTestUtils'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@tauri-apps/api/core', () => ({ invoke }))
vi.mock('@/utils/logger', () => ({ createLogger: () => ({ warn: vi.fn() }) }))

const song = { id: 42, name: 'Track', ar: [{ name: 'Artist' }], dt: 10000 }

describe('NetEase playback history', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    invoke.mockReset()
  })

  it('keeps playable songs in newest-first order and preserves the NetEase identity', async () => {
    invoke.mockResolvedValue({ data: { list: [
      { data: song, playTime: 1 },
      { data: song, resourceType: 'VIDEO', playTime: 4 },
      { data: song, banned: true, playTime: 3 },
      { data: { ...song, id: 43 }, resourceType: 'SONG', playTime: 2 },
    ] } })
    const store = useNeteaseHistoryStore()
    await store.refresh()
    expect(store.recentEntries.map(entry => entry.track.id)).toEqual(['netease:43', 'netease:42'])
    expect(store.recentEntries[1]?.track).toMatchObject({ source: 'netease', artist: 'Artist', durationMs: 10000 })
  })

  it('keeps a new account loading when the previous account responds after reset', async () => {
    const old = deferred<unknown>()
    const current = deferred<unknown>()
    invoke.mockReturnValueOnce(old.promise).mockReturnValueOnce(current.promise)
    const store = useNeteaseHistoryStore()
    const first = store.refresh()
    store.reset()
    const second = store.refresh()
    old.resolve({ data: { list: [{ data: song }] } })
    await first
    expect(store.recentEntries).toEqual([])
    expect(store.loading).toBe(true)
    current.resolve({ data: { list: [] } })
    await second
    expect(store.loading).toBe(false)
  })

  it('isolates weekly and all-time counts and ignores a stale weekly error', async () => {
    const stale = deferred<unknown>()
    invoke.mockResolvedValueOnce({ weekData: [{ song, playCount: 2 }] })
      .mockReturnValueOnce(stale.promise)
      .mockResolvedValueOnce({ allData: [{ song, playCount: 8 }] })
    const store = useNeteaseHistoryStore()
    store.mode = 'ranking'
    await store.refresh()
    const pending = store.refresh()
    store.rankingPeriod = 'all'
    await store.refresh()
    stale.reject(new Error('offline'))
    await pending
    expect(invoke).toHaveBeenLastCalledWith('netease_get_user_record', { period: 'all' })
    expect(store.rankingEntries.week[0]?.playCount).toBe(2)
    expect(store.rankingEntries.all[0]?.playCount).toBe(8)
    expect(store.error).toBeNull()
  })
})
