<script lang="ts">
    /**
     * The "Open rules" card in `Behavior > Navigation & file ops`: one row per file
     * type pinned to an app, and an Add row at the bottom.
     *
     * macOS keeps resetting its own default app for some file types (PDF is the
     * usual one), so Enter and double-click read this map first and fall through to
     * the system default only when no rule matches. The map lives in
     * `behavior.fileAssociations` (extension, lowercase, no dot, to an app choice in
     * the `behavior.textEditorApp` format). The matching is `ruleFor`'s
     * (`file-explorer/pane/open-rules.ts`).
     *
     * **Not `SettingRow`.** The setting is one map, so the rows are the map's entries,
     * and the card gates itself on search with the `SearchableRow` in
     * `OpenRulesCard.rows.ts`, like `RevealHandlerCard`. Every write builds a new
     * object; the stored one is never edited in place.
     *
     * **No per-type app list.** Each row's menu holds its stored app and "Choose an
     * app…" (`AppChoiceSelect` in its controlled mode). Asking LaunchServices which
     * apps open a type would need a new backend command for a list the user mostly
     * doesn't need: they come here to pin the app they already have in mind.
     */
    import { onMount } from 'svelte'
    import SectionCard from '#lib/ui/SectionCard.svelte'
    import Button from '#lib/ui/Button.svelte'
    import TextInput from '#lib/ui/TextInput.svelte'
    import { tString } from '#lib/intl/messages.svelte.js'
    import { hasCapability } from '#lib/platform/index.js'
    import { getSetting, setSetting, onSpecificSettingChange } from '#lib/settings/index.js'
    import { createShouldShow } from '#lib/settings/settings-search.js'
    import { normalizeExtension } from '#lib/file-explorer/pane/open-rules.js'
    import AppChoiceSelect from './AppChoiceSelect.svelte'
    import { ruleAppItems, sortedRules } from './open-rules-options'

    interface Props {
        searchQuery: string
    }

    const { searchQuery }: Props = $props()

    const SETTING_ID = 'behavior.fileAssociations'
    const ROW_ID = 'row:behavior.fileAssociations'

    const shouldShow = $derived(createShouldShow(searchQuery))
    // Open rules go through macOS's launcher: they ride the same fact as Get Info.
    const onMacOS = hasCapability('getInfo')

    let rules = $state<Readonly<Record<string, string>>>(getSetting(SETTING_ID))
    let draftExtension = $state('')
    let draftApp = $state('')
    // Which hint the Add row shows, set by a press of Add that could not store anything.
    let hint = $state<'extension' | 'app' | null>(null)

    const entries = $derived(sortedRules(rules))
    const chooseApp = $derived(tString('settings.openRules.chooseApp'))

    onMount(() => onSpecificSettingChange(SETTING_ID, (next) => (rules = next)))

    function write(next: Readonly<Record<string, string>>): void {
        rules = next
        setSetting(SETTING_ID, { ...next })
    }

    function setApp(extension: string, appChoice: string): void {
        write({ ...rules, [extension]: appChoice })
    }

    function removeRule(extension: string): void {
        write(Object.fromEntries(Object.entries(rules).filter(([key]) => key !== extension)))
    }

    function addRule(): void {
        const extension = normalizeExtension(draftExtension)
        if (extension === null) {
            hint = 'extension'
            return
        }
        if (draftApp === '') {
            hint = 'app'
            return
        }
        setApp(extension, draftApp)
        draftExtension = ''
        draftApp = ''
        hint = null
    }

    function handleExtensionInput(): void {
        hint = null
    }

    function handleExtensionKeydown(event: KeyboardEvent): void {
        if (event.key !== 'Enter') return
        event.preventDefault()
        addRule()
    }

    // The menus never ask the backend: they list the stored app and "Choose an app…".
    function listApps(appChoice: string): Promise<{ data: string; timedOut: false }> {
        return Promise.resolve({ data: appChoice, timedOut: false })
    }
    const itemsFor = (appChoice: string) => ruleAppItems(appChoice, chooseApp)
    const selectedIn = (appChoice: string) => appChoice
</script>

{#if onMacOS && shouldShow(ROW_ID)}
    <SectionCard label={tString('settings.navigationAndFileOps.card.openRules')}>
        <div class="open-rules" data-test="open-rules-card">
            <p class="rules-help">{tString('settings.openRules.help')}</p>

            {#if entries.length === 0}
                <p class="rules-empty">{tString('settings.openRules.empty')}</p>
            {:else}
                <ul class="rules-list" aria-label={tString('settings.openRules.label')}>
                    {#each entries as rule (rule.extension)}
                        <li class="rule-row" data-test="open-rule">
                            <span class="rule-extension">.{rule.extension}</span>
                            <div class="rule-app">
                                <AppChoiceSelect
                                    choice={rule.appChoice}
                                    onChoose={(next) => {
                                        setApp(rule.extension, next)
                                    }}
                                    ariaLabel={tString('settings.openRules.appFor', { extension: rule.extension })}
                                    checkingLabel={chooseApp}
                                    pickerTitle={tString('settings.openRules.chooseAppTitle')}
                                    {listApps}
                                    {itemsFor}
                                    {selectedIn}
                                />
                            </div>
                            <Button
                                size="mini"
                                aria-label={tString('settings.openRules.removeFor', { extension: rule.extension })}
                                onclick={() => {
                                    removeRule(rule.extension)
                                }}
                            >
                                {tString('settings.openRules.remove')}
                            </Button>
                        </li>
                    {/each}
                </ul>
            {/if}

            <div class="add-rule">
                <div class="add-extension">
                    <TextInput
                        bind:value={draftExtension}
                        ariaLabel={tString('settings.openRules.extensionLabel')}
                        placeholder={tString('settings.openRules.extensionPlaceholder')}
                        invalid={hint === 'extension'}
                        oninput={handleExtensionInput}
                        onkeydown={handleExtensionKeydown}
                    />
                </div>
                <div class="rule-app">
                    <AppChoiceSelect
                        choice={draftApp}
                        onChoose={(next) => {
                            draftApp = next
                            hint = null
                        }}
                        ariaLabel={tString('settings.openRules.newAppLabel')}
                        checkingLabel={chooseApp}
                        pickerTitle={tString('settings.openRules.chooseAppTitle')}
                        {listApps}
                        {itemsFor}
                        {selectedIn}
                    />
                </div>
                <Button size="mini" variant="primary" onclick={addRule}>{tString('settings.openRules.add')}</Button>
            </div>
            {#if hint !== null}
                <p class="add-hint" role="status">
                    {hint === 'extension'
                        ? tString('settings.openRules.hintExtension')
                        : tString('settings.openRules.hintApp')}
                </p>
            {/if}
        </div>
    </SectionCard>
{/if}

<style>
    .open-rules {
        padding: var(--spacing-sm) 0;
    }

    .rules-help,
    .rules-empty,
    .add-hint {
        margin: 0 0 var(--spacing-sm);
        color: var(--color-text-secondary);
        font-size: var(--font-size-sm);
    }

    .add-hint {
        margin: var(--spacing-xs) 0 0;
    }

    .rules-list {
        margin: 0 0 var(--spacing-sm);
        padding: 0;
        list-style: none;
    }

    .rule-row,
    .add-rule {
        display: flex;
        align-items: center;
        gap: var(--spacing-md);
    }

    .rule-row {
        padding: var(--spacing-xs) 0;
    }

    .rule-extension {
        min-width: 4.5rem;
        font-family: var(--font-mono);
        color: var(--color-text-primary);
    }

    .add-extension {
        min-width: 4.5rem;
        max-width: 8rem;
    }

    .rule-app {
        flex: 1;
        min-width: 0;
    }
</style>
