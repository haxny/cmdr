<script lang="ts">
    /**
     * "Pad numbers to N digits": a checkbox with the width (1 to 9) and which numbers (every one in the field, or only
     * the first), shared by Find and replace and Clean up's Text group. A one-shot step on the values when the tool
     * runs, never a saved state: `1` becomes `01` and `10` stays. Reports `null` while unticked, else the choice.
     */
    import { tString } from '#lib/intl/messages.svelte.js'
    import type { PadNumbers, PadScope } from '#lib/ipc/bindings.js'
    import Checkbox from '#lib/ui/Checkbox.svelte'
    import Select from '#lib/ui/Select.svelte'

    interface Props {
        value: PadNumbers | null
        onChange: (value: PadNumbers | null) => void
        disabled?: boolean
    }

    const { value, onChange, disabled = false }: Props = $props()

    // What the selects show while unticked, and what a re-tick brings back.
    let digits = $state(2)
    let scope = $state<PadScope>('field')

    const on = $derived(value !== null)
    const digitItems = Array.from({ length: 9 }, (_, i) => ({ value: String(i + 1), label: String(i + 1) }))
    const scopeItems = $derived([
        { value: 'field', label: tString('multiRename.tags.tools.text.padScopeField') },
        { value: 'first', label: tString('multiRename.tags.tools.text.padScopeFirst') },
    ])

    function report(ticked: boolean): void {
        onChange(ticked ? { digits, scope } : null)
    }
</script>

<div class="pad">
    <Checkbox checked={on} {disabled} onCheckedChange={(ticked: boolean) => { report(ticked) }}>
        {tString('multiRename.tags.tools.text.padNumbers')}
    </Checkbox>
    {#if on}
        <Select
            items={digitItems}
            value={String(digits)}
            ariaLabel={tString('multiRename.tags.tools.text.padDigits')}
            onChange={(next: string) => {
                digits = Number(next)
                report(true)
            }}
        />
        <Select
            items={scopeItems}
            value={scope}
            ariaLabel={tString('multiRename.tags.tools.text.padScope')}
            onChange={(next: string) => {
                scope = next as PadScope
                report(true)
            }}
        />
    {/if}
</div>

<style>
    .pad {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--spacing-xs);
    }
</style>
