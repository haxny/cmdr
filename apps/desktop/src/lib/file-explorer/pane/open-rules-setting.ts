/**
 * The live `behavior.fileAssociations` setting, read where a decision is made: Enter
 * (`entry-activation.ts`), and the file context menu, which marks the pinned app.
 */

import { getSetting } from '#lib/settings/index.js'
import { lastExtensionRuleApp } from './open-rules'

/** The stored open rules, or none when the setting holds something unexpected. */
export function openRulesNow(): Readonly<Record<string, string>> {
  const rules: unknown = getSetting('behavior.fileAssociations')
  return typeof rules === 'object' && rules !== null ? (rules as Record<string, string>) : {}
}

/** The app choice the file context menu marks for a right-click on `fileName`, or `null`. */
export function contextMenuRuleApp(fileName: string): string | null {
  return lastExtensionRuleApp(fileName, openRulesNow())
}
