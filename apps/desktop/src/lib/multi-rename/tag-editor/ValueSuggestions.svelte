<script lang="ts">
    /**
     * The list of earlier values under the value editor's box (`TagValueEditor`). It is the box's listbox, never a
     * control that takes focus: the input stays focused and names the highlighted entry through
     * `aria-activedescendant`, so typing is never interrupted. Clicking an entry takes it (`onPick`) without the box
     * losing focus (mousedown is held back). Nothing here is taken unless the user picks it.
     */
    import { tString } from '#lib/intl/messages.svelte.js'

    interface Props {
        items: string[]
        /** The highlighted entry's index, or `null` when none is (Enter then commits the typed text). */
        active: number | null
        /** The list's id; each option is `${listId}-${index}`. */
        listId: string
        onPick: (value: string) => void
    }

    const { items, active, listId, onPick }: Props = $props()
</script>

<ul class="suggestions" id={listId} role="listbox" aria-label={tString('multiRename.tags.editor.suggestions')}>
    {#each items as item, index (item)}
        <!-- A mouse click picks; the keyboard goes through the box (↓/↑ and Enter/Tab), so options aren't tab stops. -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <li
            id="{listId}-{String(index)}"
            class="suggestion"
            class:active={active === index}
            role="option"
            aria-selected={active === index}
            onmousedown={(event) => {
                event.preventDefault()
            }}
            onclick={() => {
                onPick(item)
            }}
        >
            {item}
        </li>
    {/each}
</ul>

<style>
    .suggestions {
        margin: var(--spacing-xxs) 0 0;
        padding: var(--spacing-xxs);
        list-style: none;
        background: var(--color-bg-primary);
        border-radius: var(--radius-sm);
        box-shadow: var(--shadow-tooltip), 0 0 0 1px var(--color-border-strong);
        font-size: var(--font-size-sm); /* allowed-typography: Tags editor compact text, kept hand-rolled until it moves to .type-* classes */
        line-height: var(--font-line-height-normal);
    }

    .suggestion {
        padding: var(--spacing-xxs) var(--spacing-sm);
        border-radius: var(--radius-sm);
        color: var(--color-text-primary);
        cursor: default;
        white-space: normal;
        overflow-wrap: anywhere;
    }

    .suggestion:hover,
    .suggestion.active {
        background: var(--color-accent-subtle);
    }
</style>
