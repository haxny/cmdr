/**
 * The pure half of the shared-fields table: text typed into a field ⇄ the values the field holds, and a track's
 * length as text, and the «multiple values» box (marker + every value) and what typing in it means.
 *
 * ❗ A multi-value field whose single value contains ";" is split into two values when its row is committed again:
 * the text form can't tell the two apart. That is inherent to showing several values in one box. A ";" with any
 * spaces around it separates values ("A;B" is two); a comma never does (a name can hold one).
 */

import { tString } from '#lib/intl/messages.svelte.js'
import { formatInteger } from '#lib/intl/number-format.js'
import type { SharedValue, TagField, TrackRow, ValueCount } from '#lib/ipc/bindings.js'
import type { TagEdit } from '#lib/tauri-commands/index.js'
import type { TrackCell } from './typed-key'

/** What joins the values of a multi-value field in its text. */
export const MULTI_SEPARATOR = '; '

/** What separates values in typed or pasted text: a ";" with any spaces around it. */
export const MULTI_SPLIT = /\s*;\s*/

/** The fields that hold several values (the engine's `TagField::is_multi`). */
const MULTI_FIELDS: ReadonlySet<TagField> = new Set<TagField>([
  'artist',
  'albumArtist',
  'performer',
  'composer',
  'genre',
  'translator',
  'www',
])

/** Whether `field` holds several values, joined with "; " in its text. */
export function isMultiValueField(field: TagField): boolean {
  return MULTI_FIELDS.has(field)
}

/** Comment and Description are prose: a textarea, not a line. */
export function isMultiLineField(field: TagField): boolean {
  return field === 'comment' || field === 'description'
}

/**
 * The values `text` stands for. A multi-value field splits on ";" (`MULTI_SPLIT`), trims, drops empties and repeats each value; any other field keeps its
 * text as one value (trimmed, except the prose fields Comment and Description, which are kept as typed). Nothing left (blank text) is `[]`, which removes the field.
 */
/** What a Tracks pane cell shows for `track`: its Title, Disc or # as written. */
export function trackCellValue(track: TrackRow, cell: TrackCell): string {
  return (cell === 'title' ? track.title : cell === 'disc' ? track.disc : track.track) ?? ''
}

export function parseFieldText(field: TagField, text: string): string[] {
  if (text.trim() === '') return []
  if (isMultiLineField(field)) return [text]
  if (!MULTI_FIELDS.has(field)) return [text.trim()]
  return [...new Set(text.split(MULTI_SPLIT).filter((value) => value.trim() !== ''))].map((value) => value.trim())
}

/**
 * What the editor of a multi-value field says under its box: how many values the text holds and which, or, while
 * it holds one, how to add another. `null` for any other field.
 */
export function valueCountHint(field: TagField, text: string): string | null {
  if (!MULTI_FIELDS.has(field)) return null
  const values = parseFieldText(field, text)
  if (values.length < 2) return tString('multiRename.tags.editor.multiHint')
  return tString('multiRename.tags.editor.valueCount', {
    count: values.length,
    list: values.join(' · '),
  })
}

/** A shared value as text. `multiple` has no text of its own: the row's box holds `multipleText(choices)` instead. */
export function formatFieldValue(value: SharedValue): { text: string; multiple: boolean } {
  if (value === 'empty') return { text: '', multiple: false }
  if (value === 'multiple') return { text: '', multiple: true }
  return { text: value.same.join(MULTI_SEPARATOR), multiple: false }
}

/**
 * What the box of a «multiple values» row holds, as foobar2000 shows it: the marker, then every value the files
 * carry (flattened, each once, in the order of the counts) joined with "; ". `more` is how many values the list was
 * cut by (the view lists at most 50); a tail says so. The box keeps all of it; a long line is cut with … by the display
 * (CSS), never in the text.
 */
export function multipleText(choices: readonly ValueCount[], more = 0): string {
  const marker = tString('multiRename.tags.multipleValues')
  const values = [...new Set(choices.flatMap((choice) => choice.values))]
  const parts = more > 0 ? [...values, moreTail(more)] : values
  return parts.length === 0 ? marker : `${marker} ${parts.join(MULTI_SEPARATOR)}`
}

/** The tail that says the list was cut: «…and 10 more». While it is in the box the text isn't the whole list. */
function moreTail(more: number): string {
  return tString('multiRename.tags.choicesMore', { countText: formatInteger(more) })
}

/**
 * What the user typed into a shared row's box, as an edit. `null` when nothing is to be sent: the text is as it was
 * (`original`), the «multiple values» marker still starts it, or the «…and N more» tail (`more`) is still in it (the
 * per-file values stay). Without the marker, the
 * text is what every file gets (`setAll`), and an empty box clears the field, as Clear does.
 */
export function parseSharedEdit(field: TagField, original: string, typed: string, more = 0): TagEdit | null {
  if (typed === original || sharedEditBlock(typed, more) !== null) return null
  return { kind: 'setAll', field, values: parseFieldText(field, typed) }
}

/**
 * What keeps a typed shared row from being sent: the «multiple values» marker still starts it (`marker`), or the
 * «…and N more» tail of a cut list is still in it (`tail`; the text isn't every value, so it must not replace them).
 * `null` when nothing does.
 */
export function sharedEditBlock(typed: string, more = 0): 'marker' | 'tail' | null {
  if (typed.startsWith(tString('multiRename.tags.multipleValues'))) return 'marker'
  if (more > 0 && typed.includes(moreTail(more))) return 'tail'
  return null
}

/** What the editor says when Enter can't send the text (`sharedEditBlock`), or `null` when it can. */
export function sharedEditHint(typed: string, more = 0): string | null {
  switch (sharedEditBlock(typed, more)) {
    case 'marker':
      return tString('multiRename.tags.multipleValues.keepHint', { marker: tString('multiRename.tags.multipleValues') })
    case 'tail':
      return tString('multiRename.tags.multipleValues.tailHint', { tail: moreTail(more) })
    case null:
      return null
  }
}

/** A track length as `m:ss`, or `h:mm:ss` from an hour on; blank when the file has none. */
export function formatTrackLength(durationMs: number | null): string {
  if (durationMs === null) return ''
  const totalSeconds = Math.floor(durationMs / 1000)
  const hours = Math.floor(totalSeconds / 3600)
  const minutes = Math.floor((totalSeconds % 3600) / 60)
  const seconds = String(totalSeconds % 60).padStart(2, '0')
  return hours > 0 ? `${String(hours)}:${String(minutes).padStart(2, '0')}:${seconds}` : `${String(minutes)}:${seconds}`
}
