/**
 * Pure helpers for the Open rules card, kept beside `OpenRulesCard.svelte` so the
 * list rules are testable without a DOM.
 *
 * A rule's app is a bundle id or an absolute `.app` path (the format of
 * `behavior.textEditorApp`). The card never asks the backend which apps can open a
 * type: a rule's menu holds the stored app and "Choose an app…", and a pick comes
 * from the macOS app picker, so the label comes from the choice itself.
 */

import { CHOOSE_APP_VALUE, type AppChoiceOption } from './app-choice-options'

/** One rule as the card lists it. */
export interface RuleEntry {
  extension: string
  appChoice: string
}

/**
 * What to call a stored app: a `.app` path reads as the app's folder name without
 * `.app`, a bundle id as itself.
 * @param choice - The stored value.
 */
export function appChoiceLabel(choice: string): string {
  if (!choice.startsWith('/')) return choice
  const folder = choice.replace(/\/+$/, '').split('/').pop() ?? choice
  return folder.replace(/\.app$/i, '')
}

/**
 * The dropdown rows: the stored app (when there is one), then "Choose an app…".
 * @param choice - The stored value, '' for none yet.
 * @param chooseApp - The resolved "Choose an app…" label.
 */
export function ruleAppItems(choice: string, chooseApp: string): AppChoiceOption[] {
  const picker = { value: CHOOSE_APP_VALUE, label: chooseApp }
  return choice === '' ? [picker] : [{ value: choice, label: appChoiceLabel(choice) }, picker]
}

/**
 * The rules ordered by extension. Returns new objects and leaves `rules` alone.
 * @param rules - The `behavior.fileAssociations` map.
 */
export function sortedRules(rules: Readonly<Record<string, string>>): RuleEntry[] {
  return Object.entries(rules)
    .map(([extension, appChoice]) => ({ extension, appChoice }))
    .sort((a, b) => (a.extension < b.extension ? -1 : a.extension > b.extension ? 1 : 0))
}
