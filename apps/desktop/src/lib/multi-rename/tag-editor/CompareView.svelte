<script lang="ts">
    /**
     * Two sources of the same audio side by side: tracks paired by order, the cursor pair's tags field by field, both
     * tracks playing in parallel with one of them audible, and copying tags either way. A copy is a pending edit; each
     * side writes through the Write dialog. Keys: ↑↓ move, Space marks, ⌘A marks all, ⌥Space plays, ⌥A / ⌥B picks the
     * audible side, ⌥→ / ⌥← copy, Escape goes back.
     */
    import { onDestroy, untrack } from 'svelte'
    import { SvelteMap, SvelteSet } from 'svelte/reactivity'
    import { tString } from '#lib/intl/messages.svelte.js'
    import { formatInteger } from '#lib/intl/number-format.js'
    import Button from '#lib/ui/Button.svelte'
    import Slider from '#lib/ui/Slider.svelte'
    import type { PathValues, TagField } from '#lib/ipc/bindings.js'
    import WriteDialog from './WriteDialog.svelte'
    import { FIELD_LABELS, TAG_FIELDS } from './field-labels'
    import {
        directionOf,
        durationsDiffer,
        fieldStanding,
        nextChoice,
        pairTracks,
        planCopy,
        rowStanding,
        type Choice,
        type CompareSide,
        type Direction,
    } from './compare'
    import Icon from '#lib/ui/Icon.svelte'
    import { createTrackPlayer } from './track-player.svelte'
    import type { TagEditorState } from './tag-editor-state.svelte'

    interface Props {
        a: TagEditorState
        b: TagEditorState
        onBack: () => void
    }

    const { a, b, onBack }: Props = $props()

    const states = $derived({ a, b })
    const sides: readonly CompareSide[] = ['a', 'b']
    const pairs = $derived(pairTracks(a.view?.tracks ?? [], b.view?.tracks ?? []))
    let cursor = $state(0)
    const marked = new SvelteSet<number>()
    /** Marked rows, or the cursor's when none is marked, as the file panes copy. */
    const chosen = $derived(marked.size > 0 ? [...marked].sort((x, y) => x - y) : [cursor])
    const skipped = new SvelteSet<TagField>()
    /** Arrows the person set, by pair index. */
    const choices = new SvelteMap<number, Choice>()
    let writing = $state<CompareSide | null>(null)

    type FieldValues = Record<CompareSide, Partial<Record<TagField, readonly PathValues[]>>>
    let values = $state.raw<FieldValues>({ a: {}, b: {} })
    let load = 0

    async function loadValues(): Promise<void> {
        const mine = ++load
        const next: FieldValues = { a: {}, b: {} }
        await Promise.all(
            sides.flatMap((side) =>
                TAG_FIELDS.map(async (field) => {
                    const res = await states[side].fieldValues(field)
                    if (res.ok) next[side][field] = res.value
                }),
            ),
        )
        if (mine === load) values = next
    }

    $effect(() => {
        // Reload after every view change. Untracked: a state call counts itself in `busy`, which would re-run this.
        if (a.view !== null && b.view !== null) untrack(() => void loadValues())
    })

    function valueAt(side: CompareSide, field: TagField, index: number): string {
        const path = pairs[index]?.[side]?.path
        return values[side][field]?.find((v) => v.path === path)?.values.join('; ') ?? ''
    }

    const fields = $derived(TAG_FIELDS.filter((field) => !skipped.has(field)))
    const standings = $derived(
        pairs.map((pair, index) =>
            pair.a && pair.b && pair.a.readError === null && pair.b.readError === null
                ? rowStanding(fields.map((field) => fieldStanding(valueAt('a', field, index), valueAt('b', field, index))))
                : 'equal',
        ),
    )
    /** A side that can't be written takes no arrow. */
    const writable = (direction: Direction): boolean => states[direction === 'toB' ? 'b' : 'a'].view?.editable === true
    const directions = $derived(
        standings.map((standing, index) => {
            const direction = directionOf(standing, choices.get(index))
            return direction !== null && writable(direction) ? direction : null
        }),
    )
    const arrowCount = $derived(directions.filter((direction) => direction !== null).length)

    function point(rows: readonly number[], choice: Choice): void {
        for (const row of rows) choices.set(row, choice)
    }

    /** The field table's arrow for the cursor's pair: what a copy would do to that field. */
    function fieldArrow(field: TagField, left: string, right: string): 'toB' | 'toA' | 'equal' | 'differ' | 'none' {
        if (skipped.has(field)) return 'none'
        if (left === right) return 'equal'
        const direction = directions[cursor] ?? null
        if (direction === 'toB' && left !== '') return 'toB'
        if (direction === 'toA' && right !== '') return 'toA'
        return 'differ'
    }

    /** Copies every arrowed row its way; an arrow that was applied goes back to what the values say. */
    async function applyArrows(): Promise<void> {
        const plans = (['a', 'b'] as const).map((from) => {
            const wanted: Direction = from === 'a' ? 'toB' : 'toA'
            const rows = directions.flatMap((direction, index) => (direction === wanted ? [index] : []))
            const source = fields.map((field) => ({ field, values: values[from][field] ?? [] }))
            return { to: from === 'a' ? ('b' as const) : ('a' as const), edits: planCopy({ pairs, rows, from, source }) }
        })
        choices.clear()
        for (const { to, edits } of plans) {
            if (edits.length > 0) await states[to].edit(edits)
        }
    }

    // The audio URL is minted in each side's own session. The sides don't change while the view is up.
    const players = untrack(() => ({ a: createTrackPlayer(a.sessionId), b: createTrackPlayer(b.sessionId) }))
    let audible = $state<CompareSide>('a')
    const playing = $derived(players.a.playing !== null || players.b.playing !== null)

    function listen(side: CompareSide): void {
        const from = players[audible]
        // The two elements drift apart a little; the newly audible one takes the other's place.
        if (side !== audible && from.playing !== null) players[side].seek(from.position)
        audible = side
        for (const s of sides) players[s].setMuted(s !== side)
    }

    function stop(): void {
        players.a.stop()
        players.b.stop()
    }

    function play(index: number): void {
        const pair = pairs[index]
        if (!pair) return
        stop()
        listen(audible)
        for (const side of sides) {
            const track = pair[side]
            if (track && track.readError === null) void players[side].toggle(track.path)
        }
    }

    function seek(seconds: number): void {
        players.a.seek(seconds)
        players.b.seek(seconds)
    }

    function toggleMark(index: number): void {
        if (marked.has(index)) marked.delete(index)
        else marked.add(index)
    }

    function move(by: number): void {
        cursor = Math.min(Math.max(0, cursor + by), Math.max(0, pairs.length - 1))
        document.querySelector(`[data-compare-row="${String(cursor)}"]`)?.scrollIntoView({ block: 'nearest' })
    }

    function time(seconds: number): string {
        const total = Math.max(0, Math.floor(seconds))
        return `${String(Math.floor(total / 60))}:${String(total % 60).padStart(2, '0')}`
    }

    function onKeydown(e: KeyboardEvent): void {
        if (e.defaultPrevented || e.isComposing || writing !== null) return
        const plain = !e.metaKey && !e.ctrlKey && !e.altKey
        const option = e.altKey && !e.metaKey && !e.ctrlKey
        const onButton = e.target instanceof HTMLButtonElement || e.target instanceof HTMLInputElement
        // By key position: ⌥ makes a Mac type another character.
        if (option && e.code === 'Space') {
            if (playing) stop()
            else play(cursor)
        } else if (option && e.code === 'KeyA') listen('a')
        else if (option && e.code === 'KeyB') listen('b')
        else if (option && e.code === 'ArrowRight') point(chosen, 'toB')
        else if (option && e.code === 'ArrowLeft') point(chosen, 'toA')
        else if (option && e.code === 'Backspace') point(chosen, 'skip')
        else if (e.metaKey && !e.altKey && e.code === 'Enter') void applyArrows()
        else if (plain && e.code === 'ArrowDown') move(1)
        else if (plain && e.code === 'ArrowUp') move(-1)
        else if (plain && e.code === 'Space' && !onButton) toggleMark(cursor)
        else if (e.metaKey && !e.altKey && e.code === 'KeyA') pairs.forEach((_, i) => marked.add(i))
        else if (plain && e.code === 'Escape') onBack()
        else return
        e.preventDefault()
    }

    onDestroy(stop)
</script>

<svelte:window onkeydown={onKeydown} />

<div class="compare">
    <header>
        <Button size="mini" onclick={onBack}>{tString('multiRename.tags.compare.back')}</Button>
        <span>{tString('multiRename.tags.compare.keys', { option: '⌥', apply: '⌘⏎', erase: '⌫' })}</span>
    </header>

    <div class="tracks">
        <table>
            <thead>
                <tr>
                    <th></th>
                    <th colspan="3">A</th>
                    <th></th>
                    <th colspan="3">B</th>
                </tr>
            </thead>
            <tbody>
                {#each pairs as pair, index (index)}
                    <tr
                        data-compare-row={index}
                        class:cursor={index === cursor}
                        class:differs={durationsDiffer(pair.a, pair.b)}
                        onclick={() => (cursor = index)}
                        ondblclick={() => { play(index) }}
                    >
                        <td>
                            <input
                                type="checkbox"
                                aria-label={String(index + 1)}
                                checked={marked.has(index)}
                                onchange={() => { toggleMark(index) }}
                            />
                        </td>
                        {#each sides as side (side)}
                            {#if side === 'b'}
                                <td class="arrow">
                                    {#if standings[index] === 'equal'}
                                        {@render glyph('equal')}
                                    {:else}
                                        {@const direction = directions[index] ?? null}
                                        <Button
                                            size="mini"
                                            aria-label={tString(direction === null ? 'multiRename.tags.compare.noCopy' : direction === 'toB' ? 'multiRename.tags.compare.toB' : 'multiRename.tags.compare.toA')}
                                            onclick={() => { point([index], nextChoice(direction)) }}
                                        >
                                            {@render glyph(direction ?? 'differ')}
                                        </Button>
                                    {/if}
                                </td>
                            {/if}
                            <td class="number">{pair[side]?.track ?? ''}</td>
                            <td class="title" title={pair[side]?.fileName}>
                                {pair[side] ? (pair[side].title ?? pair[side].fileName) : ''}{pair[side]?.changed ? ' •' : ''}
                            </td>
                            <td class="number">
                                {pair[side]?.durationMs != null ? time(pair[side].durationMs / 1000) : ''}
                            </td>
                        {/each}
                    </tr>
                {/each}
            </tbody>
        </table>
    </div>

    <div class="fields">
        <table>
            <thead>
                <tr>
                    <th>{tString('multiRename.tags.compare.copyField')}</th>
                    <th>A</th>
                    <th></th>
                    <th>B</th>
                </tr>
            </thead>
            <tbody>
                {#each TAG_FIELDS as field (field)}
                    {@const left = valueAt('a', field, cursor)}
                    {@const right = valueAt('b', field, cursor)}
                    {@const arrow = fieldArrow(field, left, right)}
                    <tr class:differs={left !== right}>
                        <td>
                            <label>
                                <input
                                    type="checkbox"
                                    checked={!skipped.has(field)}
                                    onchange={() => { if (skipped.has(field)) skipped.delete(field); else skipped.add(field) }}
                                />
                                {tString(FIELD_LABELS[field])}
                            </label>
                        </td>
                        <td class:overwritten={arrow === 'toA'}>{left}</td>
                        <td class="arrow">{@render glyph(arrow)}</td>
                        <td class:overwritten={arrow === 'toB'}>{right}</td>
                    </tr>
                {/each}
            </tbody>
        </table>
    </div>

    {#if playing}
        <div class="player">
            <span>{time(players[audible].position)}</span>
            <div class="seek">
                <Slider
                    value={players[audible].position}
                    min={0}
                    max={Math.max(1, players[audible].duration)}
                    step={1}
                    onChange={seek}
                    ariaLabel={tString('multiRename.tags.play.position')}
                />
            </div>
            <span>{time(players[audible].duration)}</span>
        </div>
    {/if}

    <footer>
        <Button size="mini" onclick={() => { if (playing) stop(); else play(cursor) }}>
            {tString(playing ? 'multiRename.tags.play.stop' : 'multiRename.tags.compare.play')}
        </Button>
        {#each sides as side (side)}
            <Button size="mini" variant={audible === side ? 'primary' : 'secondary'} onclick={() => { listen(side) }}>
                {tString('multiRename.tags.compare.listen', { side: side.toUpperCase() })}
            </Button>
        {/each}
        <span class="spacer"></span>
        <Button size="mini" disabled={b.view?.editable !== true} onclick={() => { point(chosen, 'toB') }}>A → B</Button>
        <Button size="mini" disabled={a.view?.editable !== true} onclick={() => { point(chosen, 'toA') }}>B → A</Button>
        <Button size="mini" variant="primary" disabled={arrowCount === 0} onclick={() => void applyArrows()}>
            {tString('multiRename.tags.compare.apply', { count: formatInteger(arrowCount) })}
        </Button>
        <span class="spacer"></span>
        {#each sides as side (side)}
            <Button size="mini" disabled={states[side].view?.dirty !== true} onclick={() => { stop(); writing = side }}>
                {tString('multiRename.tags.compare.write', { side: side.toUpperCase() })}
            </Button>
        {/each}
    </footer>
</div>

{#snippet glyph(kind: 'toB' | 'toA' | 'equal' | 'differ' | 'none')}
    {#if kind === 'toB'}
        <span class="to-b"><Icon name="arrow-right" size={14} aria-hidden="true" /></span>
    {:else if kind === 'toA'}
        <span class="to-a"><Icon name="arrow-left" size={14} aria-hidden="true" /></span>
    {:else}
        <span class="quiet">{kind === 'equal' ? '=' : kind === 'differ' ? '≠' : ''}</span>
    {/if}
{/snippet}

{#if writing !== null}
    <WriteDialog tags={states[writing]} mode="write" onWriting={stop} onClose={() => (writing = null)} />
{/if}

<style>
    .compare {
        display: flex;
        flex-direction: column;
        gap: var(--spacing-sm);
        height: 100vh;
        overflow: hidden;
        padding: var(--spacing-sm);
        box-sizing: border-box;
    }

    header,
    footer,
    .player {
        display: flex;
        align-items: center;
        gap: var(--spacing-sm);
    }

    header span {
        color: var(--color-text-secondary);
        font-size: var(--font-size-sm);
    }

    /* The two tables share what's left and scroll; the header, the player and the buttons never leave the window. */
    header,
    footer,
    .player {
        flex-shrink: 0;
    }

    footer {
        flex-wrap: wrap;
    }

    .tracks {
        flex: 3 1 0;
        min-height: 0;
        overflow: auto;
    }

    .fields {
        flex: 2 1 0;
        min-height: 0;
        overflow: auto;
    }

    thead th {
        position: sticky;
        top: 0;
        background: var(--color-bg-primary);
    }

    .arrow {
        width: 3em;
        text-align: center;
    }

    .to-b {
        color: var(--color-success-text);
    }

    .to-a {
        color: var(--color-accent);
    }

    .quiet {
        color: var(--color-text-secondary);
    }

    td.overwritten {
        text-decoration: line-through;
        text-decoration-color: var(--color-text-secondary);
    }

    table {
        width: 100%;
        table-layout: auto;
        border-collapse: collapse;
        font-size: var(--font-size-sm);
    }

    th,
    td {
        padding: var(--spacing-xxs) var(--spacing-xs);
        text-align: left;
    }

    .number {
        white-space: nowrap;
        font-variant-numeric: tabular-nums;
    }

    tr.cursor {
        outline: 1px solid var(--color-accent);
    }

    tr.differs td {
        color: var(--color-warning-text);
    }

    .seek,
    .spacer {
        flex: 1;
    }
</style>
