/** The in-place editor over a pane row: Enter commits a change, an unchanged value sends nothing, click-away commits. */
import { afterEach, describe, expect, it, vi } from 'vitest'
import TagValueEditor from './TagValueEditor.svelte'
import editorSource from './TagValueEditor.svelte?raw'
import { leave, mountInto, press, typeInto } from './tag-cell.test-helper'

let cleanup: (() => void) | undefined
afterEach(() => {
  cleanup?.()
  cleanup = undefined
})

/** A row that refuses any text still holding `BLOCK` (as «multiple values» refuses its marker). */
const blockedHint = (text: string): string | null =>
  text.includes('BLOCK') ? `Delete BLOCK (${String(text.length)})` : null

async function mountEditor(value = 'Old') {
  const onCommit = vi.fn()
  const onClose = vi.fn()
  const mounted = await mountInto(TagValueEditor, { value, ariaLabel: 'Title', blockedHint, onCommit, onClose })
  cleanup = mounted.cleanup
  const input = mounted.root.querySelector<HTMLInputElement>('input')
  if (!input) throw new Error('no input')
  return { input, onCommit, onClose }
}

describe('TagValueEditor', () => {
  it('Tab commits like Enter and asks the pane for the next field; ⇧Tab for the previous one', async () => {
    const onCommit = vi.fn()
    const onClose = vi.fn()
    const onTab = vi.fn()
    const mounted = await mountInto(TagValueEditor, { value: 'Old', ariaLabel: 'Title', onCommit, onClose, onTab })
    cleanup = mounted.cleanup
    const input = mounted.root.querySelector('input')
    if (!input) throw new Error('no input')
    await typeInto(input, 'New')

    const tab = await press(input, 'Tab', { shiftKey: true })

    expect(tab.defaultPrevented).toBe(true)
    expect(onCommit).toHaveBeenCalledWith('New')
    expect(onClose).toHaveBeenCalledTimes(1)
    expect(onTab).toHaveBeenCalledWith(true)
  })

  it('Tab on a text that can’t be sent stays in the box with the hint and moves nowhere', async () => {
    const onTab = vi.fn()
    const onClose = vi.fn()
    const mounted = await mountInto(TagValueEditor, {
      value: 'BLOCK a',
      ariaLabel: 'Title',
      blockedHint,
      onCommit: vi.fn(),
      onClose,
      onTab,
    })
    cleanup = mounted.cleanup
    const input = mounted.root.querySelector('input')
    if (!input) throw new Error('no input')
    await typeInto(input, 'BLOCK ab')

    await press(input, 'Tab')

    expect(onTab).not.toHaveBeenCalled()
    expect(onClose).not.toHaveBeenCalled()
    expect(mounted.root.querySelector('.tag-value-hint')).not.toBeNull()
  })

  it('without onTab the key is left to the browser', async () => {
    const { input } = await mountEditor()
    const tab = await press(input, 'Tab')
    expect(tab.defaultPrevented).toBe(false)
  })

  it('turns off auto-capitalise, autocorrect, spellcheck, and suggestions on the one-line field', async () => {
    const { input } = await mountEditor()
    expect(input.getAttribute('autocapitalize')).toBe('off')
    expect(input.getAttribute('autocorrect')).toBe('off')
    expect(input.getAttribute('spellcheck')).toBe('false')
    expect(input.getAttribute('writingsuggestions')).toBe('false')
  })

  it('turns them off on the multi-line field too', async () => {
    const onCommit = vi.fn()
    const mounted = await mountInto(TagValueEditor, {
      value: 'a',
      ariaLabel: 'Comment',
      multiline: true,
      blockedHint,
      onCommit,
      onClose: vi.fn(),
    })
    cleanup = mounted.cleanup
    const area = mounted.root.querySelector('textarea')
    expect(area?.getAttribute('autocapitalize')).toBe('off')
    expect(area?.getAttribute('autocorrect')).toBe('off')
    expect(area?.getAttribute('spellcheck')).toBe('false')
    expect(area?.getAttribute('writingsuggestions')).toBe('false')
  })

  it('takes focus with its text selected', async () => {
    const { input } = await mountEditor()
    expect(document.activeElement).toBe(input)
    expect(input.selectionStart).toBe(0)
    expect(input.selectionEnd).toBe(3)
  })

  it('Enter on an unchanged value closes without sending', async () => {
    const { input, onCommit, onClose } = await mountEditor()
    await press(input, 'Enter')
    expect(onCommit).not.toHaveBeenCalled()
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('leaving the editor (a click elsewhere) commits the change once', async () => {
    const { input, onCommit, onClose } = await mountEditor()
    await typeInto(input, 'New')
    await leave(input)
    await press(input, 'Enter')
    expect(onCommit).toHaveBeenCalledTimes(1)
    expect(onCommit).toHaveBeenCalledWith('New')
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('the hint follows the typing: it updates while the text is still refused, and goes once it can be sent', async () => {
    const { input } = await mountEditor('BLOCK a; b')
    await typeInto(input, 'BLOCK a')
    await press(input, 'Enter')
    const hint = () => input.parentElement?.querySelector('.tag-value-hint')
    expect(hint()?.textContent).toBe('Delete BLOCK (7)')
    await typeInto(input, 'BLOCK ab')
    expect(hint()?.textContent).toBe('Delete BLOCK (8)')
    await typeInto(input, 'a')
    expect(hint()).toBeNull()
    expect(input.getAttribute('aria-describedby')).toBeNull()
  })

  it('a click away while the text is refused keeps the box, the typing and the hint, and sends nothing', async () => {
    const { input, onCommit, onClose } = await mountEditor('BLOCK a; b')
    await typeInto(input, 'BLOCK a')
    await leave(input)
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(onCommit).not.toHaveBeenCalled()
    expect(onClose).not.toHaveBeenCalled()
    expect(input.isConnected).toBe(true)
    expect(input.value).toBe('BLOCK a')
    expect(input.parentElement?.querySelector('.tag-value-hint')?.textContent).toBe('Delete BLOCK (7)')
    expect(document.activeElement).toBe(input)
    // Fixed, it goes as any edit does.
    await typeInto(input, 'a')
    await press(input, 'Enter')
    expect(onCommit).toHaveBeenCalledWith('a')
  })

  it('a click away from an untouched refused value closes without sending, as before', async () => {
    const { input, onCommit, onClose } = await mountEditor('BLOCK a; b')
    await leave(input)
    expect(onCommit).not.toHaveBeenCalled()
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('scrolls the hint into view when it appears, not only when the box opens', async () => {
    const scroll = vi.fn()
    const had = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'scrollIntoView')
    HTMLElement.prototype.scrollIntoView = scroll
    try {
      const { input } = await mountEditor('BLOCK a; b')
      const onOpen = scroll.mock.calls.length
      await typeInto(input, 'BLOCK a')
      await press(input, 'Enter')
      await new Promise((resolve) => setTimeout(resolve, 0))
      expect(scroll.mock.calls.length).toBeGreaterThan(onOpen)
      expect(scroll).toHaveBeenLastCalledWith({ block: 'nearest' })
    } finally {
      if (had) Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', had)
      else delete (HTMLElement.prototype as { scrollIntoView?: unknown }).scrollIntoView
    }
  })

  it('refused text never takes focus back from a dialog (its focus trap would fight it)', async () => {
    const { input, onClose } = await mountEditor('BLOCK a; b')
    await typeInto(input, 'BLOCK a')
    const dialog = document.createElement('div')
    dialog.setAttribute('role', 'dialog')
    const field = document.createElement('button')
    dialog.appendChild(field)
    document.body.appendChild(dialog)
    try {
      field.focus()
      input.dispatchEvent(new FocusEvent('blur', { relatedTarget: field }))
      await new Promise((resolve) => setTimeout(resolve, 0))
      expect(document.activeElement).toBe(field)
      expect(onClose).not.toHaveBeenCalled()
      expect(input.value).toBe('BLOCK a')
    } finally {
      dialog.remove()
    }
  })
})

describe('TagValueEditor seed', () => {
  it('starts with exactly the seed, caret at the end and nothing selected, and commits it on Enter', async () => {
    const onCommit = vi.fn()
    const mounted = await mountInto(TagValueEditor, {
      value: 'Old',
      seed: 'H',
      ariaLabel: 'Title',
      onCommit,
      onClose: vi.fn(),
    })
    cleanup = mounted.cleanup
    const input = mounted.root.querySelector<HTMLInputElement>('input')
    if (!input) throw new Error('no input')
    expect(input.value).toBe('H')
    expect(input.selectionStart).toBe(1)
    expect(input.selectionEnd).toBe(1)
    await press(input, 'Enter')
    expect(onCommit).toHaveBeenCalledWith('H')
  })
})

describe('TagValueEditor looks like the cell', () => {
  const style = editorSource.slice(editorSource.indexOf('<style>'))

  it('takes the cell box: the single line gets its height, the multiline starts at it and may grow', async () => {
    const place = { top: 50, left: 20, width: 120, height: 22 }
    const line = await mountInto(TagValueEditor, {
      value: 'a',
      ariaLabel: 'T',
      place,
      onCommit: vi.fn(),
      onClose: vi.fn(),
    })
    const frame = line.root.querySelector<HTMLElement>('.tag-value-frame')
    expect(frame?.style.top).toBe('50px')
    expect(frame?.style.left).toBe('20px')
    expect(frame?.style.width).toBe('120px')
    expect(line.root.querySelector<HTMLInputElement>('input')?.style.height).toBe('22px')
    line.cleanup()
    const multi = await mountInto(TagValueEditor, {
      value: 'a',
      ariaLabel: 'T',
      multiline: true,
      place,
      onCommit: vi.fn(),
      onClose: vi.fn(),
    })
    cleanup = multi.cleanup
    const area = multi.root.querySelector<HTMLTextAreaElement>('textarea')
    expect(area?.style.minHeight).toBe('22px')
    expect(area?.style.height).toBe('')
    expect(area?.classList.contains('tag-value-editor')).toBe(true)
  })

  it('inherits the cell text and adds no border width or inline padding that would shift it', () => {
    const rule = /\.tag-value-editor \{[^}]*\}/.exec(style)?.[0] ?? ''
    expect(rule).toContain('font: inherit')
    expect(rule).toContain('letter-spacing: inherit')
    expect(rule).toContain('border: 0')
    expect(rule).toMatch(/padding: 0\.2em 0;/)
    expect(rule).not.toMatch(/border: [1-9]/)
    // A box a pane sizes too thin (an empty cell) still leaves a full line of text visible.
    expect(rule).toMatch(/min-height: calc\(1\.2em \+ 0\.4em\);/)
    expect(rule).toContain('color: var(--color-text-primary)')
    expect(rule).toContain('background: var(--color-bg-primary)')
  })

  it('shows focus as the accent glow inside the cell, calmed by reduced motion', () => {
    expect(style).toMatch(/box-shadow: inset [^;]*var\(--color-accent\)/)
    expect(style).toMatch(/aria-invalid='true'\] \{[^}]*var\(--color-error\)/)
    const media = style.indexOf('@media (prefers-reduced-motion: no-preference)')
    expect(media).toBeGreaterThan(-1)
    expect(style.indexOf('animation:')).toBeGreaterThan(media)
  })

  describe('the large panel (a value too long for its cell)', () => {
    async function mountLarge(multiline: boolean, value = 'Long text '.repeat(40)) {
      const onCommit = vi.fn()
      const onClose = vi.fn()
      const mounted = await mountInto(TagValueEditor, {
        value,
        ariaLabel: 'Comment',
        multiline,
        large: true,
        place: { top: 10, left: 5, width: 200, height: 20 },
        onCommit,
        onClose,
      })
      cleanup = mounted.cleanup
      const area = mounted.root.querySelector<HTMLTextAreaElement>('textarea')
      if (!area) throw new Error('no textarea')
      return { mounted, area, onCommit, onClose }
    }

    it('shows the whole text in a wrapping textarea that is taller than the cell, and names its keys', async () => {
      const { mounted, area } = await mountLarge(true)
      expect(area.classList.contains('large')).toBe(true)
      expect(area.getAttribute('rows')).toBe('8')
      expect(area.style.minHeight).toBe('')
      expect(area.value).toBe('Long text '.repeat(40))
      const keys = mounted.root.querySelector('.tag-value-keys')
      // Vitest runs as Linux, so the per-OS keys line shows the Windows and Linux key name.
      expect(keys?.textContent).toContain('Alt+Enter')
      expect(area.getAttribute('aria-describedby')).toContain(keys?.id ?? 'missing')
      const rule =
        /\.tag-value-editor\.large \{[^}]*\}/.exec(editorSource.slice(editorSource.indexOf('<style>')))?.[0] ?? ''
      expect(rule).toContain('white-space: pre-wrap')
    })

    it('Enter saves, ⌥Enter adds a line in a Comment, Esc cancels', async () => {
      const { area, onCommit, onClose } = await mountLarge(true, 'abc')
      area.setSelectionRange(3, 3)
      await press(area, 'Enter', { altKey: true })
      expect(area.value).toBe('abc\n')
      expect(onCommit).not.toHaveBeenCalled()
      await press(area, 'Enter')
      expect(onCommit).toHaveBeenCalledWith('abc\n')
      expect(onClose).toHaveBeenCalledTimes(1)
    })

    it('a long one-line field never takes a line break: ⌥Enter does nothing, the keys line omits it', async () => {
      const { mounted, area } = await mountLarge(false, 'abc')
      area.setSelectionRange(3, 3)
      await press(area, 'Enter', { altKey: true })
      expect(area.value).toBe('abc')
      const oneLineKeys = mounted.root.querySelector('.tag-value-keys')?.textContent
      expect(oneLineKeys).not.toContain('⌥')
      expect(oneLineKeys).not.toContain('Alt+Enter')
    })

    it('Esc closes without sending', async () => {
      const { area, onCommit, onClose } = await mountLarge(true, 'abc')
      await typeInto(area, 'changed')
      await press(area, 'Escape')
      expect(onCommit).not.toHaveBeenCalled()
      expect(onClose).toHaveBeenCalledTimes(1)
    })
  })

  it('shows the hint under the box and follows the typing', async () => {
    const onCommit = vi.fn()
    const mounted = await mountInto(TagValueEditor, {
      value: 'A',
      ariaLabel: 'Composer',
      hintOf: (text: string) => (text.includes(';') ? '2 values: A · B' : 'Separate several values with ;'),
      onCommit,
      onClose: vi.fn(),
    })
    cleanup = mounted.cleanup
    const input = mounted.root.querySelector<HTMLInputElement>('input')
    if (!input) throw new Error('no input')
    const note = () => mounted.root.querySelector('.tag-value-note')
    expect(note()?.textContent).toBe('Separate several values with ;')
    await typeInto(input, 'A; B')
    expect(note()?.textContent).toBe('2 values: A · B')
    expect(input.getAttribute('aria-describedby')).toContain(note()?.id ?? 'missing')
  })
})

describe('TagValueEditor suggestions', () => {
  const known = ['Dominique Collignon-Maurin', 'Dora']
  const suggestions = (text: string): string[] => {
    const segment = (text.split(';').at(-1) ?? '').trim().toLowerCase()
    return segment === '' ? [] : known.filter((value) => value.toLowerCase().startsWith(segment))
  }
  const applySuggestion = ({ typed, value }: { typed: string; value: string }): string =>
    [...typed.split(/\s*;\s*/).slice(0, -1), value].join('; ')

  async function mountSuggesting(value = '') {
    const onCommit = vi.fn()
    const onClose = vi.fn()
    const mounted = await mountInto(TagValueEditor, {
      value,
      ariaLabel: 'Performer',
      suggestions,
      applySuggestion,
      onCommit,
      onClose,
    })
    cleanup = mounted.cleanup
    const input = mounted.root.querySelector<HTMLInputElement>('input')
    if (!input) throw new Error('no input')
    return { input, onCommit, onClose, root: mounted.root }
  }

  it('↓ highlights a suggestion and Enter takes it into the current segment', async () => {
    const { input, onCommit } = await mountSuggesting()
    await typeInto(input, 'Bernard Giraudeau; dom')
    expect(input.getAttribute('role')).toBe('combobox')
    expect(input.getAttribute('aria-expanded')).toBe('true')
    await press(input, 'ArrowDown')
    expect(input.getAttribute('aria-activedescendant')).not.toBeNull()
    await press(input, 'Enter')
    expect(onCommit).toHaveBeenCalledWith('Bernard Giraudeau; Dominique Collignon-Maurin')
  })

  it('Enter without a highlighted suggestion commits the typed text', async () => {
    const { input, onCommit } = await mountSuggesting()
    await typeInto(input, 'Do')
    await press(input, 'Enter')
    expect(onCommit).toHaveBeenCalledWith('Do')
  })

  it('Esc first closes the list, a second Esc cancels', async () => {
    const { input, onClose, root } = await mountSuggesting()
    await typeInto(input, 'Do')
    expect(root.querySelector('[role="listbox"]')).not.toBeNull()
    await press(input, 'Escape')
    expect(root.querySelector('[role="listbox"]')).toBeNull()
    expect(onClose).not.toHaveBeenCalled()
    await press(input, 'Escape')
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('Tab takes the highlighted suggestion without committing', async () => {
    const { input, onCommit, onClose } = await mountSuggesting()
    await typeInto(input, 'Do')
    await press(input, 'ArrowDown')
    await press(input, 'ArrowDown')
    await press(input, 'Tab')
    expect(input.value).toBe('Dora')
    expect(onCommit).not.toHaveBeenCalled()
    expect(onClose).not.toHaveBeenCalled()
  })

  it('shows no list and claims no ↓ when nothing fits', async () => {
    const { input, root } = await mountSuggesting()
    await typeInto(input, 'Zed')
    expect(root.querySelector('[role="listbox"]')).toBeNull()
    expect(input.getAttribute('aria-expanded')).toBe('false')
    const event = await press(input, 'ArrowDown')
    expect(event.defaultPrevented).toBe(false)
  })
})
