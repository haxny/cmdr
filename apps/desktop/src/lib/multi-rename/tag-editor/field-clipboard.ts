/**
 * ⌘C / ⌘X / ⌘V on a field (`TagsContent.clipboard`), the pure half: what a shared row copies, and the values pasted
 * text stands for in a field. Plain text only.
 */

import type { MessageKey } from '#lib/intl/keys.gen.js'
import type { PathValues, SharedRow, TagField } from '#lib/ipc/bindings.js'
import type { TagEdit } from '#lib/tauri-commands/index.js'
import { MULTI_SEPARATOR, isMultiLineField, isMultiValueField, parseFieldText } from './shared-field-input'

/**
 * What an Album row copies: its value as the row shows it, a «multiple values» row's distinct values without the
 * marker (or the «…and N more» tail), and an empty field as an empty string (so the old clipboard never stays).
 */
export function sharedCopyText(row: SharedRow): string {
  if (row.value === 'empty') return ''
  if (row.value === 'multiple')
    return [...new Set(row.choices.flatMap((choice) => choice.values))].join(MULTI_SEPARATOR)
  return row.value.same.join(MULTI_SEPARATOR)
}

/**
 * The values `text` from the clipboard stands for in `field`: one trailing line break dropped; Comment and
 * Description keep their lines; in any other field the lines are joined with "; " when it holds several values, else
 * the first line is taken. Then as typed (`parseFieldText`): blank text removes the field.
 */
export function pastedValues(field: TagField, text: string): string[] {
  const lines = text.replace(/\r\n?/g, '\n').replace(/\n$/, '')
  if (isMultiLineField(field)) return parseFieldText(field, lines)
  const split = lines.split('\n')
  return parseFieldText(field, isMultiValueField(field) ? split.join(MULTI_SEPARATOR) : (split[0] ?? ''))
}

/** The most a paste puts into Comment or Description, in UTF-8 bytes (64 KiB). A threshold, never shown as a size. */
export const PASTE_LIMIT_PROSE = 65_536
/** The most a paste puts into any other field, in UTF-8 bytes (4 KiB). */
export const PASTE_LIMIT_LINE = 4_096

/**
 * Why `text` from the clipboard isn't pasted into `field`, or `null` when it is: over the field's limit (64 KiB for
 * Comment and Description, 4 KiB for the rest), so a stray page of text never lands in every file. Nothing changes.
 */
export function pasteRefusal(field: TagField, text: string): MessageKey | null {
  const limit = isMultiLineField(field) ? PASTE_LIMIT_PROSE : PASTE_LIMIT_LINE
  return new TextEncoder().encode(text).length > limit ? 'multiRename.tags.clipboard.tooLong' : null
}

/** The last copy of a «multiple values» Album row: its text and each file's own values, as the clipboard got them. */
export interface FieldCopy {
  field: TagField
  text: string
  perFile: PathValues[]
}

/** One line per file in track order, a file's several values joined with "; ", a line break after each. */
export function perFileCopyText(perFile: readonly PathValues[]): string {
  return perFile.map((file) => file.values.join(MULTI_SEPARATOR) + '\n').join('')
}

const normalizeBreaks = (text: string): string => text.replace(/\r\n?/g, '\n')

/**
 * The edits that paste Cmdr's OWN copy back file by file, or `null` when this isn't that (no copy, or the clipboard
 * text differs from it, so it's foreign text and pastes as plain text). Only files in both the copy and `scope` get
 * values (each line through `parseFieldText`; a blank line clears the field); the rest keep theirs.
 */
export function perFilePaste(
  copy: FieldCopy | null,
  text: string,
  field: TagField,
  scope: readonly string[],
): TagEdit[] | null {
  if (copy === null || normalizeBreaks(text) !== normalizeBreaks(copy.text)) return null
  const wanted = new Set(scope)
  return copy.perFile
    .filter((file) => wanted.has(file.path))
    .map((file) => ({
      kind: 'setOne',
      path: file.path,
      field,
      values: parseFieldText(field, file.values.join(MULTI_SEPARATOR)),
    }))
}
