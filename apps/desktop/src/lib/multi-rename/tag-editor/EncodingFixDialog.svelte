<script lang="ts">
    /**
     * The body of the Fix Czech encoding dialog (hosted by `TagToolDialogs`): it previews what the repair would
     * change in the checked tracks (or in every track) and fixes the ticked rows. The preview runs on open and
     * whenever the user asks again; a change of the checked tracks (`scopeKey`) or of the fields chosen makes it
     * stale, and Fix then waits for a new preview. A row starts ticked only when two or more different characters
     * change (the backend decides, `EncodingFixRow.ticked`); a single one is as likely a real foreign letter.
     * Fix sends exactly the previewed scope and the ticked rows.
     */
    import { onMount } from 'svelte'
    import { tString } from '#lib/intl/messages.svelte.js'
    import type { EncodingFixRow, TagField } from '#lib/ipc/bindings.js'
    import Button from '#lib/ui/Button.svelte'
    import Checkbox from '#lib/ui/Checkbox.svelte'
    import Select from '#lib/ui/Select.svelte'
    import { FIELD_LABELS } from './field-labels'
    import type { TagEditorState } from './tag-editor-state.svelte'
    import { ENCODING_FIELDS, type RunScoped } from './tag-tools'

    interface Props {
        state: TagEditorState
        runScoped: RunScoped
        /** Changes whenever the checked tracks (or the track list) change, which makes a preview stale. */
        scopeKey: string
        /** The field the user was on when Clean up opened; offered next to "All text fields". */
        field: TagField | null
        onDone: () => void
    }

    const { state: tags, runScoped, scopeKey, field, onDone }: Props = $props()

    const ALL = 'all'
    let choice = $state(ALL)
    interface Previewed {
        rows: EncodingFixRow[]
        scope: string[] | null
        scopeKey: string
        choice: string
        fields: TagField[]
    }
    let previewed = $state.raw<Previewed | null>(null)
    let ticked = $state.raw<readonly number[]>([])
    let failed = $state(false)

    const items = $derived([
        { value: ALL, label: tString('multiRename.tags.encoding.allFields') },
        ...(field === null || !ENCODING_FIELDS.includes(field) ? [] : [{ value: field, label: tString(FIELD_LABELS[field]) }]),
    ])
    const fieldsOf = (picked: string): TagField[] => (picked === ALL || field === null ? [...ENCODING_FIELDS] : [field])
    const stale = $derived(previewed !== null && (previewed.scopeKey !== scopeKey || previewed.choice !== choice))
    const canFix = $derived(previewed !== null && !stale && ticked.length > 0 && !tags.busy)
    const hasSingles = $derived(previewed?.rows.some((row) => !row.ticked) ?? false)

    async function preview(): Promise<void> {
        const fields = fieldsOf(choice)
        const askedChoice = choice
        const askedKey = scopeKey
        failed = false
        const res = await runScoped(async (scope) => ({ scope, result: await tags.previewCzechEncoding(fields, scope) }))
        if (res === undefined) return
        if (!res.result.ok) {
            previewed = null
            failed = true
            return
        }
        const rows = res.result.value
        previewed = { rows, scope: res.scope, scopeKey: askedKey, choice: askedChoice, fields }
        ticked = rows.flatMap((row, index) => (row.ticked ? [index] : []))
    }

    onMount(() => {
        void preview()
    })

    function setTicked(index: number, on: boolean): void {
        ticked = on ? [...ticked.filter((one) => one !== index), index] : ticked.filter((one) => one !== index)
    }

    async function fix(): Promise<void> {
        const shown = previewed
        if (shown === null || stale) return
        const only = shown.rows
            .filter((_, index) => ticked.includes(index))
            .map((row) => ({ path: row.path, field: row.field, before: row.before }))
        failed = false
        const ran = await runScoped(async () => {
            await tags.textTool({ kind: 'fixCzechEncoding', fields: shown.fields, only }, shown.scope)
            return true
        })
        if (ran === undefined) return
        if (tags.error === null) onDone()
        else failed = true
    }
</script>

<div class="panel">
    <p class="hint">{tString('multiRename.tags.encoding.explain')}</p>
    <div class="line">
        <Select
            {items}
            value={choice}
            ariaLabel={tString('multiRename.tags.tools.text.fieldsLabel')}
            onChange={(value: string) => { choice = value }}
        />
        {#if stale}
            <Button size="mini" onclick={() => void preview()}>{tString('multiRename.tags.encoding.preview')}</Button>
        {/if}
        <Button size="mini" variant="primary" disabled={!canFix} onclick={() => void fix()}>
            {tString('multiRename.tags.encoding.fix')}
        </Button>
    </div>
    {#if failed}
        <p class="error" role="alert">{tString('multiRename.tags.tools.text.failed')}</p>
    {:else if stale}
        <p class="hint">{tString('multiRename.tags.encoding.stale')}</p>
    {/if}
    {#if previewed !== null && previewed.rows.length === 0}
        <p class="hint">{tString('multiRename.tags.encoding.none')}</p>
    {:else if previewed !== null}
        <div class="scroll">
            <table aria-label={tString('multiRename.tags.encoding.previewLabel')}>
                <thead>
                    <tr>
                        <th scope="col"><span class="visually-hidden">{tString('multiRename.tags.encoding.fix')}</span></th>
                        <th scope="col">{tString('multiRename.tags.encoding.columnFile')}</th>
                        <th scope="col">{tString('multiRename.tags.encoding.columnField')}</th>
                        <th scope="col">{tString('multiRename.tags.encoding.columnNow')}</th>
                        <th scope="col">{tString('multiRename.tags.encoding.columnFixed')}</th>
                    </tr>
                </thead>
                <tbody>
                    {#each previewed.rows as row, index (`${row.path}:${row.field}:${row.before}`)}
                        <tr>
                            <td>
                                <Checkbox
                                    checked={ticked.includes(index)}
                                    ariaLabel={tString('multiRename.tags.encoding.rowLabel', { field: tString(FIELD_LABELS[row.field]), fileName: row.fileName })}
                                    onCheckedChange={(on: boolean) => { setTicked(index, on) }}
                                />
                            </td>
                            <td class="file">{row.fileName}</td>
                            <td>{tString(FIELD_LABELS[row.field])}</td>
                            <td class="now">{row.before}</td>
                            <td>{row.after}</td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
        {#if hasSingles}
            <p class="hint">{tString('multiRename.tags.encoding.unsure')}</p>
        {/if}
    {/if}
</div>

<style>
    .panel {
        display: flex;
        flex-direction: column;
        gap: var(--spacing-xs);
    }

    .line {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--spacing-xs);
    }

    p {
        margin: 0;
    }

    .hint,
    .now {
        color: var(--color-text-secondary);
    }

    .error {
        color: var(--color-error-text);
    }

    .scroll {
        max-height: 240px;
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

    .visually-hidden {
        position: absolute;
        width: 1px;
        height: 1px;
        overflow: hidden;
        clip-path: inset(50%);
    }
</style>
