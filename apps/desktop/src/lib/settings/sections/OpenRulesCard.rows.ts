/**
 * The searchable non-setting row of `OpenRulesCard.svelte`, the "Open rules" card in
 * Behavior › Navigation & file ops.
 *
 * Declaration only: it makes the card findable and never decides what renders. The
 * card gates itself on `shouldShow(id)` with this id. Its setting
 * (`behavior.fileAssociations`) is hidden from search, so this row is the way in.
 * macOS-only, like the card.
 */

import type { SearchableRow } from '../types'

export const openRulesRows: SearchableRow[] = [
  {
    id: 'row:behavior.fileAssociations',
    section: ['Behavior', 'Navigation & file ops'],
    labelKey: 'settings.openRules.label',
    cardKey: 'settings.navigationAndFileOps.card.openRules',
    keywordsKey: 'settings.openRules.keywords',
    terms: ['pdf', 'preview'],
    needsCapability: 'getInfo',
  },
]
