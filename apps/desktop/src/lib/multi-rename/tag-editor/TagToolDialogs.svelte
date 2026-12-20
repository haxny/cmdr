<script lang="ts">
    /**
     * The tag tools, each in a dialog over the Tags window's panes (never in the flow, so the panes never move). The
     * function-key bar or the tool's key opens one at a time (`open`). The text tools (Find and replace, Format a
     * field, Tags from file names) are their Plan 2b panels, which stay open to run again until closed; the
     * numbering wizard is its own dialog. Case, Clean up, Remove extras and Clear run once and close. Every tool goes
     * through the window's `runScoped`, so it works on the Tracks pane's selection (all when none is selected, nothing
     * when the selected tracks are gone). Case and Clear start on the field the user was on when the tool opened
     * (`field`), or with none the five name fields (Case) and Title (Clear). Remove extras starts with nothing ticked.
     */
    import { tick } from 'svelte'
    import { tString } from '#lib/intl/messages.svelte.js'
    import type { MessageKey } from '#lib/intl/keys.gen.js'
    import { formatInteger } from '#lib/intl/number-format.js'
    import { formatUnitList } from '#lib/intl/list-format.js'
    import type { CaseTool, PadNumbers, TagField, TagTool } from '#lib/ipc/bindings.js'
    import Button from '#lib/ui/Button.svelte'
    import Checkbox from '#lib/ui/Checkbox.svelte'
    import ModalDialog from '#lib/ui/ModalDialog.svelte'
    import Select from '#lib/ui/Select.svelte'
    import { FIELD_LABELS, TAG_FIELDS } from './field-labels'
    import EncodingFixDialog from './EncodingFixDialog.svelte'
    import FormatPanel from './FormatPanel.svelte'
    import NamePatternPanel from './NamePatternPanel.svelte'
    import NumberingDialog from './NumberingDialog.svelte'
    import PadNumbersControls from './PadNumbersControls.svelte'
    import ReplacePanel from './ReplacePanel.svelte'
    import type { TagEditorState } from './tag-editor-state.svelte'
    import {
        DIACRITICS_FIELDS,
        caseFields,
        caseTool,
        removeExtrasTool,
        showsRenumber,
        textTool,
        type RunScoped,
        type TextOptions,
        type TagToolId,
    } from './tag-tools'

    interface Props {
        open: TagToolId
        /** The field the user was on when the tool opened (the Album cursor row, or Title in Tracks); `null` for none. */
        field: TagField | null
        trackCount: number
        /** How many tracks are selected (0: the tools work on all). */
        selectedCount: number
        /** With nothing selected and the Tracks filter on: how many tracks it shows (the tools' scope); else `null`. */
        shownCount?: number | null
        /** The files' extra (unmanaged) tag keys. */
        extras: string[]
        state: TagEditorState
        runScoped: RunScoped
        scopeKey: string
        /** Runs a one-press tool on the selection. */
        onTool: (tool: TagTool) => void
        /** Empties `field` on the selection. */
        onClear: (field: TagField) => void
        onClose: () => void
    }

    const { open, field, trackCount, selectedCount, shownCount = null, extras, state: tags, runScoped, scopeKey, onTool, onClear, onClose }: Props =
        $props()

    const TITLES: Record<TagToolId, MessageKey> = {
        number: 'multiRename.tags.numbering.title',
        replace: 'multiRename.tags.tools.replace.button',
        format: 'multiRename.tags.tools.format.button',
        fromName: 'multiRename.tags.dialog.fromName',
        case: 'multiRename.tags.dialog.case',
        cleanUp: 'multiRename.tags.dialog.cleanUp',
        extras: 'multiRename.tags.dialog.extras',
        clearField: 'multiRename.tags.dialog.clearField',
        encoding: 'multiRename.tags.encoding.title',
    }

    const CASES: readonly { value: CaseTool; label: MessageKey }[] = [
        { value: 'sentence', label: 'multiRename.tags.tools.caseSentence' },
        { value: 'title', label: 'multiRename.tags.tools.caseTitle' },
        { value: 'lower', label: 'multiRename.tags.tools.caseLower' },
        { value: 'upper', label: 'multiRename.tags.tools.caseUpper' },
    ]

    /** Clean up's one-press tools. */
    const PLAIN: readonly { label: MessageKey; tool: TagTool }[] = [
        { label: 'multiRename.tags.tools.stripTrackPrefix', tool: { kind: 'stripTrackPrefix' } },
        { label: 'multiRename.tags.tools.albumArtistFromArtist', tool: { kind: 'albumArtistFromArtist' } },
        { label: 'multiRename.tags.tools.narratorFromText', tool: { kind: 'narratorFromText' } },
        { label: 'multiRename.tags.tools.clearRedundantTitles', tool: { kind: 'clearRedundantTitles' } },
        { label: 'multiRename.tags.tools.discFromFolder', tool: { kind: 'discFromFolder' } },
        { label: 'multiRename.tags.tools.discNumberOnly', tool: { kind: 'discNumberOnly' } },
    ]

    /** The text tools keep their panel open to run again; the rest close once run. */
    const STAYS_OPEN: ReadonlySet<TagToolId> = new Set(['replace', 'format', 'fromName'])

    /** Clean up's "Fix Czech encoding…" swaps the dialog's body for its own preview. */
    let encodingShown = $state(false)
    const shown = $derived<TagToolId>(open === 'cleanUp' && encodingShown ? 'encoding' : open)

    let checked = $state.raw<readonly string[]>([])
    // Read once: the field is the one the tool opened on.
    // svelte-ignore state_referenced_locally
    let clearing = $state<TagField>(field ?? 'title')

    const caseFieldNames = $derived(formatUnitList(caseFields(field).map((f) => tString(FIELD_LABELS[f]))))
    const fieldItems = $derived(TAG_FIELDS.map((value) => ({ value, label: tString(FIELD_LABELS[value]) })))
    const clearingName = $derived(tString(FIELD_LABELS[clearing]))

    /** The Clean up dialog's Text group: Remove diacritics on all fields but Comment and Description is the default. */
    const ALL_FIELDS = 'all'
    let textOptions = $state<TextOptions>({ fixMojibake: false, stripTrailingDot: false, padNumbers: null, greekToLatin: false, removeDiacritics: true, normalizeUnicode: false })
    let textChoice = $state(ALL_FIELDS)
    let textFailed = $state(false)
    /** The notice under the Text options: scrolled into view when Run (in the footer) fails, as the body may be scrolled away. */
    let textError = $state<HTMLElement>()
    const textFieldItems = $derived([
        { value: ALL_FIELDS, label: tString('multiRename.tags.tools.text.allFields') },
        ...(field === null ? [] : [{ value: field, label: tString(FIELD_LABELS[field]) }]),
    ])
    const textOnAll = $derived(textChoice === ALL_FIELDS || field === null)
    /** The Czech repair also covers Comment and Description, which the other options leave out on "all fields". */
    const textToRun = $derived(
        textTool(textOptions, textOnAll ? DIACRITICS_FIELDS : [field ?? 'title'], textOnAll ? TAG_FIELDS : [field ?? 'title']),
    )
    /** What the Czech repair would change now, for the preview under its checkbox (the whole session, not the scope). */
    const mojibake = $derived(tags.view?.mojibake ?? null)
    /** The field the Text options work on when it isn't "all": the one the dialog opened on. */
    const chosenField = $derived(field ?? 'title')
    /** What Run would repair: the view counts the selected tracks (its scope); a single chosen field narrows it further. */
    const repairCount = $derived(
        mojibake === null ? 0 : textOnAll ? mojibake.count : (mojibake.byField.find((f) => f.field === chosenField)?.count ?? 0),
    )
    const repairSamples = $derived(
        mojibake === null ? [] : textOnAll ? mojibake.samples : mojibake.samples.filter((sample) => sample.field === chosenField),
    )
    // Broken Czech characters in what Run would touch: the repair is ticked for the user, once, and says why. Removing
    // diacritics first would turn `èert` into `eert`.
    let preticked = $state(false)
    $effect(() => {
        if (open !== 'cleanUp' || preticked || mojibake === null || mojibake.count === 0) return
        preticked = true
        textOptions = { ...textOptions, fixMojibake: true }
    })
    /** Run would strip diacritics from text that looks broken, with the repair off: asks once, for these very settings. */
    const needsConfirm = $derived(repairCount > 0 && !textOptions.fixMojibake && textOptions.removeDiacritics)
    let confirmedFor = $state<string | null>(null)
    const settingsKey = $derived(JSON.stringify([textOptions, textChoice]))
    const confirmed = $derived(confirmedFor === settingsKey)

    async function runText(): Promise<void> {
        const tool = textToRun
        if (tool === null) return
        if (needsConfirm && !confirmed) {
            confirmedFor = settingsKey
            return
        }
        textFailed = false
        const ran = await runScoped((scope) => tags.textTool(tool, scope).then(() => true))
        // Stay open when the run didn't happen or failed, so the notice is seen and Run can be retried.
        if (ran === true && tags.error === null) onClose()
        else if (ran === true) {
            textFailed = true
            await tick()
            // jsdom (the unit tests) has no `scrollIntoView`.
            // eslint-disable-next-line @typescript-eslint/no-unnecessary-condition -- absent in jsdom
            textError?.scrollIntoView?.({ block: 'nearest' })
        }
    }

    function setChecked(key: string, on: boolean): void {
        checked = on ? [...checked, key] : checked.filter((k) => k !== key)
    }

    function run(tool: TagTool | null): void {
        if (tool === null) return
        onClose()
        onTool(tool)
    }

    function clear(): void {
        onClose()
        onClear(clearing)
    }
</script>

{#if open === 'number'}
    <NumberingDialog {trackCount} state={tags} {runScoped} onClose={onClose} />
{:else}
    <ModalDialog titleId="tag-tool-title" containerStyle="width: 480px; max-width: 90vw" growDownward onclose={onClose}>
        {#snippet title()}{tString(TITLES[shown])}{/snippet}
        <div class="tool">
            {#if open === 'replace'}
                <ReplacePanel disabled={false} state={tags} {runScoped} focusedField={field} />
            {:else if open === 'format'}
                <FormatPanel disabled={false} state={tags} {runScoped} />
            {:else if open === 'fromName'}
                <NamePatternPanel disabled={false} state={tags} {runScoped} {scopeKey} />
            {:else if open === 'case'}
                <p class="hint">{tString('multiRename.tags.tools.caseFields', { fields: caseFieldNames })}</p>
                <div class="choices">
                    {#each CASES as choice (choice.value)}
                        <Button onclick={() => { run(caseTool(choice.value, field)) }}>{tString(choice.label)}</Button>
                    {/each}
                </div>
            {:else if shown === 'encoding'}
                <EncodingFixDialog state={tags} {runScoped} {scopeKey} {field} onDone={onClose} />
            {:else if open === 'cleanUp'}
                <!-- eslint-disable-next-line cmdr/dialog-buttons-in-footer -- each button is a tool that runs and closes, a choice list like Case's, not the dialog's own actions (those are in the footer). -->
                <div class="choices">
                    {#if showsRenumber(trackCount)}
                        <Button onclick={() => { run({ kind: 'renumber', start: 1 }) }}>{tString('multiRename.tags.tools.renumber')}</Button>
                    {/if}
                    {#each PLAIN as plain (plain.label)}
                        <Button onclick={() => { run(plain.tool) }}>{tString(plain.label)}</Button>
                    {/each}
                    <Button onclick={() => { encodingShown = true }}>{tString('multiRename.tags.tools.fixCzechEncoding')}</Button>
                </div>
                <div class="text" role="group" aria-labelledby="tag-text-group">
                    <h3 id="tag-text-group">{tString('multiRename.tags.tools.text.group')}</h3>
                    <Checkbox checked={textOptions.fixMojibake} onCheckedChange={(on: boolean) => { textOptions = { ...textOptions, fixMojibake: on } }}>
                        {tString('multiRename.tags.tools.text.fixMojibake')}
                    </Checkbox>
                    {#if textOptions.fixMojibake}
                        <!-- Before and after, so nothing is rewritten unseen; a live region, as it follows the checkbox. -->
                        <div class="preview" role="status">
                            {#if preticked}
                                <p class="hint">{tString('multiRename.tags.tools.text.fixMojibakeWhy')}</p>
                            {/if}
                            {#if repairCount === 0}
                                <p class="hint">{tString('multiRename.tags.tools.text.fixMojibakeNone')}</p>
                            {:else}
                                <p class="hint">
                                    {tString('multiRename.tags.tools.text.fixMojibakeCount', { count: repairCount, countText: formatInteger(repairCount) })}
                                </p>
                                <ul class="samples" aria-label={tString('multiRename.tags.tools.text.fixMojibakeSamples')}>
                                    {#each repairSamples as sample (sample.before)}
                                        <li><span>{sample.before}</span> → <span class="after">{sample.after}</span></li>
                                    {/each}
                                </ul>
                            {/if}
                        </div>
                    {/if}
                    <Checkbox checked={textOptions.stripTrailingDot} onCheckedChange={(on: boolean) => { textOptions = { ...textOptions, stripTrailingDot: on } }}>
                        {tString('multiRename.tags.tools.text.stripDot')}
                    </Checkbox>
                    <PadNumbersControls value={textOptions.padNumbers} onChange={(padNumbers: PadNumbers | null) => { textOptions = { ...textOptions, padNumbers } }} />
                    <Checkbox checked={textOptions.greekToLatin} onCheckedChange={(on: boolean) => { textOptions = { ...textOptions, greekToLatin: on } }}>
                        {tString('multiRename.greekToLatin')}
                    </Checkbox>
                    <Checkbox checked={textOptions.removeDiacritics} onCheckedChange={(on: boolean) => { textOptions = { ...textOptions, removeDiacritics: on } }}>
                        {tString('multiRename.removeDiacritics')}
                    </Checkbox>
                    <Checkbox checked={textOptions.normalizeUnicode} onCheckedChange={(on: boolean) => { textOptions = { ...textOptions, normalizeUnicode: on } }}>
                        {tString('multiRename.normalizeUnicode')}
                    </Checkbox>
                    <div class="line">
                        <Select
                            items={textFieldItems}
                            value={textChoice}
                            ariaLabel={tString('multiRename.tags.tools.text.fieldsLabel')}
                            onChange={(value: string) => { textChoice = value }}
                        />
                    </div>
                    {#if needsConfirm && confirmed}
                        <p class="error" role="alert">{tString('multiRename.tags.tools.text.fixMojibakeOff')}</p>
                    {/if}
                    {#if textFailed}
                        <p class="error" role="alert" bind:this={textError}>{tString('multiRename.tags.tools.text.failed')}</p>
                    {/if}
                </div>
            {:else if open === 'extras'}
                <ul aria-label={tString('multiRename.tags.tools.extrasLabel')}>
                    {#each extras as key (key)}
                        <li>
                            <Checkbox checked={checked.includes(key)} onCheckedChange={(on: boolean) => { setChecked(key, on) }}>{key}</Checkbox>
                        </li>
                    {/each}
                </ul>
            {:else}
                <div class="line">
                    <Select
                        items={fieldItems}
                        value={clearing}
                        ariaLabel={tString('multiRename.tags.clearField.field')}
                        onChange={(value: string) => { clearing = value as TagField }}
                    />
                </div>
                <p class="hint">
                    {shownCount !== null
                        ? tString('multiRename.tags.clearField.shown', {
                              field: clearingName,
                              count: shownCount,
                              countText: formatInteger(shownCount),
                          })
                        : selectedCount === 0
                        ? tString('multiRename.tags.clearField.all', { field: clearingName })
                        : tString('multiRename.tags.clearField.some', {
                              field: clearingName,
                              count: selectedCount,
                              countText: formatInteger(selectedCount),
                          })}
                </p>
            {/if}
        </div>
        {#snippet footer()}
            {#if open === 'cleanUp'}
                <!-- The Text group's Run lives here, not in the body: the footer never scrolls away, so the button that
                     does the work is in view however tall the dialog and however small the window. -->
                <Button onclick={onClose}>{tString('multiRename.tags.dialog.close')}</Button>
                <Button variant="primary" disabled={textToRun === null} onclick={() => void runText()}>
                    {tString('multiRename.tags.tools.text.run')}
                </Button>
            {:else if STAYS_OPEN.has(open) || open === 'case'}
                <Button onclick={onClose}>{tString('multiRename.tags.dialog.close')}</Button>
            {:else if open === 'extras'}
                <Button onclick={onClose}>{tString('multiRename.tags.dialog.close')}</Button>
                <Button variant="primary" disabled={checked.length === 0} onclick={() => { run(removeExtrasTool(checked)) }}>
                    {tString('multiRename.tags.tools.removeChecked', { count: checked.length, countText: formatInteger(checked.length) })}
                </Button>
            {:else}
                <Button onclick={onClose}>{tString('multiRename.tags.dialog.close')}</Button>
                <Button variant="primary" onclick={clear}>{tString('multiRename.tags.clearField.run')}</Button>
            {/if}
        {/snippet}
    </ModalDialog>
{/if}

<style>
    /* `min-width: 0` all the way down: a flex column's children never shrink below their content, so one wide row
       (a long field name in the Select, a row of option controls) made the dialog's body scroll sideways. Rows wrap
       instead, and `clip` cuts what still can't fit rather than adding a scroll bar to the body. */
    .tool {
        display: flex;
        flex-direction: column;
        gap: var(--spacing-sm);
        min-width: 0;
        max-width: 100%;
        /* `hidden`, not `clip`: `clip` is Safari 16+ and the build's WebKit floor refuses it. */
        overflow-x: hidden;
    }

    .choices,
    .line {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--spacing-xs);
        min-width: 0;
    }

    .hint {
        margin: 0;
        color: var(--color-text-secondary);
    }

    .text {
        display: flex;
        flex-direction: column;
        gap: var(--spacing-xs);
        margin-top: var(--spacing-xs);
        min-width: 0;
    }

    .error {
        margin: 0;
        color: var(--color-error-text);
    }

    .preview {
        display: flex;
        flex-direction: column;
        gap: var(--spacing-xxs);
        padding-inline-start: var(--spacing-lg);
    }

    .samples {
        margin: 0;
        padding: 0;
        list-style: none;
        max-height: none;
        overflow: visible;
    }

    .samples li {
        overflow-wrap: anywhere;
    }

    .after {
        color: var(--color-accent-text);
    }

    h3 {
        margin: 0;
        font-size: inherit;
        font-weight: 600;
    }

    ul {
        margin: 0;
        padding: 0;
        list-style: none;
        max-height: 40vh;
        overflow: auto;
    }
</style>
