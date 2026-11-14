/** Tier 3 a11y tests for `TagValueEditor.svelte`: a line, and a multiline value flagged invalid. */
import { afterEach, describe, it } from 'vitest'
import { expectNoA11yViolations } from '#lib/test-a11y.js'
import TagValueEditor from './TagValueEditor.svelte'
import { mountInto } from './tag-cell.test-helper'

let cleanup: (() => void) | undefined
afterEach(() => {
  cleanup?.()
  cleanup = undefined
})

describe('TagValueEditor a11y', () => {
  it('a single line has no violations', async () => {
    const mounted = await mountInto(TagValueEditor, {
      value: 'Dracula',
      ariaLabel: 'Album for all files',
      onCommit: () => {},
      onClose: () => {},
    })
    cleanup = mounted.cleanup
    await expectNoA11yViolations(mounted.root)
  })

  it('a multi-value box with its value count line has no violations', async () => {
    const mounted = await mountInto(TagValueEditor, {
      value: 'A; B',
      ariaLabel: 'Composer for all files',
      hintOf: () => '2 values: A · B',
      onCommit: () => {},
      onClose: () => {},
    })
    cleanup = mounted.cleanup
    await expectNoA11yViolations(mounted.root)
  })

  it('a multiline invalid value has no violations', async () => {
    const mounted = await mountInto(TagValueEditor, {
      value: 'Line one',
      ariaLabel: 'Comment for all files',
      multiline: true,
      invalid: true,
      onCommit: () => {},
      onClose: () => {},
    })
    cleanup = mounted.cleanup
    await expectNoA11yViolations(mounted.root)
  })

  it('the large panel for a long Comment, with its keys named, has no violations', async () => {
    const mounted = await mountInto(TagValueEditor, {
      value: 'A long comment. '.repeat(30),
      ariaLabel: 'Comment for all files',
      multiline: true,
      large: true,
      onCommit: () => {},
      onClose: () => {},
    })
    cleanup = mounted.cleanup
    await expectNoA11yViolations(mounted.root)
  })

  it('the large panel for a long one-line value has no violations', async () => {
    const mounted = await mountInto(TagValueEditor, {
      value: 'A very long title '.repeat(20),
      ariaLabel: 'Title',
      large: true,
      onCommit: () => {},
      onClose: () => {},
    })
    cleanup = mounted.cleanup
    await expectNoA11yViolations(mounted.root)
  })

  it('with its list of earlier values open has no violations', async () => {
    const mounted = await mountInto(TagValueEditor, {
      value: 'Dom',
      ariaLabel: 'Performer for all files',
      suggestions: () => ['Dominique Collignon-Maurin', 'Dora'],
      onCommit: () => {},
      onClose: () => {},
    })
    cleanup = mounted.cleanup
    await expectNoA11yViolations(mounted.root)
  })
})
