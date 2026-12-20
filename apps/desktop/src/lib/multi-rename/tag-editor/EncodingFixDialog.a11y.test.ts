/** Tier 3 a11y tests for `EncodingFixDialog.svelte`: with a preview, and with nothing to fix. */
import { afterEach, describe, it } from 'vitest'
import { tick } from 'svelte'
import type { EncodingFixRow } from '#lib/ipc/bindings.js'
import { expectNoA11yViolations } from '#lib/test-a11y.js'
import EncodingFixDialog from './EncodingFixDialog.svelte'
import { mountInto } from './tag-cell.test-helper'
import { asTags, fakeRunScoped, fakeTags } from './tag-tools-panel.test-helper'

let cleanup: (() => void) | undefined
afterEach(() => {
  cleanup?.()
  cleanup = undefined
  document.body.innerHTML = ''
})

const ROWS: EncodingFixRow[] = [
  { path: '/b/01.mp3', fileName: '01.mp3', field: 'title', before: 'Uèeò', after: 'Učeň', ticked: true },
  { path: '/b/02.mp3', fileName: '02.mp3', field: 'title', before: 'Èas', after: 'Čas', ticked: false },
]

async function mountDialog(rows: EncodingFixRow[]) {
  const mounted = await mountInto(EncodingFixDialog, {
    state: asTags(fakeTags([], rows)),
    runScoped: fakeRunScoped(),
    scopeKey: 'A',
    field: 'title' as const,
    onDone: () => {},
  })
  cleanup = mounted.cleanup
  await tick()
  await new Promise((resolve) => setTimeout(resolve, 0))
  await tick()
  return mounted.root
}

describe('EncodingFixDialog a11y', () => {
  it('a preview table with ticks has no violations', async () => {
    await expectNoA11yViolations(await mountDialog(ROWS))
  })

  it('nothing to fix has no violations', async () => {
    await expectNoA11yViolations(await mountDialog([]))
  })
})
