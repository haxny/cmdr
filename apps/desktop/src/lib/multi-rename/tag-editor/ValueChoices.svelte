<script lang="ts">
    /**
     * The picker of a «multiple values» row: a mini button that opens a list of the distinct values the files hold,
     * each with how many files carry it. A pick only fills the open field's box (`onPick`); nothing is written until the
     * user presses Enter in the box and then Write. A field that holds several values (`multi`: Artist, Genre, ...) gets
     * checkboxes: Space ticks, Enter hands over every ticked value as one list (the focused one when none is ticked).
     * A single-value field picks exactly one. "Change…" (F2 on an item) renames one value on every file that holds it,
     * through `onChange`, an ordinary pending edit.
     *
     * The list and its button carry `data-tag-choices`, so the box they fill knows a focus move to them isn't a click
     * away (`TagValueEditor`'s `keepsOpen`).
     */
    import { tick } from 'svelte'
    import { tString } from '#lib/intl/messages.svelte.js'
    import { formatInteger } from '#lib/intl/number-format.js'
    import type { ValueCount } from '#lib/ipc/bindings.js'
    import { claimKey } from '#lib/shortcuts/claim-key.js'
    import Button from '#lib/ui/Button.svelte'
    import Popover from '#lib/ui/Popover.svelte'
    import TextInput from '#lib/ui/TextInput.svelte'
    import { PLAIN_TEXT_ATTRS } from './plain-text-attrs'
    import { formatFieldValue } from './shared-field-input'

    interface Props {
        /** The field's display name, like Album. */
        field: string
        choices: ValueCount[]
        disabled: boolean
        /** The field holds several values: items get checkboxes. */
        multi?: boolean
        /** The values picked (one choice's, or every ticked choice's, each once): they fill the open box. */
        onPick: (values: string[]) => void
        /** Renames the value `from` to `to` on the files that hold it. Absent: no «Change…». */
        onChange?: (change: { from: string; to: string }) => void
        /** The list closed: focus goes back to the box it fills. */
        onClosed?: () => void
    }

    const { field, choices, disabled, multi = false, onPick, onChange, onClosed }: Props = $props()

    let anchor = $state<HTMLElement>()
    let open = $state(false)
    let list = $state<HTMLElement>()
    let ticked = $state<boolean[]>([])
    let active = $state(0)
    /** The item being renamed, and the text typed for it. */
    let changing = $state<{ index: number; text: string } | null>(null)

    const label = $derived(tString('multiRename.tags.choices.label', { field }))
    const items = $derived(
        choices.map((choice) => {
            const { text } = formatFieldValue({ same: choice.values })
            return {
                values: choice.values,
                files: choice.files,
                // Only a single value can be renamed: a list is a combination of values, not one value.
                renameable: choice.values.length === 1 && choice.values[0]?.trim() !== '',
                text: tString('multiRename.tags.choices.item', {
                    value: text === '' ? tString('multiRename.tags.choices.empty') : text,
                    countText: formatInteger(choice.files),
                }),
            }
        }),
    )
    const canChange = $derived(onChange !== undefined && items.at(active)?.renameable === true)
    const tickedCount = $derived(ticked.filter(Boolean).length)

    function close(): void {
        open = false
        changing = null
        void tick().then(() => {
            if (onClosed) onClosed()
            else anchor?.focus()
        })
    }

    function pick(values: string[]): void {
        close()
        onPick(values)
    }

    /** Every ticked item's values, each once, in list order; the focused item's when none is ticked. */
    function pickTicked(): void {
        const chosen = items.filter((_, index) => ticked[index])
        const from = chosen.length > 0 ? chosen : items.slice(active, active + 1)
        pick([...new Set(from.flatMap((item) => item.values))])
    }

    function startChange(index: number): void {
        const item = items.at(index)
        if (onChange === undefined || item === undefined || !item.renameable) return
        changing = { index, text: item.values[0] ?? '' }
    }

    function applyChange(): void {
        const now = changing
        const item = now === null ? undefined : items.at(now.index)
        if (now === null || item === undefined || onChange === undefined) return
        const from = item.values[0] ?? ''
        const to = now.text.trim()
        close()
        // Same text changes nothing; empty would remove the value from those files, which is Clear's job.
        if (to !== '' && to !== from) onChange({ from, to })
    }

    /** A key that acts on item `index`: tick, apply, or rename. Returns whether it was one. */
    function answerActionKey(event: KeyboardEvent, index: number): boolean {
        // Plain keys only: ⌘⏎ and the like are the window's, which an open list holds back.
        if (event.metaKey || event.ctrlKey || event.altKey) return false
        if (event.key === ' ' && multi) {
            ticked[index] = !ticked[index]
        } else if (event.key === 'Enter' && multi) {
            pickTicked()
        } else if (event.key === 'Enter' || event.key === ' ') {
            pick(items.at(index)?.values ?? [])
        } else if (event.key === 'F2') {
            startChange(index)
        } else {
            return false
        }
        claimKey(event)
        return true
    }

    function onOptionKey(event: KeyboardEvent, index: number): void {
        if (answerActionKey(event, index)) return
        const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0
        if (step === 0) return
        claimKey(event)
        const options = [...(list?.querySelectorAll<HTMLElement>('[role="option"]') ?? [])]
        options.at((index + step + options.length) % options.length)?.focus()
    }

    function onChangeKey(event: KeyboardEvent): void {
        if (event.key === 'Enter') {
            claimKey(event)
            applyChange()
        } else if (event.key === 'Escape') {
            // Only the rename closes; the list stays.
            claimKey(event)
            const index = changing?.index ?? 0
            changing = null
            void tick().then(() => {
                list?.querySelectorAll<HTMLElement>('[role="option"]')[index]?.focus()
            })
        }
    }

    function focusInput(node: HTMLElement): void {
        void tick().then(() => {
            node.querySelector('input')?.focus()
            node.querySelector('input')?.select()
        })
    }
</script>

<!-- The open box keeps focus on a press here (WebKit gives a clicked button none, which would read as a click away). -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<span class="trigger" data-tag-choices="" onmousedown={(event: MouseEvent) => { event.preventDefault() }}>
<Button
    size="mini"
    {disabled}
    aria-label={label}
    aria-expanded={open}
    onclick={(event: MouseEvent) => {
        anchor = event.currentTarget as HTMLElement
        if (open) close()
        else {
            ticked = []
            active = 0
            changing = null
            open = true
        }
    }}
>
    {tString('multiRename.tags.choices.button')}
</Button>
</span>

{#if anchor}
    <Popover {anchor} {open} ariaLabel={label} surface="solid" onClose={close}>
        <ul
            class="choices"
            role="listbox"
            aria-label={label}
            aria-multiselectable={multi ? 'true' : undefined}
            data-tag-choices=""
            bind:this={list}
        >
            {#each items as item, index (index)}
                <li
                    class="choice"
                    class:is-ticked={ticked[index]}
                    role="option"
                    aria-selected={multi ? Boolean(ticked[index]) : false}
                    tabindex="0"
                    onfocus={() => { active = index }}
                    onclick={() => {
                        if (multi) ticked[index] = !ticked[index]
                        else pick(item.values)
                    }}
                    onkeydown={(event) => { onOptionKey(event, index) }}
                >
                    {#if multi}<span class="box" aria-hidden="true">{ticked[index] ? '☑' : '☐'}</span>{/if}
                    {item.text}
                </li>
            {/each}
        </ul>
        {#if changing !== null}
            {@const now = changing}
            {@const item = items.at(now.index)}
            <div class="change" data-tag-choices="" use:focusInput>
                <label for="tag-choices-change">
                    {tString('multiRename.tags.choices.changeTo', { value: item?.values[0] ?? '' })}
                </label>
                <TextInput
                    id="tag-choices-change"
                    bind:value={now.text}
                    onkeydown={onChangeKey}
                    {...PLAIN_TEXT_ATTRS}
                />
                <span class="count">
                    {tString('multiRename.tags.choices.changeCount', {
                        count: item?.files ?? 0,
                        countText: formatInteger(item?.files ?? 0),
                    })}
                </span>
                <Button size="mini" variant="primary" onclick={applyChange}>{tString('multiRename.tags.choices.changeApply')}</Button>
            </div>
        {:else}
            <div class="footer" data-tag-choices="">
                {#if multi}
                    <Button size="mini" onclick={pickTicked}>
                        {tString('multiRename.tags.choices.useTicked', { count: tickedCount, countText: formatInteger(tickedCount) })}
                    </Button>
                {/if}
                {#if onChange !== undefined}
                    <Button size="mini" disabled={!canChange} onclick={() => { startChange(active) }}>
                        {tString('multiRename.tags.choices.change')}
                    </Button>
                {/if}
            </div>
        {/if}
    </Popover>
{/if}

<style>
    .trigger {
        display: contents;
    }

    .choices {
        margin: 0;
        padding: 0;
        list-style: none;
    }

    .choice {
        padding: var(--spacing-xxs) var(--spacing-sm);
        border-radius: var(--radius-sm);
        cursor: default;
    }

    .box {
        margin-right: var(--spacing-xs);
    }

    .footer,
    .change {
        display: flex;
        align-items: center;
        gap: var(--spacing-xs);
        margin-top: var(--spacing-xs);
    }

    .footer:empty {
        display: none;
    }

    .count {
        color: var(--color-text-secondary);
    }

    .choice.is-ticked {
        background: var(--color-accent-subtle);
    }

    .choice:hover,
    .choice:focus-visible {
        background: var(--color-accent-subtle);
    }
</style>
