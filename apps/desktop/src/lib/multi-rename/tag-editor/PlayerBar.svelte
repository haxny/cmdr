<script lang="ts">
    /**
     * The playing track under the panes: a stop button, its name, how far it is, a slider to jump with, what's left,
     * and its whole length. The length comes from the audio element, or the track's tag read until that knows it.
     */
    import { tString } from '#lib/intl/messages.svelte.js'
    import Slider from '#lib/ui/Slider.svelte'
    import { formatTrackLength } from './shared-field-input'

    interface Props {
        fileName: string
        /** Seconds played. */
        position: number
        /** Seconds the element reports, `0` while it doesn't know. */
        duration: number
        /** The tag read's length, the fallback. */
        readDurationMs: number | null
        onSeek: (seconds: number) => void
        onStop: () => void
    }

    const { fileName, position, duration, readDurationMs, onSeek, onStop }: Props = $props()

    const length = $derived(Math.floor(duration > 0 ? duration : (readDurationMs ?? 0) / 1000))
    const played = $derived(Math.min(Math.floor(position), length))
    const clock = (seconds: number) => formatTrackLength(seconds * 1000)
</script>

<div class="player-bar">
    <button type="button" class="stop" aria-label={tString('multiRename.tags.play.stop')} onclick={onStop}>■</button>
    <span class="name">{fileName}</span>
    <span class="time">{clock(played)}</span>
    <div class="seek">
        <Slider
            value={played}
            min={0}
            max={Math.max(1, length)}
            disabled={length === 0}
            onChange={onSeek}
            ariaLabel={tString('multiRename.tags.play.position')}
            ariaValueText={clock}
        />
    </div>
    <span class="time">−{clock(length - played)}</span>
    <span class="time total">{clock(length)}</span>
</div>

<style>
    .player-bar {
        display: flex;
        align-items: center;
        gap: var(--spacing-sm);
        padding: var(--spacing-xs) var(--spacing-sm);
        font-size: var(--font-size-sm);
    }

    .stop {
        background: none;
        border: none;
        color: inherit;
        padding: 0 var(--spacing-xs);
    }

    .name {
        max-width: 30%;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }

    .seek {
        flex: 1;
        min-width: 0;
    }

    .time {
        font-variant-numeric: tabular-nums;
        color: var(--color-text-secondary);
    }

    .total {
        color: var(--color-text-primary);
    }
</style>
