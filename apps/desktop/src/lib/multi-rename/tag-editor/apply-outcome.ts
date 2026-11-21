/**
 * What a tag write did, in the terms the Apply panel shows: merged across "Write anyway", whose request re-sends
 * only the files that would lose data. Pure.
 */

import type { MessageKey } from '#lib/intl/keys.gen.js'
import { formatInteger } from '#lib/intl/number-format.js'
import type { ContentKind, FailedRow, TagError, WouldDropRow } from '#lib/ipc/bindings.js'
import type { ApplyRequest, FileChangeView, TagApplyReport, TagEditorView } from '#lib/tauri-commands/index.js'
import type { TagStateError } from './tag-editor-state.svelte'

export interface ApplyOutcome {
  written: number
  /** Of the files written, how many had a damaged cover marker that the write repaired by itself. */
  repairedCovers: number
  /** Not written, with why. */
  failed: FailedRow[]
  /** Not written: the file changed on disk since it was read. */
  changedOnDisk: string[]
  /** Not written: the user chose "Skip these files". */
  skipped: WouldDropRow[]
  /** Some files were written without their old tags kept: that part can't be undone. */
  undoUnavailable: boolean
  /** Side files written beside the book (`reader.txt`, `desc.txt`), by path. */
  sideFilesWritten: string[]
  /** Side files left as they were: one that says something else the list didn't show, or one that couldn't be written. */
  sideFilesNotWritten: string[]
}

/** How many files a press wrote, side files too, and how many it left unwritten (skips included). */
export function countsOf(outcome: ApplyOutcome): { written: number; notWritten: number } {
  return {
    written: outcome.written + outcome.sideFilesWritten.length,
    notWritten:
      outcome.failed.length +
      outcome.changedOnDisk.length +
      outcome.skipped.length +
      outcome.sideFilesNotWritten.length,
  }
}

/** "Write anyway": frame loss allowed for the would-drop files, every other path skipped so nothing else is written. */
export function writeAnywayRequest(
  kind: ContentKind,
  wouldDrop: readonly WouldDropRow[],
  allPaths: readonly string[],
  allowRemovals: readonly string[] = [],
): ApplyRequest {
  const dropping = new Set(wouldDrop.map((row) => row.path))
  const skip = [...new Set(allPaths)].filter((path) => !dropping.has(path))
  return { kind, allowFrameLoss: true, skip, allowRemovals: [...allowRemovals] }
}

/**
 * The files whose kind removals a change list showed (an MP3's conductor under Audiobook, or "couldn't check"): the
 * only ones a write from that list may take a field from (`ApplyRequest.allowRemovals`).
 */
export function removalsShown(changes: readonly FileChangeView[]): string[] {
  return changes.filter((change) => change.removes.length > 0 || change.removesUnknown).map((change) => change.path)
}

/**
 * "Write anyway" after `last` asked: every path the write knows (the view's tracks and the report's) is skipped but
 * the would-drop ones. Shared by the Write dialog and ⌘⏎'s write, so both write exactly the same.
 */
export function writeAnywayAfter(
  kind: ContentKind,
  last: TagApplyReport,
  view: TagEditorView | null,
  allowRemovals: readonly string[] = [],
): ApplyRequest {
  const known = [
    ...(view?.tracks.map((track) => track.path) ?? []),
    ...last.written,
    ...last.failed.map((row) => row.path),
    ...last.changedOnDisk,
    ...last.wouldDrop.map((row) => row.path),
    ...last.wouldRemove.map((row) => row.path),
  ]
  return writeAnywayRequest(kind, last.wouldDrop, known, allowRemovals)
}

/**
 * The status line's words when ⌘⏎ opened the list first: the kind would remove a tag (named with `kindLabel`), else a
 * side file beside the book says something else.
 */
export function reviewFirstPart(
  res: { removing: number; replacing: number },
  kindLabel: string,
): { key: MessageKey; params: Record<string, string | number> } {
  return res.removing > 0
    ? {
        key: 'multiRename.tags.write.reviewRemovals',
        params: { count: res.removing, countText: formatInteger(res.removing), kind: kindLabel },
      }
    : {
        key: 'multiRename.tags.write.reviewSideFiles',
        params: { count: res.replacing, countText: formatInteger(res.replacing) },
      }
}

/**
 * Why a write (or its change list) was refused, worded, when no earlier apply of the press wrote: `noneWritten` when
 * the refusal came before any file was touched; another (a task that died) may come after some were.
 */
export function refusalOf(why: TagStateError['kind']): { noneWritten: boolean; reason: MessageKey } {
  switch (why) {
    case 'undo':
    case 'noAppDataDir':
      return { noneWritten: true, reason: 'multiRename.tags.undoStoreUnavailable' }
    case 'readOnly':
      return { noneWritten: true, reason: 'multiRename.tags.readOnly' }
    case 'noSession':
    case 'notOpen':
      return { noneWritten: true, reason: 'multiRename.tags.write.sessionGone' }
    default:
      return { noneWritten: false, reason: 'multiRename.tags.write.stopped' }
  }
}

type FileStatus =
  | { kind: 'written' }
  | { kind: 'failed'; row: FailedRow }
  | { kind: 'changedOnDisk' }
  | { kind: 'wouldDrop'; row: WouldDropRow }
  | { kind: 'sideWritten' }
  | { kind: 'sideNotWritten' }

/** Each path's status in one report. */
function statusesOf(report: TagApplyReport): [string, FileStatus][] {
  return [
    ...report.written.map((path): [string, FileStatus] => [path, { kind: 'written' }]),
    ...report.failed.map((row): [string, FileStatus] => [row.path, { kind: 'failed', row }]),
    ...report.changedOnDisk.map((path): [string, FileStatus] => [path, { kind: 'changedOnDisk' }]),
    ...report.wouldDrop.map((row): [string, FileStatus] => [row.path, { kind: 'wouldDrop', row }]),
    ...report.sideFilesWritten.map((path): [string, FileStatus] => [path, { kind: 'sideWritten' }]),
    ...[...report.sideFilesHeld, ...report.sideFilesFailed].map((path): [string, FileStatus] => [
      path,
      { kind: 'sideNotWritten' },
    ]),
  ]
}

/**
 * The outcome of one "Write tags" press: every apply it made, in order (the first, then "Write anyway" or a write
 * after the changes were listed again). Each file counts once, by its latest status; one still left as would-drop
 * was skipped (by the user, or because "Write anyway" was refused).
 */
export function outcomeOf(reports: readonly TagApplyReport[]): ApplyOutcome {
  const latest = new Map<string, FileStatus>(reports.flatMap(statusesOf))
  const outcome: ApplyOutcome = {
    written: 0,
    repairedCovers: 0,
    failed: [],
    changedOnDisk: [],
    skipped: [],
    undoUnavailable: reports.some((report) => report.undoUnavailable),
    sideFilesWritten: [],
    sideFilesNotWritten: [],
  }
  const repaired = new Set(reports.flatMap((report) => report.repairedCovers))
  for (const [path, status] of latest) {
    if (status.kind === 'written') {
      outcome.written += 1
      if (repaired.has(path)) outcome.repairedCovers += 1
    } else if (status.kind === 'failed') outcome.failed.push(status.row)
    else if (status.kind === 'changedOnDisk') outcome.changedOnDisk.push(path)
    else if (status.kind === 'sideWritten') outcome.sideFilesWritten.push(path)
    else if (status.kind === 'sideNotWritten') outcome.sideFilesNotWritten.push(path)
    else outcome.skipped.push(status.row)
  }
  return outcome
}

const FAILURE_KEYS: Readonly<Record<TagError['type'], MessageKey>> = {
  notSupported: 'multiRename.tags.write.error.notSupported',
  io: 'multiRename.tags.write.error.io',
  parse: 'multiRename.tags.write.error.parse',
  write: 'multiRename.tags.write.error.write',
  badDate: 'multiRename.tags.write.error.badDate',
  wouldDrop: 'multiRename.tags.write.error.wouldDrop',
  unwritableExtra: 'multiRename.tags.write.error.unwritableExtra',
  damagedCoverMarker: 'multiRename.tags.write.error.damagedCover',
}

/** The same reasons with the library's own message, for a failure the app has no plain wording for. */
const DETAIL_KEYS: Readonly<Partial<Record<TagError['type'], MessageKey>>> = {
  io: 'multiRename.tags.write.error.ioDetail',
  parse: 'multiRename.tags.write.error.parseDetail',
  write: 'multiRename.tags.write.error.writeDetail',
}

/**
 * Why a file wasn't written, by the error's kind. A kind the app can word plainly (a damaged cover marker, a bad date)
 * gets its own sentence; an unknown one (a parse, write, or I/O failure) shows the library's raw message after it.
 */
export function failureKey(error: TagError): MessageKey {
  if (error.type === 'write' && isCoverFormatRefusal(error.data)) return 'multiRename.tags.write.error.coverFormat'
  if (error.type === 'damagedCoverMarker' && !error.data.repairable)
    return 'multiRename.tags.write.error.damagedCoverUnclear'
  if (detailOf(error) !== null) return DETAIL_KEYS[error.type] ?? FAILURE_KEYS[error.type]
  return FAILURE_KEYS[error.type]
}

/** The writer's refusal of a cover type an MP4 can't hold (`cmdr-tags` `write_ilst`: "an MP4 cover can't be image/webp"). */
function isCoverFormatRefusal(detail: string): boolean {
  return /^an MP4 cover can't be /.test(detail.trim())
}

/** The library's own message of a parse, write, or I/O failure; `null` when it has none or the kind carries none. */
function detailOf(error: TagError): string | null {
  const text = error.type === 'parse' || error.type === 'write' ? error.data : error.type === 'io' ? error.data[1] : ''
  return text.trim() === '' ? null : text
}

/** What `failureKey`'s message names: a bad date shows the date, so the user knows what to correct; others their message. */
export function failureParams(error: TagError): Record<string, string> {
  if (error.type === 'badDate') return { date: error.data }
  const detail = detailOf(error)
  return detail === null ? {} : { detail }
}

/** Files not written for one and the same reason (the same worded sentence). */
export interface FailureGroup {
  key: MessageKey
  params: Record<string, string>
  rows: FailedRow[]
}

/** The failed files grouped by identical reason, in the order each reason first appeared. */
export function groupFailures(failed: readonly FailedRow[]): FailureGroup[] {
  const groups = new Map<string, FailureGroup>()
  for (const row of failed) {
    const key = failureKey(row.error)
    const params = failureParams(row.error)
    const id = JSON.stringify([key, params])
    const group = groups.get(id)
    if (group) group.rows.push(row)
    else groups.set(id, { key, params, rows: [row] })
  }
  return [...groups.values()]
}

/** The files a "Repair cover marker" can fix: refused for a damaged marker on pictures that are clearly JPEG or PNG. */
export function repairablePaths(failed: readonly FailedRow[]): string[] {
  return failed
    .filter((row) => row.error.type === 'damagedCoverMarker' && row.error.data.repairable)
    .map((row) => row.path)
}

export function fileNameOf(path: string): string {
  return path.slice(path.lastIndexOf('/') + 1)
}
