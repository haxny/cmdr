/**
 * The Tags window's settings (the fork's tag editor), data only. `advanced.ts` spreads this array
 * at the end of the Advanced section, so the three rows keep their place in the registry order.
 */

import type { SettingDefinitionSource } from '../types'

export const tagEditorSettings: SettingDefinitionSource[] = [
  {
    id: 'multiRename.tagEditor',
    section: ['Advanced'],
    cardKey: 'settings.advanced.card.multiRename',
    labelKey: 'settings.multiRename.tagEditor.label',
    descriptionKey: 'settings.multiRename.tagEditor.description',
    keywordsKey: 'settings.multiRename.tagEditor.keywords',
    type: 'boolean',
    // On in the haxny fork: the tag editor is why the fork exists.
    default: true,
    component: 'switch',
  },
  {
    id: 'multiRename.tagEditor.absSideFiles',
    section: ['Advanced'],
    cardKey: 'settings.advanced.card.multiRename',
    labelKey: 'settings.multiRename.tagEditor.absSideFiles.label',
    descriptionKey: 'settings.multiRename.tagEditor.absSideFiles.description',
    keywordsKey: 'settings.multiRename.tagEditor.absSideFiles.keywords',
    type: 'boolean',
    default: false,
    component: 'switch',
  },
  {
    // Internal (FE-owned): `'default'` or the bundle id of the app picked in the Tags window's "Open in" menu.
    id: 'multiRename.tagEditor.player',
    section: ['Advanced'],
    labelKey: 'settings.multiRename.tagEditor.player.label',
    descriptionKey: 'settings.multiRename.tagEditor.player.description',
    type: 'string',
    default: 'default',
    component: 'text-input',
    hidden: true,
  },
  {
    // What a finished answer does with its open tool groups. Pure frontend: the rail reads it
    // at each turn's end (`ask-cmdr-tool-groups.svelte.ts`). A reopened thread starts collapsed
    // either way, since "as you left it" has nothing to remember across a reload.
    id: 'askCmdr.toolGroupsOnAnswer',
    section: ['Advanced'],
    cardKey: 'settings.advanced.card.askCmdr',
    labelKey: 'settings.askCmdr.toolGroupsOnAnswer.label',
    descriptionKey: 'settings.askCmdr.toolGroupsOnAnswer.description',
    keywordsKey: 'settings.askCmdr.toolGroupsOnAnswer.keywords',
    terms: ['ask cmdr'],
    type: 'enum',
    default: 'collapse',
    component: 'radio',
    constraints: {
      options: [
        { value: 'collapse', labelKey: 'settings.askCmdr.toolGroupsOnAnswer.opt.collapse' },
        { value: 'keep', labelKey: 'settings.askCmdr.toolGroupsOnAnswer.opt.keep' },
      ],
    },
  },
]
