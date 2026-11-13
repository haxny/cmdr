import { describe, it, expect, vi } from 'vitest'
import { createCommandLineHistory } from './command-line-history'

async function make(initial: string[] = []) {
  const save = vi.fn().mockResolvedValue(undefined)
  const history = createCommandLineHistory(() => Promise.resolve(initial), save, vi.fn())
  await history.init()
  return { history, save }
}

describe('command line history', () => {
  it('loads persisted entries, newest first', async () => {
    const { history } = await make(['b', 'a'])
    expect(history.entries()).toEqual(['b', 'a'])
  })

  it('push dedupes and caps at 50', async () => {
    const { history, save } = await make()
    for (let i = 0; i < 60; i++) history.push(`cd /${String(i)}`)
    history.push('cd /30')
    const entries = history.entries()
    expect(entries).toHaveLength(50)
    expect(entries[0]).toBe('cd /30')
    expect(entries.filter((e) => e === 'cd /30')).toHaveLength(1)
    expect(save).toHaveBeenLastCalledWith('cd /30')
  })

  it('push ignores empty text', async () => {
    const { history, save } = await make()
    history.push('  ')
    expect(history.entries()).toEqual([])
    expect(save).not.toHaveBeenCalled()
  })

  it('older/newer walk and stop at ends', async () => {
    const { history } = await make(['c', 'b', 'a'])
    expect(history.older()).toBe('c')
    expect(history.older()).toBe('b')
    expect(history.older()).toBe('a')
    expect(history.older()).toBe('a')
    expect(history.newer()).toBe('b')
    expect(history.newer()).toBe('c')
    expect(history.newer()).toBeUndefined()
    expect(history.newer()).toBeUndefined()
  })

  it('resetCursor starts the walk over, and push resets it', async () => {
    const { history } = await make(['b', 'a'])
    history.older()
    history.older()
    history.resetCursor()
    expect(history.older()).toBe('b')
    history.push('z')
    expect(history.older()).toBe('z')
  })

  it('older on an empty history is undefined', async () => {
    const { history } = await make()
    expect(history.older()).toBeUndefined()
  })

  it('a line pushed before the load lands stays, newest first', async () => {
    let finish: (lines: string[]) => void = () => {}
    const history = createCommandLineHistory(
      () =>
        new Promise<string[]>((resolve) => {
          finish = resolve
        }),
      vi.fn().mockResolvedValue(undefined),
      vi.fn(),
    )
    const ready = history.init()
    history.push('cd /new')
    finish(['cd /old', 'cd /new'])
    await ready
    expect(history.entries()).toEqual(['cd /new', 'cd /old'])
  })

  it('a save that rejects is reported, never left unhandled', async () => {
    const onSaveError = vi.fn()
    const history = createCommandLineHistory(
      () => Promise.resolve([]),
      () => Promise.reject(new Error('ipc gone')),
      onSaveError,
    )
    await history.init()
    history.push('cd /tmp')
    await new Promise((r) => setTimeout(r, 0))
    expect(onSaveError).toHaveBeenCalledOnce()
  })
})
