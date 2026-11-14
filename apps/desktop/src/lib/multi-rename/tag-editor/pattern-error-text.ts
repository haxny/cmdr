/** The From file name panel's pattern errors, in words; an unknown field is named. */
import { tString } from '#lib/intl/messages.svelte.js'
import type { MessageKey } from '#lib/intl/keys.gen.js'
import type { PatternError } from '#lib/ipc/bindings.js'

/** A sample of the regular-expression mode, shown in the box's name and in the "no fields" error. */
export const REGEX_EXAMPLE = '(?<title>.+)'

/** The placeholders the panel lists, each with a sample of what it reads (the engine's `name_pattern.rs` names). */
export const NAME_PLACEHOLDERS: readonly { name: string; example: MessageKey }[] = [
  { name: '%track%', example: 'multiRename.tags.tools.name.placeholder.track' },
  { name: '%title%', example: 'multiRename.tags.tools.name.placeholder.title' },
  { name: '%artist%', example: 'multiRename.tags.tools.name.placeholder.artist' },
  { name: '%albumartist%', example: 'multiRename.tags.tools.name.placeholder.albumartist' },
  { name: '%album%', example: 'multiRename.tags.tools.name.placeholder.album' },
  { name: '%disc%', example: 'multiRename.tags.tools.name.placeholder.disc' },
  { name: '%performer%', example: 'multiRename.tags.tools.name.placeholder.performer' },
  { name: '%composer%', example: 'multiRename.tags.tools.name.placeholder.composer' },
  { name: '%year%', example: 'multiRename.tags.tools.name.placeholder.year' },
  { name: '%dummy%', example: 'multiRename.tags.tools.name.placeholder.dummy' },
]

export function patternErrorText(error: PatternError): string {
  switch (error.kind) {
    case 'badRegex':
      return tString('multiRename.tags.tools.name.badRegex')
    case 'unknownField':
      return tString('multiRename.tags.tools.name.unknownField', { name: error.name })
    case 'noFields':
      return tString('multiRename.tags.tools.name.noFields', { example: REGEX_EXAMPLE })
  }
}
