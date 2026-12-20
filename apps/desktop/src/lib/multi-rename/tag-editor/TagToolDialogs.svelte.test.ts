/**
 * The tag tools' dialogs: each sends its exact tool, Renumber and Remove extras follow the tag canon, Case and Clear
 * start on the field the user was on, and the one-press tools close their dialog once run.
 */
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { tick } from 'svelte'
import type { TagEditorView, TagField } from '#lib/ipc/bindings.js'
import TagToolDialogs from './TagToolDialogs.svelte'
import type { TagToolId } from './tag-tools'
import { DIACRITICS_FIELDS } from './tag-tools'
import { TAG_FIELDS } from './field-labels'
import { mountInto } from './tag-cell.test-helper'
import { SCOPE, asTags, boxNamed, buttonNamed, fakeRunScoped, fakeTags } from './tag-tools-panel.test-helper'

vi.mock('#lib/app-status-tag-store.js', () => ({
  TAG_NAME_PATTERNS_MAX: 10,
  loadTagNamePatterns: vi.fn(() => Promise.resolve([])),
  saveTagNamePatterns: vi.fn(() => Promise.resolve()),
  loadTagNumbering: vi.fn(() => Promise.resolve(null)),
  saveTagNumbering: vi.fn(() => Promise.resolve()),
}))
vi.mock('#lib/tauri-commands/index.js', async (original) => ({
  ...(await original<object>()),
  notifyDialogOpened: vi.fn(() => Promise.resolve()),
  notifyDialogClosed: vi.fn(() => Promise.resolve()),
}))

let cleanup: (() => void) | undefined
afterEach(() => {
  cleanup?.()
  cleanup = undefined
  document.body.innerHTML = ''
})

async function mountTool(
  open: TagToolId,
  over: {
    trackCount?: number
    extras?: string[]
    field?: TagField | null
    selectedCount?: number
    view?: TagEditorView
  } = {},
) {
  const onTool = vi.fn()
  const onClear = vi.fn()
  const onClose = vi.fn()
  const runScoped = fakeRunScoped()
  const fake = fakeTags()
  if (over.view !== undefined) fake.view = over.view
  const mounted = await mountInto(TagToolDialogs, {
    open,
    field: over.field ?? null,
    trackCount: over.trackCount ?? 3,
    selectedCount: over.selectedCount ?? 0,
    extras: over.extras ?? [],
    state: asTags(fake),
    runScoped,
    scopeKey: 'k',
    onTool,
    onClear,
    onClose,
  })
  cleanup = mounted.cleanup
  return { onTool, onClear, onClose, runScoped, fake }
}

function button(text: string): HTMLButtonElement | undefined {
  return [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === text)
}

async function click(text: string): Promise<void> {
  const target = button(text)
  if (!target) throw new Error(`no button ${text}`)
  target.click()
  await tick()
}

function viewWithMojibake(count: number): TagEditorView {
  return {
    mojibake: {
      fields: count === 0 ? [] : ['title'],
      count,
      byField: count === 0 ? [] : [{ field: 'title', count }],
      strong: count > 0,
      samples: count === 0 ? [] : [{ field: 'title', before: 'Tasmánský èert', after: 'Tasmánský čert' }],
    },
  } as unknown as TagEditorView
}

describe('TagToolDialogs', () => {
  it.each([
    ['replace', 'Find and replace'],
    ['format', 'Format a field'],
    ['fromName', 'Tags from filenames'],
    ['number', 'Auto-numbering wizard'],
    ['case', 'Change case'],
    ['cleanUp', 'Clean up'],
    ['extras', 'Remove extra tags'],
    ['clearField', 'Clear a field'],
  ] as const)('%s opens as a dialog titled %s', async (open, title) => {
    await mountTool(open)
    const dialog = document.querySelector('[role="dialog"]')
    expect(dialog).not.toBeNull()
    expect(dialog?.textContent).toContain(title)
  })

  it.each([
    ['Strip track prefix', { kind: 'stripTrackPrefix' }],
    ['Renumber', { kind: 'renumber', start: 1 }],
    ['Album artist = Artist', { kind: 'albumArtistFromArtist' }],
    ['Narrator from text', { kind: 'narratorFromText' }],
    ['Clear title = album', { kind: 'clearRedundantTitles' }],
    ['Disc from folder', { kind: 'discFromFolder' }],
    ['Keep only the disc number', { kind: 'discNumberOnly' }],
  ])('Clean up’s %s sends %j and closes', async (text, tool) => {
    const { onTool, onClose } = await mountTool('cleanUp')
    await click(text)
    expect(onTool).toHaveBeenCalledWith(tool)
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('Clean up’s Text group defaults to Remove diacritics on all fields but Comment and Description, so one Run is the old button', async () => {
    const { fake, onClose, onTool } = await mountTool('cleanUp')
    expect(boxNamed(document.body, 'Remove diacritics').checked).toBe(true)
    expect(boxNamed(document.body, 'Greek to Latin').checked).toBe(false)
    expect(boxNamed(document.body, 'Normalize Unicode').checked).toBe(false)
    await click('Run')
    expect(fake.textTool).toHaveBeenCalledWith(
      {
        kind: 'text',
        fields: [...DIACRITICS_FIELDS],
        mojibakeFields: [],
        stripTrailingDot: false,
        padNumbers: null,
        greekToLatin: false,
        removeDiacritics: true,
        normalizeUnicode: false,
      },
      SCOPE,
    )
    expect(onClose).toHaveBeenCalledTimes(1)
    expect(onTool).not.toHaveBeenCalled()
  })

  it('Clean up’s Text group sends all three options in one run on the selected tracks', async () => {
    const { fake } = await mountTool('cleanUp')
    boxNamed(document.body, 'Greek to Latin').click()
    boxNamed(document.body, 'Normalize Unicode').click()
    await tick()
    await click('Run')
    expect(fake.textTool).toHaveBeenCalledWith(
      {
        kind: 'text',
        fields: [...DIACRITICS_FIELDS],
        mojibakeFields: [],
        stripTrailingDot: false,
        padNumbers: null,
        greekToLatin: true,
        removeDiacritics: true,
        normalizeUnicode: true,
      },
      SCOPE,
    )
  })

  it('Clean up’s Text group runs on the field the dialog opened on when it is chosen, even Comment', async () => {
    const { fake } = await mountTool('cleanUp', { field: 'comment' })
    const trigger = document.querySelector<HTMLElement>('.select-trigger')
    expect(trigger).not.toBeNull()
    trigger?.click()
    await tick()
    await tick()
    const item = [
      ...document.querySelectorAll<HTMLElement>('[data-part="content"][data-state="open"] [data-part="item"]'),
    ].find((el) => el.getAttribute('data-value') === 'comment')
    expect(item).toBeDefined()
    item?.click()
    await tick()
    await tick()
    await click('Run')
    expect(fake.textTool).toHaveBeenCalledWith(
      {
        kind: 'text',
        fields: ['comment'],
        mojibakeFields: [],
        stripTrailingDot: false,
        padNumbers: null,
        greekToLatin: false,
        removeDiacritics: true,
        normalizeUnicode: false,
      },
      SCOPE,
    )
  })

  it('Clean up’s Strip trailing dot and Pad numbers go in the same run, before the diacritics step', async () => {
    const { fake } = await mountTool('cleanUp')
    boxNamed(document.body, 'Strip trailing dot').click()
    boxNamed(document.body, 'Pad numbers to N digits').click()
    await tick()
    await click('Run')
    expect(fake.textTool).toHaveBeenCalledWith(
      {
        kind: 'text',
        fields: [...DIACRITICS_FIELDS],
        mojibakeFields: [],
        stripTrailingDot: true,
        padNumbers: { digits: 2, scope: 'field' },
        greekToLatin: false,
        removeDiacritics: true,
        normalizeUnicode: false,
      },
      SCOPE,
    )
  })

  it('Clean up’s Fix broken Czech characters runs first on all fields, with a before and after preview', async () => {
    const { fake } = await mountTool('cleanUp', { view: viewWithMojibake(2) })
    await tick()
    expect(boxNamed(document.body, 'Fix broken Czech characters').checked).toBe(true)
    expect(document.querySelector('[aria-label="Before and after"]')?.textContent).toContain('Tasmánský èert')
    expect(document.querySelector('[aria-label="Before and after"]')?.textContent).toContain('Tasmánský čert')
    expect(document.body.textContent).toContain('2 values would change')
    await click('Run')
    expect(fake.textTool).toHaveBeenCalledWith(
      {
        kind: 'text',
        fields: [...DIACRITICS_FIELDS],
        mojibakeFields: [...TAG_FIELDS],
        stripTrailingDot: false,
        padNumbers: null,
        greekToLatin: false,
        removeDiacritics: true,
        normalizeUnicode: false,
      },
      SCOPE,
    )
  })

  it('Clean up ticks the Czech repair itself when the tags look broken, says why, and Run sends it ahead of Remove diacritics', async () => {
    const view = {
      mojibake: {
        fields: ['title'],
        count: 1,
        byField: [{ field: 'title', count: 1 }],
        strong: false,
        samples: [
          {
            field: 'title',
            before: 'Kapitola 2. - èást 1. - Tasmánský èert',
            after: 'Kapitola 2. - část 1. - Tasmánský čert',
          },
        ],
      },
    } as unknown as TagEditorView
    const { fake } = await mountTool('cleanUp', { view })
    await tick()
    expect(boxNamed(document.body, 'Fix broken Czech characters').checked).toBe(true)
    expect(document.body.textContent).toContain('Ticked for you')
    expect(document.body.textContent).toContain('Kapitola 2. - èást 1. - Tasmánský èert')
    await click('Run')
    expect(fake.textTool).toHaveBeenCalledWith(
      expect.objectContaining({ mojibakeFields: [...TAG_FIELDS], removeDiacritics: true }),
      SCOPE,
    )
  })

  it('Clean up ticks nothing for tags without broken Czech characters', async () => {
    await mountTool('cleanUp', { view: viewWithMojibake(0) })
    await tick()
    expect(boxNamed(document.body, 'Fix broken Czech characters').checked).toBe(false)
    expect(document.body.textContent).not.toContain('Ticked for you')
  })

  it('Unticking the repair on broken text asks once at Run, then runs on the second press', async () => {
    const { fake } = await mountTool('cleanUp', { view: viewWithMojibake(2) })
    await tick()
    boxNamed(document.body, 'Fix broken Czech characters').click()
    await tick()
    await click('Run')
    expect(fake.textTool).not.toHaveBeenCalled()
    expect(document.querySelector('[role="alert"]')?.textContent).toContain('You turned the Czech repair off')
    await click('Run')
    expect(fake.textTool).toHaveBeenCalledWith(expect.objectContaining({ mojibakeFields: [] }), SCOPE)
  })

  it('the preview counts one chosen field alone', async () => {
    const view = viewWithMojibake(3)
    const { fake } = await mountTool('cleanUp', { field: 'album', view })
    await tick()
    expect(fake).toBeDefined()
    boxNamed(document.body, 'Fix broken Czech characters').checked ||
      boxNamed(document.body, 'Fix broken Czech characters').click()
    document.querySelector<HTMLElement>('.select-trigger')?.click()
    await tick()
    await tick()
    ;[...document.querySelectorAll<HTMLElement>('[data-part="content"][data-state="open"] [data-part="item"]')]
      .find((el) => el.getAttribute('data-value') === 'album')
      ?.click()
    await tick()
    await tick()
    expect(document.body.textContent).toContain('No broken Czech characters were found')
  })

  it('Clean up’s Fix broken Czech characters says so when nothing is broken', async () => {
    const { fake } = await mountTool('cleanUp')
    fake.view = viewWithMojibake(0)
    boxNamed(document.body, 'Fix broken Czech characters').click()
    await tick()
    expect(document.body.textContent).toContain('No broken Czech characters were found')
  })

  it('Clean up’s Fix broken Czech characters on one chosen field repairs only that field', async () => {
    const { fake } = await mountTool('cleanUp', { field: 'comment' })
    boxNamed(document.body, 'Fix broken Czech characters').click()
    boxNamed(document.body, 'Remove diacritics').click()
    document.querySelector<HTMLElement>('.select-trigger')?.click()
    await tick()
    await tick()
    ;[...document.querySelectorAll<HTMLElement>('[data-part="content"][data-state="open"] [data-part="item"]')]
      .find((el) => el.getAttribute('data-value') === 'comment')
      ?.click()
    await tick()
    await tick()
    await click('Run')
    expect(fake.textTool).toHaveBeenCalledWith(
      {
        kind: 'text',
        fields: ['comment'],
        mojibakeFields: ['comment'],
        stripTrailingDot: false,
        padNumbers: null,
        greekToLatin: false,
        removeDiacritics: false,
        normalizeUnicode: false,
      },
      SCOPE,
    )
  })

  it('Clean up’s Run is in the footer beside Close, not in the scrolling body, and is off until something is ticked', async () => {
    await mountTool('cleanUp')
    const footer = document.querySelector('.modal-footer')
    const run = [...(footer?.querySelectorAll('button') ?? [])].find((b) => b.textContent.trim() === 'Run')
    expect(run).toBeDefined()
    expect([...(footer?.querySelectorAll('button') ?? [])].map((b) => b.textContent.trim())).toEqual(['Close', 'Run'])
    expect(document.querySelector('.modal-body')?.textContent).not.toMatch(/\bRun\b/)
    expect(run?.disabled).toBe(false)
    boxNamed(document.body, 'Remove diacritics').click()
    await tick()
    expect(run?.disabled).toBe(true)
  })

  it('Clean up’s rows can shrink: the content column and its rows carry min-width: 0 and wrap, so nothing scrolls sideways', () => {
    // jsdom injects no component styles and does no layout, so the guard is on the stylesheet itself.
    const source = readFileSync(resolve(process.cwd(), 'src/lib/multi-rename/tag-editor/TagToolDialogs.svelte'), 'utf8')
    const css = source.slice(source.indexOf('<style>'))
    expect(css).toMatch(/\.tool\s*\{[^}]*min-width:\s*0/)
    expect(css).toMatch(/\.tool\s*\{[^}]*overflow-x:\s*hidden/)
    expect(css).toMatch(/\.line\s*\{[^}]*flex-wrap:\s*wrap/)
    expect(css).toMatch(/\.text\s*\{[^}]*min-width:\s*0/)
  })

  it('a failed run keeps the dialog open and says so', async () => {
    const { fake, onClose } = await mountTool('cleanUp')
    fake.textTool.mockImplementation(() => {
      fake.error = { kind: 'unknownTrack' }
      return Promise.resolve()
    })
    await click('Run')
    expect(onClose).not.toHaveBeenCalled()
    expect(document.querySelector('[role="alert"]')?.textContent).toContain('Couldn’t change the tags')
  })

  it('Run is disabled with nothing ticked', async () => {
    const { fake } = await mountTool('cleanUp')
    boxNamed(document.body, 'Remove diacritics').click()
    await tick()
    expect(buttonNamed(document.body, 'Run').disabled).toBe(true)
    expect(fake.textTool).not.toHaveBeenCalled()
  })

  it('renumber_hidden_for_single_file', async () => {
    await mountTool('cleanUp', { trackCount: 1 })
    expect(button('Renumber')).toBeUndefined()
  })

  it('Case with no field changes the five name fields, and says so', async () => {
    const { onTool } = await mountTool('case')
    expect(document.body.textContent).toContain('Changes: Title, Album, Artist, Album artist, Performer')
    await click('UPPER CASE')
    expect(onTool).toHaveBeenCalledWith({
      kind: 'case',
      case: 'upper',
      fields: ['title', 'album', 'artist', 'albumArtist', 'performer'],
    })
  })

  it('Case with a field changes that field only', async () => {
    const { onTool } = await mountTool('case', { field: 'album' })
    expect(document.body.textContent).toContain('Changes: Album')
    await click('Sentence case')
    expect(onTool).toHaveBeenCalledWith({ kind: 'case', case: 'sentence', fields: ['album'] })
  })

  it('remove_extras_requires_explicit_choice', async () => {
    const { onTool } = await mountTool('extras', { extras: ['COMM:eng', 'TXXX:MOOD'] })
    const boxes = [...document.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')]
    expect(boxes).toHaveLength(2)
    expect(boxes.every((box) => !box.checked)).toBe(true)
    expect(button('Remove 0 extra tags')?.disabled).toBe(true)
    boxes[1].click()
    await tick()
    await click('Remove 1 extra tag')
    expect(onTool).toHaveBeenCalledTimes(1)
    expect(onTool).toHaveBeenCalledWith({ kind: 'removeExtras', keys: ['TXXX:MOOD'] })
  })

  it('Clear starts on the field the tool opened on, names the scope, and clears that field', async () => {
    const { onClear, onClose } = await mountTool('clearField', { field: 'album', selectedCount: 2 })
    expect(document.body.textContent).toContain('Empties Album on the 2 selected tracks.')
    await click('Clear')
    expect(onClear).toHaveBeenCalledWith('album')
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('Clear with nothing selected says it empties the field on every file; with no field it starts on Title', async () => {
    await mountTool('clearField')
    expect(document.body.textContent).toContain('Empties Title on every file.')
  })

  it('the text tools stay open to run again and close with Close', async () => {
    const { onClose } = await mountTool('replace')
    await click('Close')
    expect(onClose).toHaveBeenCalledTimes(1)
  })
})
