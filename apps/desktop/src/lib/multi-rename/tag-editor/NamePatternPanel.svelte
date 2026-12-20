<script lang="ts">
    /**
     * Reads tags out of the file names. The pattern is Mp3tag-style (`%track% - %title%`) or a regular expression with
     * named groups; Preview lists what it reads from each name (or that it doesn't match) and changes nothing, and
     * Take, which works only on the pattern last previewed, writes those values into the tags. The patterns taken
     * last are listed to pick again. A pattern the backend can't use is worded here, naming the unknown field.
     *
     * It opens ready: the last pattern taken (else `%track% %title%`) is in the box and previewed at once, and the
     * placeholders are listed with a sample each (a click inserts one at the caret). An error appears only for a
     * Preview or Take of the user's own text, never for the preview made on open.
     */
    import { onMount, tick } from 'svelte'
    import { tString } from '#lib/intl/messages.svelte.js'
    import type { NamePattern, NamePreviewRow } from '#lib/tauri-commands/index.js'
    import Button from '#lib/ui/Button.svelte'
    import TextInput from '#lib/ui/TextInput.svelte'
    import ToggleGroup from '#lib/ui/ToggleGroup.svelte'
    import { FIELD_LABELS } from './field-labels'
    import {
        DEFAULT_NAME_PATTERN,
        DEFAULT_REGEX_PATTERN,
        firstPattern,
        loadNamePatterns,
        patternForMode,
        rememberNamePattern,
    } from './name-pattern-history'
    import { NAME_PLACEHOLDERS, REGEX_EXAMPLE, patternErrorText } from './pattern-error-text'
    import { PLAIN_TEXT_ATTRS } from './plain-text-attrs'
    import type { TagEditorState, TagStateError } from './tag-editor-state.svelte'
    import type { RunScoped } from './tag-tools'

    interface Props {
        disabled: boolean
        state: TagEditorState
        runScoped: RunScoped
        /** Changes whenever the checked tracks (or the track list) change, which makes a preview stale. */
        scopeKey: string
    }

    const { disabled, state: tags, runScoped, scopeKey }: Props = $props()

    let mode = $state<NamePattern['kind']>('format')
    let text = $state(DEFAULT_NAME_PATTERN.pattern)
    let history = $state.raw<NamePattern[]>([])
    let previewed = $state.raw<{ pattern: NamePattern; rows: NamePreviewRow[]; scope: string[] | null; scopeKey: string } | null>(null)
    let failure = $state<string | null>(null)

    const current = $derived<NamePattern>({ kind: mode, pattern: text })
    const fresh = $derived(
        previewed !== null && previewed.pattern.kind === mode &&
            previewed.pattern.pattern === text &&
            previewed.scopeKey === scopeKey,
    )
    const edited = $derived(previewed !== null && !fresh)

    const modes = $derived([
        { value: 'format', label: tString('multiRename.tags.tools.name.modePattern') },
        { value: 'regex', label: tString('multiRename.tags.tools.name.modeRegex') },
    ])

    onMount(() => {
        void loadNamePatterns().then((loaded) => {
            // A pattern taken before the list arrives is already in front.
            history = history.length === 0 ? loaded : history
            // Still the stock text: nothing was typed or picked meanwhile, so the last pattern taken takes its place.
            if (mode === 'format' && text === DEFAULT_NAME_PATTERN.pattern) {
                const first = firstPattern(history)
                mode = first.kind
                text = first.pattern
            }
            void preview(true)
        })
    })

    /** Switching the mode swaps a stock text (a sample or a remembered pattern) for the new mode's, never the user's own. */
    function setMode(kind: NamePattern['kind']): void {
        const stock =
            text === DEFAULT_NAME_PATTERN.pattern ||
            text === DEFAULT_REGEX_PATTERN.pattern ||
            history.some((entry) => entry.pattern === text)
        mode = kind
        if (stock) text = patternForMode(history, kind).pattern
    }

    /** Puts a placeholder where the caret is in the pattern box (format mode). */
    async function insert(name: string): Promise<void> {
        const box = document.getElementById('tag-name-pattern')
        const at = box instanceof HTMLInputElement ? [box.selectionStart ?? text.length, box.selectionEnd ?? text.length] : [text.length, text.length]
        const [from = text.length, to = text.length] = at
        text = text.slice(0, from) + name + text.slice(to)
        await tick()
        if (box instanceof HTMLInputElement) {
            box.focus()
            box.setSelectionRange(from + name.length, from + name.length)
        }
    }

    /** The worded error when it's the pattern's, else nothing (the window words the rest). */
    function failureOf(error: TagStateError | null): string | null {
        return error?.kind === 'badPattern' ? patternErrorText(error.error) : null
    }

    /** `onOpen`: the preview made on open, whose failure stays unsaid (the user hasn't asked anything yet). */
    async function preview(onOpen = false): Promise<void> {
        const asked = current
        if (asked.pattern === '') return
        failure = null
        const askedKey = scopeKey
        const res = await runScoped(async (scope) => ({ scope, result: await tags.previewFromNames(asked, scope) }))
        if (res === undefined) return
        if (res.result.ok) {
            previewed = { pattern: asked, rows: res.result.value, scope: res.scope, scopeKey: askedKey }
        } else {
            previewed = null
            if (!onOpen) failure = failureOf(res.result.error)
        }
    }

    async function take(): Promise<void> {
        // Exactly the tracks the preview listed.
        const shown = previewed
        if (shown === null || !fresh) return
        const asked = shown.pattern
        failure = null
        const ran = await runScoped(async () => {
            await tags.tool({ kind: 'fromFileName', pattern: asked }, shown.scope)
            return true
        })
        if (ran === undefined) return
        failure = failureOf(tags.error)
        if (tags.error === null) history = rememberNamePattern(history, asked)
    }

    function pick(entry: NamePattern): void {
        mode = entry.kind
        text = entry.pattern
    }
</script>

<div class="panel">
    <div class="line">
        <ToggleGroup
            semantics="toggles"
            value={mode}
            options={modes}
            ariaLabel={tString('multiRename.tags.tools.name.mode')}
            {disabled}
            onChange={(value: string) => { setMode(value === 'regex' ? 'regex' : 'format') }}
        />
        <TextInput
            id="tag-name-pattern"
            bind:value={text}
            {disabled}
            invalid={failure !== null}
            mono
            {...PLAIN_TEXT_ATTRS}
            ariaLabel={mode === 'regex'
                ? tString('multiRename.tags.tools.name.patternRegex', { example: REGEX_EXAMPLE })
                : tString('multiRename.tags.tools.name.patternPattern')}
            containerStyle="flex: 1; min-width: 200px"
        />
        <Button size="mini" disabled={disabled || text === ''} onclick={() => void preview(false)}>
            {tString('multiRename.tags.tools.name.preview')}
        </Button>
        <Button size="mini" variant="primary" disabled={disabled || !fresh || tags.busy} onclick={() => void take()}>
            {tString('multiRename.tags.tools.name.take')}
        </Button>
    </div>
    {#if history.length > 0}
        <ul class="recent" aria-label={tString('multiRename.tags.tools.name.recent')}>
            {#each history as entry (`${entry.kind}:${entry.pattern}`)}
                <li>
                    <Button size="mini" {disabled} onclick={() => { pick(entry) }}>{entry.pattern}</Button>
                </li>
            {/each}
        </ul>
    {/if}
    {#if mode === 'format'}
        <details class="placeholders">
            <summary>{tString('multiRename.tags.tools.name.placeholders')}</summary>
            <ul class="recent" aria-label={tString('multiRename.tags.tools.name.placeholders')}>
                {#each NAME_PLACEHOLDERS as placeholder (placeholder.name)}
                    <li>
                        <Button size="mini" {disabled} onclick={() => void insert(placeholder.name)}>{placeholder.name}</Button>
                        <span class="sample">{tString(placeholder.example)}</span>
                    </li>
                {/each}
            </ul>
        </details>
    {/if}
    {#if failure !== null}
        <p class="error" role="alert">{failure}</p>
    {:else if edited}
        <p class="hint">{tString('multiRename.tags.tools.name.stale')}</p>
    {/if}
    {#if previewed !== null}
        <div class="scroll">
            <table aria-label={tString('multiRename.tags.tools.name.previewLabel')}>
                <thead>
                    <tr>
                        <th scope="col">{tString('multiRename.tags.tools.name.columnFile')}</th>
                        <th scope="col">{tString('multiRename.tags.tools.name.columnFields')}</th>
                    </tr>
                </thead>
                <tbody>
                    {#each previewed.rows as row (row.path)}
                        <tr>
                            <td class="file">{row.fileName}</td>
                            <td>
                                {#if row.fields === null}
                                    <span class="nomatch">{tString('multiRename.tags.tools.name.noMatch')}</span>
                                {:else}
                                    <ul class="reads">
                                        {#each row.fields as read (read.field)}
                                            <li><span class="field">{tString(FIELD_LABELS[read.field])}</span> {read.value}</li>
                                        {/each}
                                    </ul>
                                {/if}
                            </td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
    {/if}
</div>

<style>
    .panel {
        display: flex;
        flex-direction: column;
        gap: var(--spacing-xs);
    }

    .line,
    .recent {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--spacing-xs);
    }

    .recent {
        margin: 0;
        padding: 0;
        list-style: none;
    }

    p {
        margin: 0;
    }

    .sample,
    .hint,
    .field,
    .nomatch {
        color: var(--color-text-secondary);
    }

    .error {
        color: var(--color-error-text);
    }

    .scroll {
        max-height: 180px;
        overflow: auto;
    }

    table {
        width: 100%;
        border-collapse: collapse;
    }

    th,
    td {
        padding: var(--spacing-xxs) var(--spacing-sm);
        text-align: left;
    }

    .file {
        font-family: var(--font-mono);
    }

    .reads {
        display: flex;
        flex-wrap: wrap;
        gap: 0 var(--spacing-md);
        margin: 0;
        padding: 0;
        list-style: none;
    }
</style>
