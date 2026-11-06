/**
 * Behavior tests for the "Open rules" card (Behavior › Navigation & file ops):
 * one row per pinned file type, Remove, and the Add footer.
 *
 * The app menus are driven the way `TextEditorSelect.svelte.test.ts` drives them:
 * click the trigger, then click the row by its `data-value`. The footer's app
 * comes from "Choose an app…" with the picker mocked.
 */

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, tick, unmount } from 'svelte'
import OpenRulesCard from './OpenRulesCard.svelte'
import { CHOOSE_APP_VALUE } from './app-choice-options'

const RULES_ID = 'behavior.fileAssociations'
const PDFCRAFT = '/Applications/PDFCraft.app'
const PREVIEW = 'com.apple.Preview'

const settingsMap: Record<string, unknown> = {}
const setSetting = vi.fn((id: string, value: unknown) => {
  settingsMap[id] = value
  return Promise.resolve()
})

vi.mock('#lib/settings/index.js', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  getSetting: (id: string) => settingsMap[id],
  setSetting: (id: string, value: unknown) => setSetting(id, value),
  onSpecificSettingChange: () => () => {},
}))

const isMacOS = vi.hoisted(() => vi.fn(() => true))
vi.mock('#lib/shortcuts/key-capture.js', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  isMacOS: () => isMacOS(),
}))

const openAppPicker = vi.hoisted(() => vi.fn())
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: openAppPicker }))

let mounted: { target: HTMLElement; instance: ReturnType<typeof mount> } | undefined

async function mountCard(searchQuery = ''): Promise<HTMLElement> {
  const target = document.createElement('div')
  document.body.appendChild(target)
  mounted = { target, instance: mount(OpenRulesCard, { target, props: { searchQuery } }) }
  await tick()
  await tick()
  return target
}

function ruleRows(target: HTMLElement): HTMLElement[] {
  return Array.from(target.querySelectorAll<HTMLElement>('[data-test="open-rule"]'))
}

function extensionOf(row: HTMLElement): string {
  return row.querySelector('.rule-extension')?.textContent.trim() ?? ''
}

function buttonNamed(root: HTMLElement, name: RegExp): HTMLButtonElement {
  const found = Array.from(root.querySelectorAll<HTMLButtonElement>('button')).find(
    (b) => name.test(b.getAttribute('aria-label') ?? '') || name.test(b.textContent),
  )
  if (!found) throw new Error(`No button matching ${name.toString()}`)
  return found
}

async function type(target: HTMLElement, text: string): Promise<void> {
  const input = target.querySelector<HTMLInputElement>('.add-rule input')
  if (!input) throw new Error('No extension input')
  input.value = text
  input.dispatchEvent(new Event('input', { bubbles: true }))
  await tick()
}

/** Picks an app in the footer through "Choose an app…". */
async function pickFooterApp(target: HTMLElement, path: string): Promise<void> {
  openAppPicker.mockResolvedValueOnce(path)
  const trigger = target.querySelector<HTMLButtonElement>('.add-rule .select-trigger')
  trigger?.click()
  await tick()
  // Every row's menu is in the document, so scope to the one this trigger controls.
  const menu = document.getElementById(trigger?.getAttribute('aria-controls') ?? '')
  Array.from(menu?.querySelectorAll<HTMLElement>('[data-part="item"]') ?? [])
    .find((el) => el.getAttribute('data-value') === CHOOSE_APP_VALUE)
    ?.click()
  await tick()
  await tick()
}

beforeEach(() => {
  settingsMap[RULES_ID] = { pdf: PREVIEW, epub: PDFCRAFT, 'tar.gz': PREVIEW }
  setSetting.mockClear()
  openAppPicker.mockReset()
  isMacOS.mockReturnValue(true)
})

afterEach(() => {
  if (mounted) {
    void unmount(mounted.instance)
    mounted.target.remove()
    mounted = undefined
  }
  document.body.innerHTML = ''
})

describe('OpenRulesCard', () => {
  it('shows one row per rule, sorted by extension', async () => {
    const target = await mountCard()
    expect(ruleRows(target).map(extensionOf)).toEqual(['.epub', '.pdf', '.tar.gz'])
  })

  it('names each rule app from its stored choice', async () => {
    const target = await mountCard()
    expect(ruleRows(target)[0].querySelector('.select-value')?.textContent.trim()).toBe('PDFCraft')
  })

  it('removes only the rule whose Remove was pressed, without touching the old object', async () => {
    const before = settingsMap[RULES_ID]
    const target = await mountCard()
    buttonNamed(ruleRows(target)[1], /remove/i).click()
    await tick()

    expect(setSetting).toHaveBeenCalledTimes(1)
    expect(setSetting).toHaveBeenCalledWith(RULES_ID, { epub: PDFCRAFT, 'tar.gz': PREVIEW })
    expect(before).toEqual({ pdf: PREVIEW, epub: PDFCRAFT, 'tar.gz': PREVIEW })
  })

  it('adds a rule under the normalized extension', async () => {
    const target = await mountCard()
    await type(target, 'PDF2')
    await pickFooterApp(target, PDFCRAFT)
    buttonNamed(target.querySelector<HTMLElement>('.add-rule') ?? target, /^add$/i).click()
    await tick()

    expect(setSetting).toHaveBeenLastCalledWith(RULES_ID, {
      pdf: PREVIEW,
      epub: PDFCRAFT,
      'tar.gz': PREVIEW,
      pdf2: PDFCRAFT,
    })
  })

  it('replaces the app of an extension that already has a rule', async () => {
    const target = await mountCard()
    await type(target, '.PDF')
    await pickFooterApp(target, PDFCRAFT)
    buttonNamed(target.querySelector<HTMLElement>('.add-rule') ?? target, /^add$/i).click()
    await tick()

    expect(setSetting).toHaveBeenLastCalledWith(RULES_ID, { pdf: PDFCRAFT, epub: PDFCRAFT, 'tar.gz': PREVIEW })
  })

  it('shows a hint and stores nothing for an unusable extension', async () => {
    const target = await mountCard()
    await type(target, 'not an extension')
    await pickFooterApp(target, PDFCRAFT)
    buttonNamed(target.querySelector<HTMLElement>('.add-rule') ?? target, /^add$/i).click()
    await tick()

    expect(setSetting).not.toHaveBeenCalled()
    expect(target.querySelector('.add-hint')?.textContent).toMatch(/file type/i)
  })

  it('shows a hint and stores nothing when no app is picked yet', async () => {
    const target = await mountCard()
    await type(target, 'pdf')
    buttonNamed(target.querySelector<HTMLElement>('.add-rule') ?? target, /^add$/i).click()
    await tick()

    expect(setSetting).not.toHaveBeenCalled()
    expect(target.querySelector('.add-hint')?.textContent).toMatch(/app/i)
  })

  it('renders nothing off macOS', async () => {
    isMacOS.mockReturnValue(false)
    const target = await mountCard()
    expect(target.querySelector('[data-test="open-rules-card"]')).toBeNull()
  })

  it('stays out of a search that does not match it', async () => {
    const target = await mountCard('zzzz-no-such-setting')
    expect(target.querySelector('[data-test="open-rules-card"]')).toBeNull()
  })
})
