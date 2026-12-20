<script lang="ts">
    /**
     * The grab edge on the right of a Tracks-pane column header: drag it to resize (pointer capture, so the drag
     * follows the mouse out of the header), double-click or Enter to fit the column to its widest cell, ← / → to
     * nudge it (⇧ for a big step). A focusable `separator` with a value, the window-splitter pattern, so Tab reaches
     * it and a screen reader hears the width. The pane owns the widths: this only reports what the user did.
     */
    import { tString } from '#lib/intl/messages.svelte.js'
    import { tooltip } from '#lib/tooltip/tooltip.js'

    interface Props {
        /** The column's header text, for the spoken name. */
        label: string
        /** The column's width on screen now, in px. */
        width: number
        min: number
        max: number
        /** A drag began: the pane snapshots the column widths. */
        onBegin: () => void
        /** The pointer is `dx` px from where the drag began. */
        onDragBy: (dx: number) => void
        /** The drag ended (or was cancelled): the pane remembers the widths. */
        onEnd: () => void
        /** A key step of `delta` px. */
        onNudge: (delta: number) => void
        /** Double-click or Enter: fit the column. */
        onFit: () => void
    }

    const { label, width, min, max, onBegin, onDragBy, onEnd, onNudge, onFit }: Props = $props()

    const STEP = 8
    const BIG_STEP = 32
    let startX: number | null = null

    function onpointerdown(e: PointerEvent): void {
        if (e.button !== 0) return
        e.preventDefault()
        e.stopPropagation()
        startX = e.clientX
        // jsdom (the unit tests) has no pointer capture.
        if (typeof (e.currentTarget as Element).setPointerCapture === 'function') {
            ;(e.currentTarget as Element).setPointerCapture(e.pointerId)
        }
        onBegin()
    }

    function onpointermove(e: PointerEvent): void {
        if (startX === null) return
        onDragBy(e.clientX - startX)
    }

    function finish(): void {
        if (startX === null) return
        startX = null
        onEnd()
    }

    function onkeydown(e: KeyboardEvent): void {
        if (e.metaKey || e.ctrlKey || e.altKey) return
        const step = e.shiftKey ? BIG_STEP : STEP
        if (e.key === 'ArrowLeft') onNudge(-step)
        else if (e.key === 'ArrowRight') onNudge(step)
        else if (e.key === 'Enter') onFit()
        else return
        e.preventDefault()
        e.stopPropagation()
    }
</script>

<!-- A focusable separator is an interactive widget (the window-splitter pattern); Svelte's lint doesn't know that. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<span
    class="col-resize"
    role="separator"
    aria-orientation="vertical"
    aria-label={tString('multiRename.tags.col.resize', { column: label })}
    aria-valuenow={Math.round(width)}
    aria-valuemin={min}
    aria-valuemax={max}
    tabindex="0"
    use:tooltip={{ text: tString('multiRename.tags.col.resizeTip') }}
    {onpointerdown}
    {onpointermove}
    onpointerup={finish}
    onpointercancel={finish}
    ondblclick={onFit}
    {onkeydown}
></span>

<style>
    /* Sits in the gap to the column's right, over both neighbours' edges, so it is easy to hit. */
    .col-resize {
        position: absolute;
        top: 0;
        right: calc(-1 * var(--spacing-sm) - 2px);
        bottom: 0;
        width: 8px;
        cursor: col-resize;
        touch-action: none;
        z-index: 1;
    }

    .col-resize::after {
        content: '';
        position: absolute;
        top: 20%;
        bottom: 20%;
        left: 3px;
        width: 1px;
        background: var(--color-border-subtle);
    }

    .col-resize:hover::after,
    .col-resize:focus-visible::after {
        background: var(--color-accent);
        width: 2px;
        left: 2px;
    }

    .col-resize:focus-visible {
        outline: none; /* allowed-focus-ring: the handle's accent line (::after, above) is the focus indicator */
    }
</style>
