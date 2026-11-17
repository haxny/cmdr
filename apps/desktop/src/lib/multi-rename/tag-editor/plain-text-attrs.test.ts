/** Every free-text field that takes tag text or a pattern turns off the OS's text rewriting. */
import { describe, expect, it } from 'vitest'
import { PLAIN_TEXT_ATTRS } from './plain-text-attrs'
import formatPanel from './FormatPanel.svelte?raw'
import namePatternPanel from './NamePatternPanel.svelte?raw'
import replacePanel from './ReplacePanel.svelte?raw'
import trackFilterBar from './TrackFilterBar.svelte?raw'

describe('PLAIN_TEXT_ATTRS', () => {
  it('turns off capitalise, correct, spellcheck, and suggestions', () => {
    expect(PLAIN_TEXT_ATTRS).toEqual({
      autocapitalize: 'off',
      autocorrect: 'off',
      spellcheck: false,
      writingsuggestions: 'false',
    })
  })

  it.each([
    ['FormatPanel', formatPanel, 1],
    ['NamePatternPanel', namePatternPanel, 1],
    ['ReplacePanel', replacePanel, 3],
    ['TrackFilterBar', trackFilterBar, 1],
  ])('%s spreads them on its text fields', (_name, source, count) => {
    expect(source.split('{...PLAIN_TEXT_ATTRS}').length - 1).toBe(count)
  })
})
