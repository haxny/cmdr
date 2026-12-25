<script lang="ts">
    /**
     * The Tags window's right pane: the session's audio files in its order, ☐ ▶ Disc # Title Length File, drawn with the
     * file panes' row classes, row height and font. Selection works as it does on files (`classifySelectionKey` over
     * `track-selection.svelte.ts`, which is `createSelectionState`): Space toggles, Insert toggles and moves down,
     * ⇧ + a cursor key extends, ⌘A selects all; the ☐ column shows it, and the tag tools work on it. F2
     * (`tags.editValue`) edits the cursor row's active cell in place (← / → move it between Disc, # and Title), ⇧F2 (`tags.editNumber`) its #, F3 or ⌥Space
     * (`tags.play`) plays it, and Tab (`tags.switchPane`) goes to the Album pane. The columns' widths: Title and File each keep at least a quarter of the pane, and every header has a grab edge (`ColumnResizeHandle`; drag, ←/→, double-click fits), remembered in `app-status.json`. A single-file book has
     * no # column: it has no track number. The Disc column, always drawn and narrow, comes before #; its header sorts like # (disc, then track).
     * ⌘F (`tags.filter`) opens the filter field above the header (`TrackFilterBar`): the pane then lists the `shown` rows
     * alone, by their indices in `tracks`, so the selection, the cursor and the editor keep working on absolute indices.
     */
    import { onMount, tick, type Snippet } from 'svelte'
    import { loadTagTrackColumns, saveTagTrackColumns } from '#lib/app-status-tag-store.js'
    import { classifySelectionKey } from '#lib/file-explorer/pane/input/selection-keys.js'
    import type { MessageKey } from '#lib/intl/keys.gen.js'
    import { tString } from '#lib/intl/messages.svelte.js'
    import { formatInteger } from '#lib/intl/number-format.js'
    import type { EmptyReason, ReadErrorCode, TagField, TrackRow, TrackSort, TrackSortKey } from '#lib/ipc/bindings.js'
    import { getRowHeight, getStripedRows } from '#lib/settings/reactive-settings.svelte.js'
    import { claimKey } from '#lib/shortcuts/claim-key.js'
    import { eventMatchesCommand } from '#lib/shortcuts/index.js'
    import type { TagEdit } from '#lib/tauri-commands/index.js'
    import { tooltip } from '#lib/tooltip/tooltip.js'
    import Checkbox from '#lib/ui/Checkbox.svelte'
    import { useScrollBoxSize, type ScrollBoxSize } from '#lib/utils/scroll-box-size-action.js'
    import { editorBox, needsLargeEditor, onResize, paneCursorMove, revealRow, visibleRowCount, type EditorPlace } from './pane-cursor'
    import './tag-pane.css'
    import { formatTrackLength, parseFieldText, trackCellValue } from './shared-field-input'
    import { loadHistory, peekHistory, rememberValues, suggestionsFor } from './field-history'
    import TagValueEditor from './TagValueEditor.svelte'
    import TrackFilterBar from './TrackFilterBar.svelte'
    import { filterCountText } from './track-filter-text'
    import TrackSortHeader from './TrackSortHeader.svelte'
    import {
        MIN_WIDTH,
        gridTemplate,
        nudgeColumn,
        withColumnWidth,
        type ColumnKey,
        type ColumnWidths,
        type MeasuredColumns,
    } from './track-columns'
    import { dialogIsOpen, isClearKey, startsComposition, typedSeed, type TrackCell } from './typed-key'
    import type { TagsCommandId } from './tags-function-keys'
    import type { TrackSelection } from './track-selection.svelte'

    interface Props {
        tracks: TrackRow[]
        /** Why `tracks` is empty, when the session has loaded and it is; `null` before that (nothing is said yet). */
        emptyReason?: EmptyReason | null
        editable: boolean
        focused: boolean
        cursor: number
        onCursorChange: (index: number) => void
        selection: TrackSelection
        /** The path of the track playing now, or `null`. */
        playing: string | null
        /** Plays the track at `path`, or stops it when it is the one playing. */
        onPlay: (path: string) => void
        onEdit: (edits: TagEdit[]) => void | Promise<void>
        /** Delete or Backspace on the cursor row's Title: empties it, with no confirmation (⌘Z undoes it). */
        onClear: (target: { field: TagField; path: string | null }) => void
        onSwitchPane: () => void
        /** The order the tracks are in, or `null` when none of the headers' orders is (Multi-Rename moved a row). */
        sort: TrackSort | null
        /** A header was clicked: the order to put the tracks in. */
        onSort: (sort: TrackSort) => void
        /** Under the count, at the pane's foot (Open in <app>). */
        footer?: Snippet
        /** Whether this key press is the echo of one the native menu already delivered (`createTagsKeyEcho`). */
        isEcho?: (id: TagsCommandId) => boolean
        /** The filter's text, or `null` while it is closed. */
        filter?: string | null
        /** The indices (in `tracks`) of the rows the filter shows, or `null` with no filter. */
        shown?: number[] | null
        /** A new filter text, or `null`: cleared and closed. */
        onFilterChange?: (text: string | null) => void
    }

    const {
        tracks,
        emptyReason = null,
        editable,
        focused,
        cursor,
        onCursorChange,
        selection,
        playing,
        onPlay,
        onEdit,
        onClear,
        onSwitchPane,
        sort,
        onSort,
        footer,
        isEcho,
        filter = null,
        shown = null,
        onFilterChange,
    }: Props = $props()

    const EMPTY_TEXT: Record<EmptyReason, MessageKey> = {
        noAudioFiles: 'multiRename.tags.empty.noAudioFiles',
        volumeUnavailable: 'multiRename.tags.empty.volumeUnavailable',
    }
    /** What a row's read error says (the sr-only text beside the file name). */
    const READ_ERROR_TEXT: Partial<Record<ReadErrorCode, MessageKey>> = {
        unreachable: 'multiRename.tags.track.unreachable',
        volumeCantRead: 'multiRename.tags.track.volumeCantRead',
    }
    function readErrorText(code: ReadErrorCode): string {
        return tString(READ_ERROR_TEXT[code] ?? 'multiRename.tags.track.unreadable')
    }

    type EditedField = TrackCell
    /** The cell columns, left to right. */
    const CELL_COLUMN: Record<EditedField, string> = { disc: 'disc', track: 'number', title: 'title' }

    const CELL_NAMES: Record<EditedField, MessageKey> = {
        track: 'multiRename.tags.track.cellNumber',
        disc: 'multiRename.tags.track.cellDisc',
        title: 'multiRename.tags.track.cellTitle',
    }
    const EDITOR_LABELS: Record<EditedField, MessageKey> = {
        track: 'multiRename.tags.track.numberLabel',
        disc: 'multiRename.tags.track.discLabel',
        title: 'multiRename.tags.track.titleLabel',
    }

    const rowHeight = $derived(getRowHeight())
    const striped = $derived(getStripedRows())
    const showNumber = $derived(tracks.length !== 1)
    /** The columns the user dragged (px); a column not in it has its default. Remembered across windows and restarts. */
    let widths = $state<ColumnWidths>({})
    /** Title and File flex, each with a guaranteed share of the pane; the other columns are fixed, so nothing scrolls sideways. */
    const grid = $derived(gridTemplate(widths, showNumber))
    const at = $derived(Math.max(0, Math.min(cursor, tracks.length - 1)))
    /** The rows drawn: every track, or the ones the filter shows; `index` is the track's place in `tracks`. */
    const rows = $derived(
        shown === null ? tracks.map((track, index) => ({ track, index })) : shown.map((index) => ({ track: tracks[index], index })),
    )
    /** The cursor's place among the drawn rows. */
    const atRow = $derived(Math.max(0, rows.findIndex((row) => row.index === at)))
    /** The cursor's row is drawn (a filter showing nothing draws none). */
    const cursorShown = $derived(rows[atRow]?.index === at)
    /** The header box reflects the drawn rows alone: hidden selected tracks never half-check it. */
    const allSelected = $derived(rows.length > 0 && rows.every((row) => selection.has(row.index)))
    const someSelected = $derived(rows.some((row) => selection.has(row.index)))

    /** `tracks`' length together as `h:mm:ss`; `≥` marks a sum some unknown length is missing from. */
    function lengthOf(list: TrackRow[]): string {
        const known = list.filter((track) => track.durationMs !== null)
        if (known.length === 0) return ''
        const sum = formatTrackLength(known.reduce((ms, track) => ms + (track.durationMs ?? 0), 0))
        return known.length === list.length ? sum : `≥ ${sum}`
    }
    const selected = $derived(tracks.filter((_, index) => selection.has(index)))
    const totalLength = $derived(lengthOf(tracks))
    const selectedLength = $derived(lengthOf(selected))
    const playingLength = $derived(formatTrackLength(tracks.find((track) => track.path === playing)?.durationMs ?? null))

    let list = $state<HTMLElement>()
    let scroller = $state<HTMLElement>()
    /** The scroller's classic scroll bar: the header pads by it so its columns stay over the rows' (as `FullList`). */
    let scrollbarWidth = $state(0)
    const measureScroller = (box: ScrollBoxSize) => {
        scrollbarWidth = Math.max(0, box.offsetWidth - box.clientWidth)
    }
    let header = $state<HTMLElement>()
    /** The columns' widths on screen, for the resize handles' spoken value; kept by `measure`. */
    let measured = $state<MeasuredColumns>({ disc: 0, number: 0, title: 0, length: 0, file: 0 })
    const COLUMN_KEYS: ColumnKey[] = ['disc', 'number', 'title', 'length', 'file']

    function measureNow(): MeasuredColumns {
        const out = { disc: 0, number: 0, title: 0, length: 0, file: 0 }
        for (const key of COLUMN_KEYS) {
            const cell = header?.querySelector<HTMLElement>(`:scope > [data-col="${key}"]`)
            out[key] = cell?.getBoundingClientRect().width ?? 0
        }
        return out
    }
    const measure = () => {
        measured = measureNow()
    }
    // The widths on screen follow a window resize and a drag.
    $effect(() => {
        // Reading `grid` re-runs this when a drag or a new saved width changes the columns.
        if (grid === '' || !header) return
        measure()
        return onResize(header, measure)
    })

    onMount(() => {
        let alive = true
        void loadTagTrackColumns().then((saved) => {
            if (alive) widths = saved
        })
        return () => {
            alive = false
        }
    })

    /** What a drag began from: the dragged widths and the widths on screen then. */
    let dragFrom: { widths: ColumnWidths; measured: MeasuredColumns } | null = null

    function remember(): void {
        void saveTagTrackColumns(widths)
    }

    /** Fits `key` to its widest cell (or its header, when that is wider). */
    function fitColumn(key: ColumnKey): void {
        const now = measureNow()
        let widest = header?.querySelector<HTMLElement>(`:scope > [data-col="${key}"] button`)?.scrollWidth ?? 0
        for (const cell of list?.querySelectorAll<HTMLElement>(`[data-col="${key}"]`) ?? []) {
            widest = Math.max(widest, cell.scrollWidth)
        }
        widths = withColumnWidth(widths, now, key, Math.max(widest + 4, MIN_WIDTH[key]))
        remember()
    }

    /** The resize handle's wiring for column `key`. */
    function resizeFor(key: ColumnKey) {
        return {
            width: measured[key],
            min: MIN_WIDTH[key],
            max: 4000,
            onBegin: () => {
                dragFrom = { widths, measured: measureNow() }
            },
            onDragBy: (dx: number) => {
                if (dragFrom === null) return
                widths = withColumnWidth(dragFrom.widths, dragFrom.measured, key, dragFrom.measured[key] + dx)
            },
            onEnd: () => {
                dragFrom = null
                remember()
            },
            onNudge: (delta: number) => {
                widths = nudgeColumn(widths, measureNow(), key, delta)
                remember()
            },
            onFit: () => {
                fitColumn(key)
            },
        }
    }

    /** The cell the cursor is on, for typing, Delete and F2: ←/→ move it between Disc, # and Title. */
    let cell = $state<EditedField>('title')
    /** The cells ← / → step through: Disc, # (not in a single-file book), Title. */
    const cells = $derived<EditedField[]>(showNumber ? ['disc', 'track', 'title'] : ['disc', 'title'])
    const activeCell = $derived<EditedField>(cells.includes(cell) ? cell : 'title')
    let editing = $state<{ path: string; field: EditedField; place: EditorPlace; seed?: string; large: boolean } | null>(null)
    const edited = $derived(editing === null ? undefined : tracks.find((track) => track.path === editing?.path))

    /** Gives the pane focus (Tab from the other pane). */
    export function focus(): void {
        list?.focus()
    }

    let filterBar = $state<{ focus: () => void }>()

    /** ⌘F: opens the filter field (or goes back to it) and focuses it. */
    export async function openFilter(): Promise<void> {
        if (filter === null) onFilterChange?.('')
        await tick()
        filterBar?.focus()
    }

    function closeFilter(): void {
        onFilterChange?.(null)
        list?.focus()
    }

    let editor = $state<{ commit: () => boolean }>()

    /**
     * Before another command acts: sends the open box's text and closes it. `false` when the text can't be sent; the
     * box then stays open with its hint, and the caller doesn't act.
     */
    export function settleEditor(): boolean {
        return editing === null || (editor?.commit() ?? true)
    }

    /** F2 / ⇧F2 from the window's bar or with focus outside the pane: the cursor row's Title or #. */
    export function editAtCursor(field?: EditedField): void {
        const target = field ?? activeCell
        if (target === 'track' && !showNumber) return
        openEditor(at, target)
    }

    /** The cursor row's cell that typing, Delete, F2 and ⌘C / ⌘X / ⌘V act on: Disc, # or Title. */
    export function activeField(): EditedField {
        return activeCell
    }

    /** F3 from the window's bar or with focus outside the pane: plays or stops the cursor row. */
    export function playAtCursor(): void {
        if (cursorShown) play(at)
    }

    /** A header click: the active column flips its direction, another column starts ascending. */
    function sortBy(key: TrackSortKey): void {
        onSort({ key, descending: sort?.key === key && !sort.descending })
    }

    function canEdit(track: TrackRow | undefined): track is TrackRow {
        return editable && track !== undefined && track.readError === null
    }

    /** Where the editor goes over row `index`'s Title or #, or `null` when that cell isn't drawn. */
    function placeAt(index: number, field: EditedField): EditorPlace | null {
        const column = CELL_COLUMN[field]
        const cell = list?.querySelector<HTMLElement>(`[data-index="${String(index)}"] [data-col="${column}"]`)
        if (!cell || !scroller) return null
        return editorBox(scroller, cell)
    }

    function openEditor(index: number, field: EditedField, seed?: string): void {
        const track = tracks.at(index)
        const place = placeAt(index, field)
        if (!canEdit(track) || place === null) return
        const cell = list?.querySelector<HTMLElement>(
            `[data-index="${String(index)}"] [data-col="${CELL_COLUMN[field]}"]`,
        )
        const large =
            seed === undefined && cell !== undefined && cell !== null && needsLargeEditor(cell, trackCellValue(track, field))
        editing = { path: track.path, field, place, seed, large }
    }

    /** Tab in a box: the same cell of the next (⇧Tab: previous) editable track opens; past either end the list keeps focus. */
    function editNeighbour(backwards: boolean): void {
        const closed = justClosed
        if (closed === null) return
        const { path, field } = closed
        const step = backwards ? -1 : 1
        for (let to = tracks.findIndex((track) => track.path === path) + step; to >= 0 && to < tracks.length; to += step) {
            if (!canEdit(tracks.at(to))) continue
            onCursorChange(to)
            openEditor(to, field)
            return
        }
    }

    // A resize reflows the flexing Title column: the open editor follows its cell.
    $effect(() => {
        if (!scroller) return
        return onResize(scroller, () => {
            const open = editing
            if (open === null) return
            const place = placeAt(tracks.findIndex((track) => track.path === open.path), open.field)
            if (place !== null) editing = { ...open, place }
        })
    })

    /** The box that closed last: Tab's neighbour is found from it, since a box closes before it asks for the next. */
    let justClosed: { path: string; field: EditedField } | null = null

    function closeEditor(refocus: boolean): void {
        justClosed = editing
        editing = null
        if (refocus) list?.focus()
    }

    onMount(() => {
        void loadHistory()
    })

    async function commit(path: string, field: EditedField, text: string): Promise<void> {
        const values = parseFieldText(field, text)
        await onEdit([{ kind: 'setOne', path, field, values }])
        if (field === 'title') rememberValues(field, values)
    }

    /** Earlier titles that fit the typing: the tracks' own, then the ones typed before. Only the Title cell has any. */
    function titleSuggestions(typed: string): string[] {
        const own = tracks.flatMap((track) => (track.title === null ? [] : [track.title]))
        return suggestionsFor('title', typed, own, peekHistory())
    }

    function play(index: number): void {
        const track = tracks.at(index)
        if (track !== undefined && track.readError === null) onPlay(track.path)
    }

    function moveTo(index: number): void {
        onCursorChange(index)
        revealRow(list, index)
    }

    /** Space, Insert, ⌘A, ⌘⇧A, and * as in a file pane. Returns whether the key was one of them. */
    function answerSelectionKey(e: KeyboardEvent): boolean {
        const command = classifySelectionKey(e)
        if (command === null || command === 'selection.selectSameKind') return false
        claimKey(e)
        if (command === 'selection.toggle') selection.toggleAt(at)
        else if (command === 'selection.toggleAndDown') {
            selection.toggleAt(at)
            moveTo(rows[Math.min(atRow + 1, rows.length - 1)].index)
        } else if (command === 'selection.selectAll') selection.selectAll()
        else if (command === 'selection.deselectAll') selection.deselectAll()
        else selection.invert()
        return true
    }

    /** The command a pane key means: Tab, F3 / ⌥Space, F2 / Enter, ⇧F2. */
    function paneCommandOf(e: KeyboardEvent): TagsCommandId | 'tags.switchPane' | null {
        const ids = ['tags.switchPane', 'tags.play', 'tags.editValue', 'tags.editNumber'] as const
        return ids.find((id) => eventMatchesCommand(e, id)) ?? null
    }

    /**
     * The pane's own commands. Returns whether the key was one of them. Claimed even when it does nothing (⌥Space on
     * an unreadable row: macOS would type a non-breaking space), and dropped when it's the echo of a menu key.
     */
    function answerPaneKey(e: KeyboardEvent): boolean {
        const id = paneCommandOf(e)
        if (id === null) return false
        claimKey(e)
        if (id === 'tags.switchPane') {
            onSwitchPane()
            return true
        }
        // Enter and ⌥Space are no menu keys, so only F2, F3 and ⇧F2 can have arrived by the menu too.
        const viaMenuToo = e.key !== 'Enter' && e.code !== 'Space'
        if (viaMenuToo && isEcho?.(id) === true) return true
        if (id === 'tags.play') play(at)
        else if (id === 'tags.editValue') openEditor(at, activeCell)
        else if (showNumber) openEditor(at, 'track')
        return true
    }

    /** ← / → move the active cell between Disc, # and Title (# only while it is drawn). */
    function answerCellKey(e: KeyboardEvent): boolean {
        if (e.shiftKey || e.altKey || e.metaKey || e.ctrlKey) return false
        if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return false
        claimKey(e)
        const step = e.key === 'ArrowLeft' ? -1 : 1
        cell = cells[Math.max(0, Math.min(cells.length - 1, cells.indexOf(activeCell) + step))]
        return true
    }

    /**
     * Typing on a row opens the active cell (Title or #) holding the typed character, and Delete / Backspace empty
     * it. A dead key opens it empty and is left alone, so the OS composes the accented letter into it. Returns
     * whether the key was one of them.
     */
    function answerTypedKey(e: KeyboardEvent): boolean {
        if (dialogIsOpen()) return false
        const composing = startsComposition(e)
        const seed = typedSeed(e)
        const clear = seed === null && !composing && isClearKey(e)
        if (seed === null && !clear && !composing) return false
        const track = tracks.at(at)
        if (!canEdit(track)) return false
        if (composing) {
            openEditor(at, activeCell, '')
            return true
        }
        claimKey(e)
        if (seed !== null) openEditor(at, activeCell, seed)
        else if (trackCellValue(track, activeCell) !== '') {
            onClear({ field: activeCell, path: track.path })
        }
        return true
    }

    /** Esc on the list while the filter is on clears and closes it, rather than closing the window. */
    function answerFilterKey(e: KeyboardEvent): boolean {
        if (filter === null || e.key !== 'Escape' || e.shiftKey || e.altKey || e.metaKey || e.ctrlKey) return false
        claimKey(e)
        closeFilter()
        return true
    }

    function onkeydown(e: KeyboardEvent): void {
        if (e.isComposing || e.target !== list || answerFilterKey(e) || rows.length === 0) return
        if (answerPaneKey(e) || answerSelectionKey(e) || answerCellKey(e) || answerTypedKey(e)) return
        const move = paneCursorMove(e, { count: rows.length, from: atRow, visibleRows: visibleRowCount(scroller, rowHeight) })
        if (move === null) return
        claimKey(e)
        const to = rows[move.to].index
        if (move.extend) selection.extend({ from: at, to, overflow: move.overflow })
        moveTo(to)
    }

    /** A double-click edits the number on #, the disc on Disc, else the Title (also from Length and File). ☐ and ▶ open nothing. */
    function onRowDoubleClick(e: MouseEvent, index: number): void {
        const column = e.target instanceof Element ? e.target.closest<HTMLElement>('[data-col]')?.dataset.col : undefined
        if (column === 'mark' || column === 'play') return
        openEditor(index, column === 'number' ? 'track' : column === 'disc' ? 'disc' : 'title')
    }

    /**
     * A click on a row: the cursor goes there and the list keeps focus, so the keys go on working; ⌘ toggles the row
     * and ⇧ selects up to it, as on files. On the ☐ the click itself toggles, so ⌘ adds nothing there.
     */
    function onRowMouseDown(e: MouseEvent, index: number): void {
        e.preventDefault()
        list?.focus()
        const onMark = e.target instanceof Element && e.target.closest('[data-col="mark"]') !== null
        if (e.metaKey && !onMark) selection.toggleAt(index)
        else if (e.shiftKey) selection.extendTo(index, at)
        onCursorChange(index)
    }
</script>

<div class="tag-pane full-list-container" class:is-focused={focused}>
    {#if filter !== null}
        <TrackFilterBar
            bind:this={filterBar}
            text={filter}
            shownCount={rows.length}
            total={tracks.length}
            hiddenCount={selection.hiddenCount}
            onChange={(text: string) => { onFilterChange?.(text) }}
            onClose={closeFilter}
            onLeave={() => list?.focus()}
        />
    {/if}
    <div
        bind:this={header}
        class="tag-pane-header"
        role="group"
        aria-label={tString('multiRename.tags.sort.label')}
        style:grid-template-columns={grid}
        style:--spacing-scrollbar-width="{scrollbarWidth}px"
    >
        <!-- One cell per column, each with its row cells' `data-col`: an `.sr-only` element is `position: absolute`, so
             as a grid child it takes no column and moves every label after it one column left. -->
        <span class="head-mark" data-col="mark">
            <Checkbox
                ariaLabel={tString('multiRename.tags.select.all')}
                checked={allSelected}
                indeterminate={someSelected && !allSelected}
                disabled={rows.length === 0}
                onCheckedChange={() => { selection.setAll(!allSelected) }}
            />
        </span>
        <span data-col="play"><span class="sr-only">{tString('multiRename.tags.col.play')}</span></span>
        <!-- Disc sorts like # (one order: disc, then track); # shows it while it's there, so a screen reader hears one sorted header. -->
        <TrackSortHeader col="disc" sortKey="discTrack" label={tString('multiRename.tags.col.disc')} current={showNumber ? null : sort} onClick={sortBy} align="right" resize={resizeFor('disc')} />
        {#if showNumber}
            <TrackSortHeader col="number" sortKey="discTrack" label={tString('multiRename.tags.col.number')} current={sort} onClick={sortBy} align="right" resize={resizeFor('number')} />
        {/if}
        <TrackSortHeader col="title" sortKey="title" label={tString('multiRename.tags.col.title')} current={sort} onClick={sortBy} resize={resizeFor('title')} />
        <TrackSortHeader col="length" sortKey="length" label={tString('multiRename.tags.col.length')} current={sort} onClick={sortBy} align="right" resize={resizeFor('length')} />
        <TrackSortHeader col="file" sortKey="fileName" label={tString('multiRename.tags.col.fileName')} current={sort} onClick={sortBy} resize={resizeFor('file')} />
    </div>
    <!-- Says which cell typing, Delete and F2 act on, when ← / → move it. -->
    <span class="sr-only" role="status">{tString(CELL_NAMES[activeCell])}</span>
    <!-- The filter's count, always in the page (empty while it's closed), so a screen reader announces its first count. -->
    <span class="sr-only" role="status" data-filter-count
        >{filter === null ? '' : filterCountText(rows.length, tracks.length, selection.hiddenCount)}</span
    >
    <div class="full-list" bind:this={scroller} use:useScrollBoxSize={{ onResize: measureScroller }}>
        <div
            bind:this={list}
            class="listbox-region"
            role="listbox"
            tabindex="0"
            aria-multiselectable="true"
            aria-label={tString('multiRename.tags.tracks.label')}
            aria-activedescendant={cursorShown ? `tag-track-row-${String(at)}` : undefined}
            {onkeydown}
        >
            {#if tracks.length === 0 && emptyReason !== null}
                <p class="empty" role="status">{tString(EMPTY_TEXT[emptyReason])}</p>
            {/if}
            {#each rows as { track, index }, row (track.path)}
                {@const selected = selection.has(index)}
                <!-- Not focusable, as in `FullList`: the listbox holds focus and names the cursor row through
                     `aria-activedescendant`, so a click never strands the keys on a row. -->
                <!-- svelte-ignore a11y_interactive_supports_focus -->
                <div
                    id="tag-track-row-{index}"
                    role="option"
                    aria-selected={selected}
                    class="file-entry"
                    class:is-under-cursor={index === at}
                    class:is-selected={selected}
                    class:is-striped={striped && row % 2 === 1}
                    class:is-unreadable={track.readError !== null}
                    class:is-changed={track.changed}
                    data-index={index}
                    data-track-path={track.path}
                    style:height="{rowHeight}px"
                    style:grid-template-columns={grid}
                    onmousedown={(e: MouseEvent) => { onRowMouseDown(e, index) }}
                    ondblclick={(e: MouseEvent) => { onRowDoubleClick(e, index) }}
                >
                    <!-- Mouse shortcuts beside the keys (Space selects, ⌥Space plays); hidden from screen readers,
                         which hear the selection on the option and "Playing" at the row's end. -->
                    <span class="mark" class:on={selected} data-col="mark" aria-hidden="true" onclick={() => { selection.toggleAt(index) }}></span>
                    <span class="play" class:on={playing === track.path} data-col="play" aria-hidden="true" onclick={() => { play(index) }}
                        >{track.readError !== null ? '' : playing === track.path ? '■' : '▶'}</span
                    >
                    <span class="cut end" class:is-active-cell={index === at && activeCell === 'disc'} data-col="disc" use:tooltip={{ text: track.disc ?? '', overflowOnly: true }}>{track.disc ?? ''}</span>
                    {#if showNumber}<span class="cut end" class:is-active-cell={index === at && activeCell === 'track'} data-col="number">{track.track ?? ''}</span>{/if}
                    <span class="cut" class:is-active-cell={index === at && activeCell === 'title'} data-col="title" use:tooltip={{ text: track.title ?? '', overflowOnly: true }}>{track.title ?? ''}</span>
                    <span class="cut end length" data-col="length">{formatTrackLength(track.durationMs)}</span>
                    <span class="cut file" data-col="file" use:tooltip={{ text: track.fileName, overflowOnly: true }}
                        >{track.fileName}{#if track.readError !== null}<span class="sr-only">, {readErrorText(track.readError)}</span>{/if}{#if playing === track.path}<span class="sr-only">, {tString('multiRename.tags.track.playing')}</span>{/if}</span
                    >
                </div>
            {/each}
        </div>
        {#if editing !== null && edited !== undefined}
            {@const track = edited}
            {@const field = editing.field}
            <!-- Keyed by the cell: Tab opens the next track's box at once, and it must be a fresh box, not this one reused. -->
            {#key `${track.path}\u0000${field}`}
            <TagValueEditor
                bind:this={editor}
                value={trackCellValue(track, field)}
                seed={editing.seed}
                ariaLabel={tString(EDITOR_LABELS[field], { fileName: track.fileName })}
                place={editing.place}
                large={editing.large}
                suggestions={field === 'title' ? titleSuggestions : undefined}
                onCommit={(text: string) => commit(track.path, field, text)}
                onClose={closeEditor}
                onTab={(backwards: boolean) => { editNeighbour(backwards) }}
            />
            {/key}
        {/if}
    </div>
    <div class="foot">
        <span class="count">
            {tString('multiRename.tags.trackCount', { count: tracks.length, countText: formatInteger(tracks.length) })}
            {#if totalLength !== ''}
                · {tString('multiRename.tags.totalLength', { length: totalLength })}
            {/if}
            {#if selected.length > 0 && selectedLength !== ''}
                · {tString('multiRename.tags.selectedLength', { countText: formatInteger(selected.length), length: selectedLength })}
            {/if}
            {#if playingLength !== ''}
                · {tString('multiRename.tags.playingLength', { length: playingLength })}
            {/if}
        </span>
        {@render footer?.()}
    </div>
</div>

<style>
    /* The pane's box (container, header, scroller, gutter, row) is the shared `tag-pane.css`, the file panes' Full
       view; the fills are the global `app-file-list.css`'s. Only this pane's own cells are styled here. */
    .head-mark {
        display: flex;
        align-items: center;
    }

    .end {
        text-align: right;
    }

    .length {
        font-variant-numeric: tabular-nums;
    }

    /* The cell typing, Delete and F2 act on, in the cursor row. */
    .is-focused .file-entry.is-under-cursor .is-active-cell {
        outline: 1px solid var(--color-accent);
        outline-offset: -1px;
        border-radius: var(--radius-sm);
    }

    .file {
        color: var(--color-text-secondary);
    }

    .file-entry.is-changed .file {
        color: var(--color-text-primary);
    }

    .file-entry.is-unreadable {
        color: var(--color-text-tertiary);
    }

    /* The ☐ column: the row's selection, drawn as a small box. */
    .mark {
        box-sizing: border-box;
        width: 0.9em;
        height: 0.9em;
        border: 1px solid var(--color-border);
        border-radius: var(--radius-sm);
    }

    .mark.on {
        border-color: var(--color-selection-fg);
        background: var(--color-selection-fg);
    }

    .play {
        color: var(--color-text-tertiary); /* allowed-typography: Tags editor compact text, kept hand-rolled until it moves to .type-* classes */
        font-size: var(--font-size-xs); /* allowed-typography: Tags editor compact text, kept hand-rolled until it moves to .type-* classes */
        text-align: center;
    }

    .play.on {
        color: var(--color-accent-text);
    }

    .foot {
        display: flex;
        align-items: center;
        gap: var(--spacing-sm);
        padding: var(--spacing-xs) var(--spacing-md);
        border-top: 1px solid var(--color-border-subtle);
    }

    .empty {
        margin: 0;
        padding: var(--spacing-md);
        color: var(--color-text-secondary);
    }

    .count {
        flex: 1;
        color: var(--color-text-secondary);
    }
</style>
