<script lang="ts">
    /**
     * Two sources of the same audio side by side: tracks paired by order, the cursor pair's tags field by field, both
     * tracks playing in parallel with one of them audible, and copying tags either way. A copy is a pending edit; each
     * side writes through the Write dialog. Keys: ↑↓ move, Space marks, ⌘A marks all, ⌥Space plays, ⌥A / ⌥B picks the
     * audible side, ⌥→ / ⌥← copy, Escape goes back.
     */
    import { onDestroy, untrack } from 'svelte'
    import { SvelteSet } from 'svelte/reactivity'
    import { tString } from '#lib/intl/messages.svelte.js'
    import Button from '#lib/ui/Button.svelte'
    import Slider from '#lib/ui/Slider.svelte'
    import type { PathValues, TagField } from '#lib/ipc/bindings.js'
    import WriteDialog from './WriteDialog.svelte'
    import { FIELD_LABELS, TAG_FIELDS } from './field-labels'
    import { durationsDiffer, pairTracks, planCopy, type CompareSide } from './compare'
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

    async function copy(from: CompareSide): Promise<void> {
        const to = from === 'a' ? 'b' : 'a'
        if (states[to].view?.editable !== true) return
        const fields = TAG_FIELDS.filter((field) => !skipped.has(field))
        const source = fields.map((field) => ({ field, values: values[from][field] ?? [] }))
        const edits = planCopy({ pairs, rows: chosen, from, source })
        if (edits.length > 0) await states[to].edit(edits)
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
        else if (option && e.code === 'ArrowRight') void copy('a')
        else if (option && e.code === 'ArrowLeft') void copy('b')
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
        <span>{tString('multiRename.tags.compare.keys', { option: '⌥' })}</span>
    </header>

    <div class="tracks">
        <table>
            <thead>
                <tr>
                    <th></th>
                    <th colspan="3">A</th>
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
                    <th>B</th>
                </tr>
            </thead>
            <tbody>
                {#each TAG_FIELDS as field (field)}
                    {@const left = valueAt('a', field, cursor)}
                    {@const right = valueAt('b', field, cursor)}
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
                        <td>{left}</td>
                        <td>{right}</td>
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
        <Button size="mini" disabled={b.view?.editable !== true} onclick={() => void copy('a')}>A → B</Button>
        <Button size="mini" disabled={a.view?.editable !== true} onclick={() => void copy('b')}>B → A</Button>
        <span class="spacer"></span>
        {#each sides as side (side)}
            <Button size="mini" disabled={states[side].view?.dirty !== true} onclick={() => { stop(); writing = side }}>
                {tString('multiRename.tags.compare.write', { side: side.toUpperCase() })}
            </Button>
        {/each}
    </footer>
</div>

{#if writing !== null}
    <WriteDialog tags={states[writing]} mode="write" onWriting={stop} onClose={() => (writing = null)} />
{/if}

<style>
    .compare {
        display: flex;
        flex-direction: column;
        gap: var(--spacing-sm);
        height: 100vh;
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

    .tracks {
        flex: 3;
        overflow: auto;
    }

    .fields {
        flex: 2;
        overflow: auto;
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
