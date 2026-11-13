import { describe, it, expect, vi } from 'vitest'
import { parseCommandLine, findCommandForLine, runCommandLine, completeCd } from './command-line'
import type { ExplorerAPI } from '../../routes/(main)/explorer-api'

const none = () => undefined
const find = (q: string) => (q === 'About Cmdr' ? { id: 'app.about', label: 'About Cmdr' } : undefined)

describe('parseCommandLine', () => {
  it('empty text is empty', () => {
    expect(parseCommandLine('   ', none)).toEqual({ kind: 'empty' })
  })

  it('cd alone goes home', () => {
    expect(parseCommandLine('cd', none)).toEqual({ kind: 'cd', path: '' })
  })

  it('cd with a path', () => {
    expect(parseCommandLine('  cd   ~/Documents  ', none)).toEqual({ kind: 'cd', path: '~/Documents' })
  })

  it('cd with quoted path strips quotes', () => {
    expect(parseCommandLine('cd "My Folder/x"', none)).toEqual({ kind: 'cd', path: 'My Folder/x' })
  })

  it('an unterminated quote from completion is stripped too', () => {
    expect(parseCommandLine('cd "My Folder/', none)).toEqual({ kind: 'cd', path: 'My Folder/' })
  })

  it('CD is case-insensitive', () => {
    expect(parseCommandLine('CD /tmp', none)).toEqual({ kind: 'cd', path: '/tmp' })
  })

  it('cdx is not cd', () => {
    expect(parseCommandLine('cdx', none)).toEqual({ kind: 'refused', reason: 'unknown' })
  })

  it('sudo is refused as shell', () => {
    expect(parseCommandLine('sudo rm -rf /', none)).toEqual({ kind: 'refused', reason: 'shell' })
  })

  it.each(['ls | grep a', 'a; b', 'a && b', 'echo x > f', 'echo `x`', 'echo $(x)'])('%s is refused as shell', (t) => {
    expect(parseCommandLine(t, none)).toEqual({ kind: 'refused', reason: 'shell' })
  })

  it('pipe is refused as shell even after cd', () => {
    expect(parseCommandLine('cd a | b', none)).toEqual({ kind: 'refused', reason: 'shell' })
  })

  it.each(['/Users', '~/x', 'ls -la'])('bare path or program %s is refused unknown', (t) => {
    expect(parseCommandLine(t, none)).toEqual({ kind: 'refused', reason: 'unknown' })
  })

  it('a known command name runs that command', () => {
    expect(parseCommandLine('About Cmdr', find)).toEqual({
      kind: 'command',
      commandId: 'app.about',
      label: 'About Cmdr',
    })
  })
})

describe('findCommandForLine', () => {
  it('exact command name runs that command', () => {
    expect(findCommandForLine('about cmdr')?.id).toBe('app.about')
  })

  it('exact id runs that command', () => {
    expect(findCommandForLine('APP.ABOUT')?.id).toBe('app.about')
  })

  it('two-letter fuzzy query is unknown', () => {
    expect(findCommandForLine('ab')).toBeUndefined()
  })

  it('fuzzy query picks the top hit', () => {
    const hit = findCommandForLine('copy path')
    expect(hit).toBeDefined()
  })

  it('nonsense is unknown', () => {
    expect(findCommandForLine('qqqzzzxxx')).toBeUndefined()
  })
})

describe('runCommandLine', () => {
  const explorer = {} as ExplorerAPI

  it('cd calls goToPath with the focused explorer', async () => {
    const goToPath = vi.fn().mockResolvedValue({ kind: 'directory', path: '/tmp' })
    const execute = vi.fn()
    expect(await runCommandLine({ kind: 'cd', path: '/tmp' }, { goToPath, execute, explorer })).toBe('done')
    expect(goToPath).toHaveBeenCalledWith(explorer, '/tmp')
  })

  it('cd without a path goes to ~', async () => {
    const goToPath = vi.fn().mockResolvedValue({ kind: 'directory', path: '/h' })
    await runCommandLine({ kind: 'cd', path: '' }, { goToPath, execute: vi.fn(), explorer })
    expect(goToPath).toHaveBeenCalledWith(explorer, '~')
  })

  it('cd that resolves to nothing stays open', async () => {
    const goToPath = vi.fn().mockResolvedValue(undefined)
    expect(await runCommandLine({ kind: 'cd', path: '/nope' }, { goToPath, execute: vi.fn(), explorer })).toBe('stay')
  })

  it('cd to an invalid path stays open', async () => {
    const goToPath = vi.fn().mockResolvedValue({ kind: 'invalid', reason: 'x' })
    expect(await runCommandLine({ kind: 'cd', path: '/nope' }, { goToPath, execute: vi.fn(), explorer })).toBe('stay')
  })

  it('command executes by id', async () => {
    const execute = vi.fn()
    const goToPath = vi.fn()
    const parsed = { kind: 'command', commandId: 'app.about', label: 'About' } as const
    expect(await runCommandLine(parsed, { goToPath, execute, explorer })).toBe('done')
    expect(execute).toHaveBeenCalledWith('app.about')
    expect(goToPath).not.toHaveBeenCalled()
  })

  it('refused and empty stay open and touch nothing', async () => {
    const goToPath = vi.fn()
    const execute = vi.fn()
    expect(await runCommandLine({ kind: 'refused', reason: 'shell' }, { goToPath, execute, explorer })).toBe('stay')
    expect(await runCommandLine({ kind: 'empty' }, { goToPath, execute, explorer })).toBe('stay')
    expect(goToPath).not.toHaveBeenCalled()
    expect(execute).not.toHaveBeenCalled()
  })
})

describe('completeCd', () => {
  const ok = (data: string[]) => vi.fn().mockResolvedValue({ status: 'ok', data })

  it('single option replaces', async () => {
    const complete = ok(['~/Documents/'])
    expect(await completeCd('cd ~/Doc', '/base', complete)).toEqual({
      text: 'cd ~/Documents/',
      options: ['~/Documents/'],
    })
    expect(complete).toHaveBeenCalledWith('~/Doc', '/base')
  })

  it('many options extend to common prefix', async () => {
    const complete = ok(['/a/alpha/', '/a/alps/', '/a/also/'])
    expect(await completeCd('cd /a/a', '/b', complete)).toEqual({
      text: 'cd /a/al',
      options: ['/a/alpha/', '/a/alps/', '/a/also/'],
    })
  })

  it('none leaves text', async () => {
    expect(await completeCd('cd /zz', '/b', ok([]))).toEqual({ text: 'cd /zz', options: [] })
  })

  it('a failed completion leaves text', async () => {
    const complete = vi.fn().mockResolvedValue({ status: 'error', error: { type: 'timedOut' } })
    expect(await completeCd('cd /zz', '/b', complete)).toEqual({ text: 'cd /zz', options: [] })
  })

  it('cd alone completes from an empty path', async () => {
    const complete = ok(['a/', 'b/'])
    const out = await completeCd('cd ', '/b', complete)
    expect(complete).toHaveBeenCalledWith('', '/b')
    expect(out.text).toBe('cd ')
    expect(out.options).toEqual(['a/', 'b/'])
  })

  it('a completion with a space is wrapped in quotes', async () => {
    expect(await completeCd('cd My', '/b', ok(['My Folder/']))).toEqual({
      text: 'cd "My Folder/',
      options: ['My Folder/'],
    })
  })

  it('a quoted path is passed to the completer without the quote', async () => {
    const complete = ok(['My Folder/sub dir/'])
    const out = await completeCd('cd "My Folder/su', '/b', complete)
    expect(complete).toHaveBeenCalledWith('My Folder/su', '/b')
    expect(out.text).toBe('cd "My Folder/sub dir/')
  })

  it('text that is not a cd is left alone', async () => {
    const complete = ok(['x/'])
    expect(await completeCd('About', '/b', complete)).toEqual({ text: 'About', options: [] })
    expect(complete).not.toHaveBeenCalled()
  })
})
