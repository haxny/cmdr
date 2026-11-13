import { describe, it, expect, vi } from 'vitest'
import {
  parseCommandLine,
  findCommandForLine,
  suggestCommandForLine,
  acceptSuggestion,
  historyTextFor,
  runCommandLine,
  completeCd,
} from './command-line'
import type { ExplorerAPI } from '../../routes/(main)/explorer-api'

const none = () => undefined
/** Every palette condition holds. */
const all = () => true
const findAll = (q: string) => findCommandForLine(q, all)
const suggestAll = (q: string) => suggestCommandForLine(q, all)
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

  it('single quotes work like double quotes', () => {
    expect(parseCommandLine("cd 'My Folder'", none)).toEqual({ kind: 'cd', path: 'My Folder' })
  })

  it.each(['cd "', 'cd ""', "cd ''"])('%s is refused, not home', (t) => {
    expect(parseCommandLine(t, none)).toEqual({ kind: 'refused', reason: 'unknown' })
  })

  it('a cd path may hold shell characters', () => {
    expect(parseCommandLine('cd "a;b"', none)).toEqual({ kind: 'cd', path: 'a;b' })
    expect(parseCommandLine('cd a>b', none)).toEqual({ kind: 'cd', path: 'a>b' })
  })

  it.each([
    ['cd..', '..'],
    ['cd/', '/'],
    ['cd/tmp', '/tmp'],
    ['cd~', '~'],
    ['cd~/Documents', '~/Documents'],
    ['cd./a', './a'],
  ])('%s without a space is cd', (t, path) => {
    expect(parseCommandLine(t, none)).toEqual({ kind: 'cd', path })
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

  it.each(['/Users', '~/x', 'ls -la'])('bare path or program %s is refused unknown', (t) => {
    expect(parseCommandLine(t, none)).toEqual({ kind: 'refused', reason: 'unknown' })
  })

  it('a fuzzy hit is only a suggestion, never run', () => {
    const suggest = (q: string) => (q === 'abou' ? { id: 'app.about', label: 'About Cmdr' } : undefined)
    expect(parseCommandLine('abou', none, suggest)).toEqual({
      kind: 'refused',
      reason: 'unknown',
      suggestion: { id: 'app.about', label: 'About Cmdr' },
    })
  })

  it.each(['~/x', '/etc', '/Users', './a', '../a', 'a/b', '.hidden'])('%s is refused with the real lookup', (t) => {
    expect(parseCommandLine(t, findAll, suggestAll)).toEqual({
      kind: 'refused',
      reason: 'unknown',
    })
  })

  it('an exact label with a slash runs (exact match comes before the path refusal)', () => {
    expect(parseCommandLine('pin / unpin server', findAll, suggestAll)).toEqual({
      kind: 'command',
      commandId: 'servers.togglePin',
      label: 'Pin / unpin server',
    })
  })

  it('path-shaped text near a slashed label is still refused, never fuzzy', () => {
    expect(parseCommandLine('pin / unpin', findAll, suggestAll)).toEqual({ kind: 'refused', reason: 'unknown' })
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
    expect(findCommandForLine('about cmdr', all)?.id).toBe('app.about')
  })

  it('exact id runs that command', () => {
    expect(findCommandForLine('APP.ABOUT', all)?.id).toBe('app.about')
  })

  it('a label ending in an ellipsis matches without it, and with three dots', () => {
    expect(findCommandForLine('go to folder', all)?.id).toBe('nav.goToPath')
    expect(findCommandForLine('Go to folder...', all)?.id).toBe('nav.goToPath')
    expect(findCommandForLine('Go to folder…', all)?.id).toBe('nav.goToPath')
    expect(findCommandForLine('…', all)).toBeUndefined()
  })

  it('a fuzzy or prefix query is not a match', () => {
    expect(findCommandForLine('abou', all)).toBeUndefined()
    expect(findCommandForLine('del', all)).toBeUndefined()
    expect(findCommandForLine('copy path', all)).toBeUndefined()
  })

  it('a command whose palette condition fails never matches', () => {
    const holds = (c: string) => c !== 'trashUndoAvailable'
    expect(findCommandForLine('edit.undoTrash', holds)).toBeUndefined()
    expect(findCommandForLine('edit.undoTrash', () => true)?.id).toBe('edit.undoTrash')
  })
})

describe('suggestCommandForLine', () => {
  it('suggests the top hit for three or more characters', () => {
    expect(suggestCommandForLine('copy path', all)).toBeDefined()
  })

  it('two-letter query has no suggestion', () => {
    expect(suggestCommandForLine('ab', all)).toBeUndefined()
  })

  it('never suggests a command whose palette condition fails', () => {
    const holds = (c: string) => c !== 'trashUndoAvailable'
    expect(suggestCommandForLine('undo trash', holds)?.id).not.toBe('edit.undoTrash')
  })

  it('path-shaped text has no suggestion', () => {
    expect(suggestCommandForLine('~/x', all)).toBeUndefined()
  })
})

describe('acceptSuggestion', () => {
  it('fills in the suggestion label, which then runs as an exact match', () => {
    const text = acceptSuggestion({ id: 'app.about', label: 'About Cmdr' })
    expect(text).toBe('About Cmdr')
    expect(findCommandForLine(text, all)?.id).toBe('app.about')
  })
})

describe('historyTextFor', () => {
  it('stores the canonical cd form', () => {
    expect(historyTextFor({ kind: 'cd', path: '/tmp' })).toBe('cd /tmp')
    expect(historyTextFor({ kind: 'cd', path: '' })).toBe('cd')
    expect(historyTextFor({ kind: 'cd', path: 'My Folder' })).toBe('cd "My Folder"')
  })

  it('stores a command by its display name', () => {
    expect(historyTextFor({ kind: 'command', commandId: 'app.about', label: 'About Cmdr' })).toBe('About Cmdr')
  })

  it('never stores refused or empty input', () => {
    expect(historyTextFor({ kind: 'refused', reason: 'unknown' })).toBeUndefined()
    expect(historyTextFor({ kind: 'empty' })).toBeUndefined()
  })
})

describe('runCommandLine', () => {
  const explorer = {} as ExplorerAPI

  it('cd calls goToPath with the focused explorer', async () => {
    const goToPath = vi.fn().mockResolvedValue(true)
    const execute = vi.fn()
    expect(await runCommandLine({ kind: 'cd', path: '/tmp' }, { goToPath, execute, explorer })).toBe('done')
    expect(goToPath).toHaveBeenCalledWith(explorer, '/tmp')
  })

  it('cd without a path goes to ~', async () => {
    const goToPath = vi.fn().mockResolvedValue(true)
    await runCommandLine({ kind: 'cd', path: '' }, { goToPath, execute: vi.fn(), explorer })
    expect(goToPath).toHaveBeenCalledWith(explorer, '~')
  })

  it('cd that went nowhere (timed out, invalid, refused) stays open', async () => {
    const goToPath = vi.fn().mockResolvedValue(false)
    expect(await runCommandLine({ kind: 'cd', path: '/nope' }, { goToPath, execute: vi.fn(), explorer })).toBe('stay')
  })

  it('command executes by id', async () => {
    const execute = vi.fn().mockResolvedValue(true)
    const goToPath = vi.fn()
    const parsed = { kind: 'command', commandId: 'app.about', label: 'About' } as const
    expect(await runCommandLine(parsed, { goToPath, execute, explorer })).toBe('done')
    expect(execute).toHaveBeenCalledWith('app.about')
    expect(goToPath).not.toHaveBeenCalled()
  })

  it('a command the dispatch refused is not done', async () => {
    const execute = vi.fn().mockResolvedValue(false)
    const parsed = { kind: 'command', commandId: 'app.about', label: 'About' } as const
    expect(await runCommandLine(parsed, { goToPath: vi.fn(), execute, explorer })).toBe('stay')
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

  it('cd.. and cd/x complete without a space too', async () => {
    const complete = ok(['../sibling/'])
    expect(await completeCd('cd../s', '/b', complete)).toEqual({ text: 'cd ../sibling/', options: ['../sibling/'] })
    expect(complete).toHaveBeenCalledWith('../s', '/b')
  })

  it('text that is not a cd is left alone', async () => {
    const complete = ok(['x/'])
    expect(await completeCd('About', '/b', complete)).toEqual({ text: 'About', options: [] })
    expect(complete).not.toHaveBeenCalled()
  })
})
