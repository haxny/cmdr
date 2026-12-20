/** Fix Czech encoding: a preview on open, per-row ticks, Fix on the previewed scope, a stale preview waits. */
import { afterEach, describe, expect, it } from 'vitest'
import { tick } from 'svelte'
import type { EncodingFixRow } from '#lib/ipc/bindings.js'
import EncodingFixDialog from './EncodingFixDialog.svelte'
import { mountInto } from './tag-cell.test-helper'
import { SCOPE, asTags, buttonNamed, fakeRunScoped, fakeTags } from './tag-tools-panel.test-helper'

let cleanup: (() => void) | undefined
afterEach(() => {
  cleanup?.()
  cleanup = undefined
})

const ROWS: EncodingFixRow[] = [
  { path: '/b/01.mp3', fileName: '01.mp3', field: 'title', before: 'Uèeò', after: 'Učeň', ticked: true },
  { path: '/b/02.mp3', fileName: '02.mp3', field: 'title', before: 'Èas', after: 'Čas', ticked: false },
]

async function settle(): Promise<void> {
  await tick()
  await new Promise((resolve) => setTimeout(resolve, 0))
  await tick()
}

async function mountDialog(rows: EncodingFixRow[] = ROWS, field: 'title' | null = 'title') {
  const tags = fakeTags([], rows)
  let done = 0
  const props = $state({
    state: asTags(tags),
    runScoped: fakeRunScoped(),
    scopeKey: 'A',
    field,
    onDone: () => {
      done += 1
    },
  })
  const mounted = await mountInto(EncodingFixDialog, props)
  cleanup = mounted.cleanup
  await settle()
  return { root: mounted.root, tags, props, done: () => done }
}

const boxes = (root: HTMLElement) => [...root.querySelectorAll<HTMLInputElement>('tbody input[type="checkbox"]')]

describe('EncodingFixDialog', () => {
  it('opens with a preview of the scope’s changes', async () => {
    const { root, tags } = await mountDialog()
    expect(tags.previewCzechEncoding).toHaveBeenCalledTimes(1)
    expect(tags.previewCzechEncoding.mock.calls[0]?.[1]).toEqual(SCOPE)
    const header = [...root.querySelectorAll('thead th')].map((th) => th.textContent.trim())
    expect(header.slice(1)).toEqual(['File', 'Field', 'Now', 'Fixed'])
    const cells = [...root.querySelectorAll('tbody tr')].map((tr) =>
      [...tr.querySelectorAll('td')].slice(1).map((td) => td.textContent.trim()),
    )
    expect(cells).toEqual([
      ['01.mp3', 'Title', 'Uèeò', 'Učeň'],
      ['02.mp3', 'Title', 'Èas', 'Čas'],
    ])
  })

  it('ticks only the rows the backend says are sure, and Fix sends exactly those with the previewed scope', async () => {
    const { root, tags, done } = await mountDialog()
    expect(boxes(root).map((box) => box.checked)).toEqual([true, false])
    buttonNamed(root, 'Fix').click()
    await settle()
    const [tool, scope] = tags.textTool.mock.calls[0] ?? []
    expect(tool).toMatchObject({
      kind: 'fixCzechEncoding',
      only: [{ path: '/b/01.mp3', field: 'title', before: 'Uèeò' }],
    })
    expect((tool as { fields: string[] }).fields).toEqual(expect.arrayContaining(['title', 'album']))
    expect(scope).toEqual(SCOPE)
    expect(done()).toBe(1)
  })

  it('a row ticked by hand is sent too', async () => {
    const { root, tags } = await mountDialog()
    boxes(root)[1]?.click()
    await settle()
    buttonNamed(root, 'Fix').click()
    await settle()
    const tool = tags.textTool.mock.calls[0]?.[0]
    expect(tool).toMatchObject({ kind: 'fixCzechEncoding' })
    expect((tool as { only: unknown[] }).only).toHaveLength(2)
  })

  it('says so when nothing needs fixing, and Fix is disabled', async () => {
    const { root } = await mountDialog([])
    expect(root.textContent).toContain('Nothing to fix in these tracks.')
    expect(buttonNamed(root, 'Fix').disabled).toBe(true)
  })

  it('a scope change makes the preview stale and Fix asks for a new preview', async () => {
    const { root, tags, props } = await mountDialog()
    expect(buttonNamed(root, 'Fix').disabled).toBe(false)
    props.scopeKey = 'B'
    await settle()
    expect(buttonNamed(root, 'Fix').disabled).toBe(true)
    buttonNamed(root, 'Preview again').click()
    await settle()
    expect(tags.previewCzechEncoding).toHaveBeenCalledTimes(2)
    expect(buttonNamed(root, 'Fix').disabled).toBe(false)
  })

  it('offers the field the user was on next to all text fields', async () => {
    const { root } = await mountDialog()
    expect(root.textContent).toContain('All text fields')
  })
})
