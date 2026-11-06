/**
 * Tests for the bridge that stores a pick from the file context menu's "Always open .{ext}
 * files with" submenu in `behavior.fileAssociations`.
 */
import { describe, it, expect, vi, beforeEach, type Mock } from 'vitest'

interface Picked {
  extension: string
  appChoice: string | null
}

const settings = vi.hoisted<{ stored: Record<string, string>; setSetting: Mock }>(() => ({
  stored: {},
  setSetting: vi.fn(),
}))
vi.mock('#lib/settings/index.js', () => ({
  getSetting: (id: string) => (id === 'behavior.fileAssociations' ? settings.stored : undefined),
  setSetting: settings.setSetting,
}))

let emitPicked: (payload: Picked) => void
const unlisten = vi.fn()
vi.mock('#lib/tauri-commands/index.js', () => ({
  onFileAssociationPicked: (handler: (payload: Picked) => void) => {
    emitPicked = handler
    return Promise.resolve(unlisten)
  },
}))

import { startFileAssociationBridge } from './file-association-bridge'

beforeEach(async () => {
  settings.setSetting.mockClear()
  settings.stored = { epub: 'com.reader' }
  await startFileAssociationBridge()
})

describe('the file association bridge', () => {
  it('stores a picked app for the extension in a new object', () => {
    const before = settings.stored
    emitPicked({ extension: 'pdf', appChoice: '/Applications/Skim.app' })
    expect(settings.setSetting).toHaveBeenCalledWith('behavior.fileAssociations', {
      epub: 'com.reader',
      pdf: '/Applications/Skim.app',
    })
    expect(settings.setSetting.mock.calls[0][1]).not.toBe(before)
    expect(before).toEqual({ epub: 'com.reader' })
  })

  it('drops the rule for "Use the macOS default"', () => {
    emitPicked({ extension: 'epub', appChoice: null })
    expect(settings.setSetting).toHaveBeenCalledWith('behavior.fileAssociations', {})
  })

  it('writes nothing when there is no rule to drop', () => {
    emitPicked({ extension: 'txt', appChoice: null })
    expect(settings.setSetting).not.toHaveBeenCalled()
  })

  it('ignores an extension it cannot store', () => {
    emitPicked({ extension: '  ', appChoice: '/Applications/Skim.app' })
    expect(settings.setSetting).not.toHaveBeenCalled()
  })
})
