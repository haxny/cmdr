/**
 * The Tracks pane's columns and their widths. Disc, #, and Length have a fixed width (pixels once dragged); Title and
 * File flex and each is guaranteed a share of the pane (`FLEX_SHARE`), so both stay in view in a narrow window. A drag of
 * the Title / File boundary keeps the two as flex weights (the pixel widths measured when the drag began), so the pair
 * always fills the pane. Pure: the pane measures and persists (`app-status-tag-store.ts`, `tagTrackColumns`).
 */

export type ColumnKey = 'disc' | 'number' | 'title' | 'length' | 'file'
/** The user's dragged widths in px; a missing column keeps its default. Title and File come together or not at all. */
export type ColumnWidths = Partial<Record<ColumnKey, number>>
export type MeasuredColumns = Record<ColumnKey, number>

/** The share of the pane's width that Title and File are each guaranteed. */
export const FLEX_SHARE = 0.25
export const MIN_WIDTH: Record<ColumnKey, number> = { disc: 24, number: 24, title: 60, length: 40, file: 60 }
const MAX_FIXED_WIDTH = 200
const MAX_STORED_WIDTH = 4000

const COLUMN_KEYS: readonly ColumnKey[] = ['disc', 'number', 'title', 'length', 'file']
const DEFAULT_FIXED: Record<'disc' | 'number' | 'length', string> = {
  disc: 'calc(36px * var(--font-scale))',
  number: 'calc(32px * var(--font-scale))',
  length: 'calc(52px * var(--font-scale))',
}

const isFlex = (key: ColumnKey): key is 'title' | 'file' => key === 'title' || key === 'file'

/** The stored widths in `raw` that are usable; anything else is dropped, and a lone Title or File with it. */
export function parseColumnWidths(raw: unknown): ColumnWidths {
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return {}
  const source = raw as Record<string, unknown>
  const widths: ColumnWidths = {}
  for (const key of COLUMN_KEYS) {
    const value = source[key]
    if (typeof value === 'number' && Number.isFinite(value) && value >= MIN_WIDTH[key] && value <= MAX_STORED_WIDTH) {
      widths[key] = Math.round(value)
    }
  }
  if (widths.title === undefined || widths.file === undefined) {
    delete widths.title
    delete widths.file
  }
  return widths
}

/** The `grid-template-columns` of the header and every row: ☐ ▶ Disc [#] Title Length File. */
export function gridTemplate(widths: ColumnWidths, showNumber: boolean): string {
  const fixed = (key: 'disc' | 'number' | 'length'): string => {
    const dragged = widths[key]
    return dragged === undefined ? DEFAULT_FIXED[key] : `${String(dragged)}px`
  }
  const flexing = (key: 'title' | 'file'): string =>
    `minmax(${String(FLEX_SHARE * 100)}%, ${String(widths[key] ?? 1)}fr)`
  return [
    // The header's select-all Checkbox is 16px whatever the font scale, so this column is too.
    '16px',
    'calc(14px * var(--font-scale))',
    fixed('disc'),
    ...(showNumber ? [fixed('number')] : []),
    flexing('title'),
    fixed('length'),
    flexing('file'),
  ].join(' ')
}

const clamp = (key: ColumnKey, width: number): number => {
  const low = MIN_WIDTH[key]
  const high = isFlex(key) ? MAX_STORED_WIDTH : MAX_FIXED_WIDTH
  return Math.round(Math.max(low, Math.min(high, width)))
}

/**
 * `widths` with column `key` at `width` px. A fixed column changes alone. Title and File trade: what one gains the other
 * loses, measured from `measured` (the widths on screen when the drag began), and both are stored.
 */
export function withColumnWidth(
  widths: ColumnWidths,
  measured: MeasuredColumns,
  key: ColumnKey,
  width: number,
): ColumnWidths {
  if (!isFlex(key)) return { ...widths, [key]: clamp(key, width) }
  const other = key === 'title' ? 'file' : 'title'
  const total = measured[key] + measured[other]
  // Neither goes below its guaranteed share (what the grid keeps on screen), so a stored weight is never a dead zone.
  const floor = Math.max(MIN_WIDTH[key], FLEX_SHARE * total)
  const own = Math.max(floor, Math.min(total - Math.max(MIN_WIDTH[other], FLEX_SHARE * total), width))
  return { ...widths, [key]: Math.round(own), [other]: Math.round(total - own) }
}

/** `withColumnWidth` for a keyboard step of `delta` px from the column's measured width. */
export function nudgeColumn(
  widths: ColumnWidths,
  measured: MeasuredColumns,
  key: ColumnKey,
  delta: number,
): ColumnWidths {
  return withColumnWidth(widths, measured, key, measured[key] + delta)
}
