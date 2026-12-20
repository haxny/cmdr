<script lang="ts">
    /**
     * The box F2 lays over a pane row, the way the file panes' inline rename does (`InlineRenameEditor`): it takes
     * focus with its text selected, Enter (or ⌘⏎) commits, Esc cancels, and leaving it (a click elsewhere) commits.
     * Like `EditableCell` it sends nothing when the text is unchanged, so Enter on an untouched «multiple values» box
     * never writes. Multiline for Comment and Description: ⌥Enter adds a line. Every key it acts on is claimed, so
     * Esc never reaches the window's `tags.close`.
     *
     * A text the row can't send (`blockedHint` answers why, e.g. the «multiple values» marker is still in it) keeps
     * the box open with that hint, on Enter and on a click away alike (the box takes focus back), so the typing is
     * never dropped without a word; Esc is the way to give it up. The hint follows the typing and goes once the text
     * can be sent. ⌘⏎ and ⌘S (`tags.write`) and ⌘⇧S (`tags.review`) commit like Enter and then reach the window, which acts. The pane
     * places the box (`place`) and moves it when the pane resizes; it scrolls itself into view on open and whenever
     * the hint appears, so neither a tall multiline box nor its hint near the pane's foot is cut off.
     */
    import { onMount, tick, untrack } from 'svelte'
    import { getAppLogger } from '#lib/logging/logger.js'
    import { tString } from '#lib/intl/messages.svelte.js'
    import { claimKey } from '#lib/shortcuts/claim-key.js'
    import { eventMatchesCommand } from '#lib/shortcuts/index.js'
    import type { EditorPlace } from './pane-cursor'
    import ValueSuggestions from './ValueSuggestions.svelte'
    import { PLAIN_TEXT_ATTRS } from './plain-text-attrs'

    interface Props {
        id?: string
        /** The text the row holds; the box starts with it. */
        value: string
        /**
         * A character typed on the row to open the box (spreadsheet style): the box starts with exactly it, caret at
         * the end, nothing selected, instead of `value` selected.
         */
        seed?: string
        ariaLabel: string
        /** ⌥Enter adds a line (Comment, Description). */
        multiline?: boolean
        /**
         * The value is long (it doesn't fit its cell, or already has line breaks): a larger wrapping panel with the
         * keys named under it, instead of a box the size of the cell. Enter still saves; ⌥Enter adds a line only
         * when `multiline`.
         */
        large?: boolean
        invalid?: boolean
        describedBy?: string
        /** Where the box sits over its row, in the scroller's coordinates. */
        place?: EditorPlace
        /** Why `text` can't be sent as it is, or `null` when it can. Enter then keeps the box open with the words. */
        blockedHint?: (text: string) => string | null
        /** A secondary line under the box that follows the typing (e.g. how many values), or `null` for none. */
        hintOf?: (text: string) => string | null
        /**
         * Earlier values that fit the typing (`suggestionsFor`), listed under the box. Nothing is taken unless the user
         * moves to an entry with ↓/↑: then Enter takes it and commits, Tab takes it and keeps the box open. Enter with
         * no entry highlighted commits the typed text; Esc closes the list first, a second Esc cancels.
         */
        suggestions?: (text: string) => string[]
        /** `typed` with `value` taken in (the last ";" segment replaced); the value itself by default. */
        applySuggestion?: (taken: { typed: string; value: string }) => string
        /** Called with the typed text, only when it differs from `value`. */
        onCommit: (text: string) => void | Promise<void>
        /**
         * The box is done (committed or cancelled); the pane drops it. `refocus`: focus went nowhere else (a key closed
         * it, or a click on no control), so the pane takes it back.
         */
        onClose: (refocus: boolean) => void
        /**
         * Tab (`backwards`: ⇧Tab) in the box: the text is committed like Enter does, then the pane opens the next (or
         * previous) field's box. Without it Tab isn't taken here, and the browser moves focus to the next control in the
         * page (the cover area), leaving the field list.
         */
        onTab?: (backwards: boolean) => void
        /**
         * Whether focus moving to `to` is the pane's own helper (the value picker) rather than a click away: the box then
         * stays open and doesn't commit, so a pick can fill it.
         */
        keepsOpen?: (to: EventTarget | null) => boolean
    }

    const {
        id,
        value,
        seed,
        ariaLabel,
        multiline = false,
        large = false,
        invalid = false,
        describedBy,
        place,
        blockedHint,
        hintOf,
        suggestions,
        applySuggestion = ({ value }: { typed: string; value: string }) => value,
        onCommit,
        onClose,
        onTab,
        keepsOpen,
    }: Props = $props()

    const log = getAppLogger('tagEditor')
    const uid = $props.id()
    const hintId = `${uid}-hint`
    const keysId = `${uid}-keys`
    const noteId = `${uid}-note`
    const tall = $derived(multiline || large)

    let draft = $state(untrack(() => seed ?? value))
    let box = $state<HTMLInputElement | HTMLTextAreaElement>()
    let frame = $state<HTMLElement>()
    let hint = $state<string | null>(null)
    let done = false
    /** The box opened empty for a dead key and nothing was typed: closing it sends nothing (it never clears the row). */
    let untouched = untrack(() => seed === '')

    const note = $derived(hintOf?.(draft) ?? null)
    /** The list was closed with Esc; typing opens it again. */
    let listClosed = $state(false)
    /** The highlighted suggestion; `null` when the user hasn't moved to one. */
    let highlight = $state<number | null>(null)
    const items = $derived(listClosed || suggestions === undefined || tall ? [] : suggestions(draft))
    const listId = `${uid}-suggestions`
    const listShown = $derived(items.length > 0)
    const activeIndex = $derived(highlight !== null && highlight < items.length ? highlight : null)
    const describedByAll = $derived(
        [
            describedBy,
            large ? keysId : undefined,
            note === null ? undefined : noteId,
            hint === null ? undefined : hintId,
        ]
            .filter(Boolean)
            .join(' ') || undefined,
    )

    /** Brings the whole frame (box and hint) into the scroller's view. jsdom has no `scrollIntoView`. */
    function reveal(): void {
        if (frame && typeof frame.scrollIntoView === 'function') frame.scrollIntoView({ block: 'nearest' })
    }

    onMount(() => {
        box?.focus()
        if (seed === undefined) box?.select()
        else box?.setSelectionRange(draft.length, draft.length)
        reveal()
    })

    // The hint grows the frame: show it, not only the box.
    $effect(() => {
        if (hint === null) return
        void tick().then(reveal)
    })

    /** Why the text typed so far can't be sent, or `null`; an untouched value is never refused (it sends nothing). */
    function refusal(text: string): string | null {
        return text === value ? null : (blockedHint?.(text) ?? null)
    }

    function finish(commit: boolean, refocus = true): void {
        if (done) return
        done = true
        if (commit && draft !== value && !(untouched && draft === '')) {
            // A refused edit is the state's to word; here it is only logged, by kind, never the text.
            void new Promise<void>((resolve) => {
                resolve(onCommit(draft))
            }).catch((e: unknown) => {
                log.warn("a tag edit didn't go through: {reason}", { reason: e instanceof Error ? e.name : typeof e })
            })
        }
        onClose(refocus)
    }

    /** Enter: commits, unless the text can't be sent as it is; then the box stays and says why. */
    function tryCommit(): boolean {
        const why = refusal(draft)
        if (why === null) finish(true)
        else hint = why
        return why === null
    }

    /** ⌥Enter in a multiline box: a new line at the caret, replacing any selected text. */
    function insertLine(el: HTMLTextAreaElement): void {
        el.setRangeText('\n', el.selectionStart, el.selectionEnd, 'end')
        draft = el.value
    }

    /** What an Enter means here: ⌥Enter a new line (multiline only), Enter or ⌘⏎ the commit. */
    function enterKind(e: KeyboardEvent): 'line' | 'commit' | null {
        const lineEnter = e.key === 'Enter' && e.altKey && !e.shiftKey && !e.metaKey && !e.ctrlKey
        if (multiline && lineEnter) return 'line'
        const plainEnter = e.key === 'Enter' && !e.altKey && !e.shiftKey && !e.metaKey && !e.ctrlKey
        return plainEnter || eventMatchesCommand(e, 'multiRename.rename') ? 'commit' : null
    }

    /** Takes `value` into the text (the last ";" segment), caret at the end; the list closes until the next typing. */
    function takeInto(value: string): void {
        draft = applySuggestion({ typed: draft, value })
        highlight = null
        listClosed = true
        void tick().then(() => {
            box?.setSelectionRange(draft.length, draft.length)
        })
    }

    /** ↓/↑: the highlight moves through the list, wrapping round. */
    function moveHighlight(step: 1 | -1): void {
        const from = activeIndex ?? (step === 1 ? -1 : items.length)
        highlight = (from + step + items.length) % items.length
    }

    /** What each key means while the list shows, or `null` when the key isn't the list's. */
    function suggestionAction(e: KeyboardEvent, picked: string | undefined): (() => void) | null {
        if (e.key === 'ArrowDown') return () => { moveHighlight(1) }
        if (e.key === 'ArrowUp') return () => { moveHighlight(-1) }
        if (e.key === 'Escape') return () => {
            listClosed = true
            highlight = null
        }
        if (picked === undefined) return null
        if (e.key === 'Tab') return () => { takeInto(picked) }
        if (e.key === 'Enter') return () => {
            takeInto(picked)
            tryCommit()
        }
        return null
    }

    /** The list's keys while it shows; `true` when the key was one of them and is claimed. */
    function suggestionKey(e: KeyboardEvent): boolean {
        if (!listShown || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return false
        const action = suggestionAction(e, activeIndex === null ? undefined : items.at(activeIndex))
        if (action === null) return false
        claimKey(e)
        action()
        return true
    }

    function onkeydown(e: KeyboardEvent): void {
        if (e.isComposing) return
        if (suggestionKey(e)) return
        if (eventMatchesCommand(e, 'tags.write') || eventMatchesCommand(e, 'tags.review')) {
            // ⌘⏎ / ⌘S (write) or ⌘⇧S (review): committed, the key goes on to the window, which acts; refused, it stops
            // here with the hint. Before the Enter kinds, so ⌘⏎ commits once and writes once.
            if (!tryCommit()) claimKey(e)
            return
        }
        if (e.key === 'Tab' && onTab !== undefined && !e.altKey && !e.metaKey && !e.ctrlKey) {
            // Committed, the box closes and the pane opens the neighbour's; refused, it stays with its hint.
            claimKey(e)
            if (tryCommit()) onTab(e.shiftKey)
            return
        }
        const enter = enterKind(e)
        if (enter === 'line' && box instanceof HTMLTextAreaElement) {
            claimKey(e)
            insertLine(box)
        } else if (enter === 'commit') {
            claimKey(e)
            tryCommit()
        } else if (e.key === 'Escape') {
            claimKey(e)
            finish(false)
        }
    }

    /** Typing: a shown hint follows the text, and goes once the text can be sent. */
    function oninput(e: Event): void {
        untouched = false
        listClosed = false
        highlight = null
        if (hint === null) return
        const target = e.currentTarget
        if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) hint = refusal(target.value)
    }

    /** A dialog is up (or focus went into one): it owns focus, and taking it back would fight its focus trap. */
    function dialogHasFocus(to: EventTarget | null): boolean {
        if (to instanceof Element && to.closest('[role="dialog"], [role="alertdialog"]') !== null) return true
        return document.querySelector('[role="dialog"], [role="alertdialog"]') !== null
    }

    /**
     * A click away commits; a text that can't be sent keeps the box with the hint and takes focus back, unless a
     * dialog took it (the box stays open with its text and hint behind the dialog).
     */
    function onblur(e: FocusEvent): void {
        if (done || keepsOpen?.(e.relatedTarget) === true) return
        const why = refusal(draft)
        if (why === null) {
            finish(true, e.relatedTarget === null)
            return
        }
        hint = why
        if (dialogHasFocus(e.relatedTarget)) return
        setTimeout(() => {
            if (!done && box?.isConnected === true && !dialogHasFocus(null)) box.focus()
        }, 0)
    }

    /**
     * Something else is about to act (a key of the bar, a tool): sends the text as Enter does and closes the box, or,
     * when the text can't be sent, keeps it open with the hint and answers `false`, so the caller doesn't act.
     */
    /** Puts `text` in the box (a pick from the value list), caret at its end, and takes focus back. Nothing is sent. */
    export function setText(text: string): void {
        untouched = false
        draft = text
        hint = refusal(text)
        void tick().then(() => {
            box?.focus()
            box?.setSelectionRange(text.length, text.length)
        })
    }

    /** Takes focus back into the box (the value list closed). */
    export function focusBox(): void {
        box?.focus()
    }

    export function commit(): boolean {
        if (done) return true
        return tryCommit()
    }
</script>

<div
    bind:this={frame}
    class="tag-value-frame"
    class:large
    style:top={place ? `${String(place.top)}px` : undefined}
    style:left={place ? `${String(place.left)}px` : undefined}
    style:width={place ? `${String(place.width)}px` : undefined}
>
    {#if tall}
        <!-- eslint-disable-next-line cmdr/prefer-ui-primitive -- laid over a pane row like the inline rename field: it takes the row's font and box, which the framed `TextArea` (its padding, radius, ring) can't. -->
        <textarea
            bind:this={box}
            bind:value={draft}
            {id}
            class="tag-value-editor multiline"
            class:large
            style:min-height={place && !large ? `${String(place.height)}px` : undefined}
            aria-label={ariaLabel}
            aria-invalid={invalid ? 'true' : undefined}
            aria-describedby={describedByAll}
            rows={large ? 8 : 4}
            {onkeydown}
            {oninput}
            {onblur}
            {...PLAIN_TEXT_ATTRS}
        ></textarea>
    {:else}
        <!-- eslint-disable-next-line cmdr/prefer-ui-primitive -- laid over a pane row like the inline rename field (`InlineRenameEditor`): it takes the row's height and font, which the framed `TextInput`'s padding would break. -->
        <input
            bind:this={box}
            bind:value={draft}
            {id}
            type="text"
            class="tag-value-editor"
            style:height={place ? `${String(place.height)}px` : undefined}
            aria-label={ariaLabel}
            aria-invalid={invalid ? 'true' : undefined}
            aria-describedby={describedByAll}
            role={suggestions === undefined ? undefined : 'combobox'}
            aria-autocomplete={suggestions === undefined ? undefined : 'list'}
            aria-expanded={suggestions === undefined ? undefined : listShown}
            aria-controls={listShown ? listId : undefined}
            aria-activedescendant={activeIndex === null ? undefined : `${listId}-${String(activeIndex)}`}
            {onkeydown}
            {oninput}
            {onblur}
            {...PLAIN_TEXT_ATTRS}
        />
    {/if}
    {#if listShown}
        <ValueSuggestions {items} active={activeIndex} {listId} onPick={takeInto} />
    {/if}
    {#if large}
        <p class="tag-value-keys" id={keysId}>
            {tString(multiline ? 'multiRename.tags.editor.largeKeysLine' : 'multiRename.tags.editor.largeKeys')}
        </p>
    {/if}
    {#if note !== null}
        <p class="tag-value-note" id={noteId}>{note}</p>
    {/if}
    {#if hint !== null}
        <p class="tag-value-hint" id={hintId} role="status">{hint}</p>
    {/if}
</div>

<style>
    .tag-value-frame {
        position: absolute;
        z-index: 1;
        /* Room under the box when it's the last thing in the scroller, so `scrollIntoView` shows all of it. */
        padding-bottom: var(--spacing-xs);
    }

    /*
     * The editor IS the cell: the cell's font, size, weight, letter spacing and left edge (`font: inherit`, no inline
     * padding, no border width, so nothing shifts when it opens), its box from `place`, and the cell's own block
     * padding (`.cut`'s descender room) so the baseline stays. Focus is the inline rename field's accent glow, drawn
     * inset so it stays inside the cell box.
     */
    .tag-value-editor {
        display: block;
        box-sizing: border-box;
        width: 100%;
        /* Never thinner than a line of text plus its padding, whatever box the pane sends: a typed text must show. */
        min-height: calc(1.2em + 0.4em);
        margin: 0;
        padding: 0.2em 0;
        font: inherit;
        letter-spacing: inherit;
        line-height: inherit;
        color: var(--color-text-primary);
        background: var(--color-bg-primary);
        border: 0;
        border-radius: var(--radius-sm);
        outline: none;
        box-shadow: inset 0 0 0 1px var(--color-accent), inset 0 0 6px 1px var(--color-accent);
        user-select: text;
        -webkit-user-select: text;
        cursor: text;
    }

    @media (prefers-reduced-motion: no-preference) {
        .tag-value-editor {
            animation: tag-value-glow 300ms ease-out;
        }
    }

    @keyframes tag-value-glow {
        from {
            box-shadow: inset 0 0 0 1px transparent, inset 0 0 0 0 transparent;
        }
    }

    .tag-value-editor.multiline {
        line-height: var(--font-line-height-normal);
        resize: none;
    }

    .tag-value-editor[aria-invalid='true'] {
        box-shadow: inset 0 0 0 1px var(--color-error), inset 0 0 6px 1px var(--color-error);
    }

    /* The long-value panel: it wraps the whole text, stands off the rows under it, and names its keys. */
    .tag-value-frame.large {
        z-index: 2;
        padding-bottom: 0;
        background: var(--color-bg-primary);
        border-radius: var(--radius-md);
        box-shadow: var(--shadow-tooltip), 0 0 0 1px var(--color-border-strong);
    }

    .tag-value-editor.large {
        padding: var(--spacing-xs) var(--spacing-sm);
        line-height: var(--font-line-height-normal);
        overflow-y: auto;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
    }

    .tag-value-keys {
        margin: 0;
        padding: var(--spacing-xxs) var(--spacing-sm);
        color: var(--color-text-secondary); /* allowed-typography: Tags editor compact text, kept hand-rolled until it moves to .type-* classes */
        font-size: var(--font-size-sm); /* allowed-typography: Tags editor compact text, kept hand-rolled until it moves to .type-* classes */
        line-height: var(--font-line-height-normal);
        white-space: normal;
    }

    .tag-value-note {
        margin: var(--spacing-xxs) 0 0;
        padding: 0 var(--spacing-xs);
        color: var(--color-text-secondary); /* allowed-typography: Tags editor compact text, kept hand-rolled until it moves to .type-* classes */
        font-size: var(--font-size-sm); /* allowed-typography: Tags editor compact text, kept hand-rolled until it moves to .type-* classes */
        line-height: var(--font-line-height-normal);
        white-space: normal;
    }

    .tag-value-hint {
        margin: var(--spacing-xxs) 0 0;
        padding: var(--spacing-xxs) var(--spacing-xs);
        border-radius: var(--radius-sm);
        background: var(--color-bg-secondary);
        color: var(--color-text-primary); /* allowed-typography: Tags editor compact text, kept hand-rolled until it moves to .type-* classes */
        font-size: var(--font-size-sm); /* allowed-typography: Tags editor compact text, kept hand-rolled until it moves to .type-* classes */
        line-height: var(--font-line-height-normal);
        white-space: normal;
    }
</style>
