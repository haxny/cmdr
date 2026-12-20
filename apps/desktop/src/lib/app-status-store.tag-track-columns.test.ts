/** The Tags window's remembered track-column widths (fork): what a save leaves on disk and what loads back. */
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { loadTagTrackColumns, saveTagTrackColumns } from './app-status-tag-store'

const disk = vi.hoisted(() => new Map<string, unknown>())

vi.mock('@tauri-apps/plugin-store', () => ({
  load: vi.fn(() =>
    Promise.resolve({
      get: (key: string) => Promise.resolve(disk.get(key)),
      set: (key: string, value: unknown) => {
        disk.set(key, value)
        return Promise.resolve()
      },
      save: () => Promise.resolve(),
    }),
  ),
}))

vi.mock('./settings/store-path', () => ({
  resolveStorePath: (name: string) => Promise.resolve(name),
}))

describe('the tag track-column widths', () => {
  beforeEach(() => {
    disk.clear()
  })

  it('are empty until the user drags one', async () => {
    expect(await loadTagTrackColumns()).toEqual({})
  })

  it('read back what a save kept', async () => {
    await saveTagTrackColumns({ disc: 50, title: 400, file: 250 })
    expect(await loadTagTrackColumns()).toEqual({ disc: 50, title: 400, file: 250 })
  })

  it('are empty when the stored value is junk', async () => {
    disk.set('tagTrackColumns', 'oops')
    expect(await loadTagTrackColumns()).toEqual({})
  })

  it('drop unusable entries on save', async () => {
    await saveTagTrackColumns({ disc: -5, length: 70 })
    expect(disk.get('tagTrackColumns')).toEqual({ length: 70 })
  })
})
