import { describe, it, expect } from 'vitest'
import {
  FLEX_SHARE,
  MIN_WIDTH,
  gridTemplate,
  nudgeColumn,
  parseColumnWidths,
  withColumnWidth,
  type MeasuredColumns,
} from './track-columns'

const MEASURED: MeasuredColumns = { disc: 36, number: 32, title: 300, length: 52, file: 200 }

describe('gridTemplate', () => {
  it('gives Title and File each a flexing track with a guaranteed share of the width, by default', () => {
    const template = gridTemplate({}, true)
    expect(template.startsWith('16px ')).toBe(true)
    const share = `minmax(${String(FLEX_SHARE * 100)}%, 1fr)`
    expect(template.split(share)).toHaveLength(3)
    expect(template).not.toMatch(/max-content|auto/)
  })

  it('keeps the order ☐ ▶ Disc # Title Length File, and drops # in a one-file book', () => {
    expect(gridTemplate({}, true).split(' calc(').length).toBeGreaterThan(
      gridTemplate({}, false).split(' calc(').length,
    )
  })

  it('a dragged fixed column becomes pixels; a dragged Title / File pair becomes flex weights that keep the share', () => {
    const template = gridTemplate({ disc: 50, title: 400, file: 100 }, true)
    expect(template).toContain(' 50px ')
    expect(template).toContain('minmax(25%, 400fr)')
    expect(template).toContain('minmax(25%, 100fr)')
  })
})

describe('parseColumnWidths', () => {
  it('keeps finite numbers within range and drops everything else', () => {
    expect(parseColumnWidths({ disc: 50, number: 'x', length: -3, title: 400, file: 200, bogus: 5 })).toEqual({
      disc: 50,
      title: 400,
      file: 200,
    })
  })
  it('keeps Title and File only as a pair', () => {
    expect(parseColumnWidths({ title: 400 })).toEqual({})
    expect(parseColumnWidths({ file: 400 })).toEqual({})
  })
  it('is empty for anything that is not an object', () => {
    expect(parseColumnWidths(null)).toEqual({})
    expect(parseColumnWidths('x')).toEqual({})
    expect(parseColumnWidths([1])).toEqual({})
  })
  it('refuses absurd widths', () => {
    expect(parseColumnWidths({ disc: 1e9 })).toEqual({})
    expect(parseColumnWidths({ disc: 2 })).toEqual({})
  })
})

describe('withColumnWidth', () => {
  it('sets a fixed column and leaves the flexing pair alone', () => {
    expect(withColumnWidth({}, MEASURED, 'length', 80)).toEqual({ length: 80 })
  })

  it('moves the Title / File boundary: what Title gains File loses, from the measured widths', () => {
    expect(withColumnWidth({}, MEASURED, 'title', 340)).toEqual({ title: 340, file: 160 })
    expect(withColumnWidth({}, MEASURED, 'file', 260)).toEqual({ title: 240, file: 260 })
  })

  it('never takes either flexing column below its minimum', () => {
    const wide = withColumnWidth({}, MEASURED, 'title', 5000)
    expect(wide.file).toBe(125)
    expect(wide.title).toBe(375)
    const narrow = withColumnWidth({}, MEASURED, 'title', 1)
    expect(narrow.title).toBe(125)
  })

  it('clamps a fixed column to its range', () => {
    expect(withColumnWidth({}, MEASURED, 'disc', 1)).toEqual({ disc: MIN_WIDTH.disc })
    expect(withColumnWidth({}, MEASURED, 'disc', 9999).disc).toBeLessThanOrEqual(200)
  })

  it('does not mutate what it was given', () => {
    const before = { disc: 40 }
    withColumnWidth(before, MEASURED, 'title', 340)
    expect(before).toEqual({ disc: 40 })
  })
})

describe('nudgeColumn', () => {
  it('moves a column by a step from its measured width', () => {
    expect(nudgeColumn({}, MEASURED, 'length', 10)).toEqual({ length: 62 })
    expect(nudgeColumn({}, MEASURED, 'title', -10)).toEqual({ title: 290, file: 210 })
  })
})
