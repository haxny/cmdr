<script lang="ts">
    /**
     * The command line under the panes: a prompt (the focused pane's folder, `~` for home) and one input.
     * It takes `cd [path]` and Cmdr commands by exact name or id, nothing else, ever (`command-line.ts`).
     *
     * Enter runs; Esc or ⌘L closes and gives focus back to the pane; ↑/↓ walk history; Tab completes a `cd`
     * path or accepts a suggested command. A modifier combo stays in the input unless its command may run
     * over a dialog (app-wide ones like Settings, and the text-editing family): `keepsInInput`.
     */
    import { onMount, tick } from 'svelte'
    import { homeDir } from '@tauri-apps/api/path'
    import TextInput from '#lib/ui/TextInput.svelte'
    import LiveAnnouncer from '#lib/ui/LiveAnnouncer.svelte'
    import { tString } from '#lib/intl/messages.svelte.js'
    import { whileDialogOpenFor, type CommandId } from '#lib/commands/index.js'
    import { goToPath } from '#lib/go-to-path/go-to-path.js'
    import { completeGoToPath } from '#lib/tauri-commands/index.js'
    import { paletteConditionHolds } from '#lib/command-palette/palette-conditions.js'
    import { getFocusedPanePath } from '#lib/file-explorer/pane/focused-pane-reads.js'
    import { getFirstShortcutReactive } from '#lib/shortcuts/reactive-shortcuts.svelte.js'
    import { eventMatchesCommand, formatKeyCombo } from '#lib/shortcuts/index.js'
    import { lookupCommand } from '#lib/shortcuts/shortcut-dispatch.js'
    import { claimKey } from '#lib/shortcuts/claim-key.js'
    import { getAppLogger } from '#lib/logging/logger.js'
    import { dependOn } from '#lib/utils/reactivity.js'
    import { createDebounce } from '#lib/utils/timing.js'
    import type { ExplorerAPI } from '../../routes/(main)/explorer-api'
    import {
        acceptSuggestion,
        completeCd,
        findCommandForLine,
        historyTextFor,
        parseCommandLine,
        runCommandLine,
        suggestCommandForLine,
        type ParsedLine,
    } from './command-line'
    import { hintFor, type CommandLineHint } from './command-line-hint'
    import {
        closeCommandLine,
        commandLineHistoryReady,
        getCommandLineFocusRequest,
        getCommandLineHistory,
        promptPath,
        setCommandLineFocused,
    } from './command-line-state.svelte'

    /** Tab waits this long before asking the backend, so a burst of Tabs costs one lookup on a slow mount. */
    const TAB_DEBOUNCE_MS = 150
    /** How long typing must pause before a changed hint is said, so a word typed is one message. */
    const ANNOUNCE_DELAY_MS = 500
    const HINT_ID = 'command-line-hint'

    interface Props {
        /** Where `cd` navigates (the focused pane). */
        explorer: ExplorerAPI | undefined
        /** Runs a command the line named exactly; resolves `true` once it ran, `false` when it was refused. */
        onExecute: (commandId: CommandId) => Promise<boolean>
    }

    const { explorer, onExecute }: Props = $props()
    const log = getAppLogger('command-line')

    let text = $state('')
    let options = $state<string[]>([])
    let submitted = $state(false)
    let home = $state<string | undefined>()
    let inputElement: HTMLInputElement | undefined = $state()
    let announcer: { announce: (message: string) => void } | undefined = $state()
    /** What the person was typing before ↑ took over; `undefined` while not browsing history. */
    let draft: string | undefined
    let running = false
    let completing = false
    let tabTimer: ReturnType<typeof setTimeout> | undefined
    let lastAnnounced = ''

    const parsed: ParsedLine = $derived(
        parseCommandLine(
            text,
            (query) => findCommandForLine(query, paletteConditionHolds),
            (query) => suggestCommandForLine(query, paletteConditionHolds),
        ),
    )
    const hint = $derived(hintFor({ parsed, submitted, options }))
    const terminalShortcut = $derived(getFirstShortcutReactive('file.openTerminalHere'))
    const hintText = $derived(textFor(hint))
    const prompt = $derived(`${promptPath(getFocusedPanePath(), home)}>`)

    function textFor(h: CommandLineHint): string {
        switch (h.kind) {
            case 'none':
                return ''
            case 'runs':
                return tString('fileExplorer.commandLine.hint.runs', { label: h.label })
            case 'suggest':
                return tString('fileExplorer.commandLine.hint.suggest', { label: h.label })
            case 'shell':
                return terminalShortcut
                    ? tString('fileExplorer.commandLine.hint.shell', { shortcut: terminalShortcut })
                    : tString('fileExplorer.commandLine.hint.shellNoShortcut')
            case 'unknown':
                return tString('fileExplorer.commandLine.hint.unknown')
            case 'options':
                return h.text
        }
    }

    // The visible hint changes per keystroke; a screen reader hears it once typing pauses, and only when it
    // says something new. The input's `aria-describedby` points at the visible hint for a re-read.
    const announceHint = createDebounce(() => {
        if (hintText === '' || hintText === lastAnnounced) return
        lastAnnounced = hintText
        announcer?.announce(hintText)
    }, ANNOUNCE_DELAY_MS)
    $effect(() => {
        dependOn(hintText)
        announceHint.call()
    })

    // Every open (a second ⌘L too) puts the caret back in the line.
    $effect(() => {
        dependOn(getCommandLineFocusRequest())
        void tick().then(() => inputElement?.focus())
    })

    onMount(() => {
        void commandLineHistoryReady()
        homeDir()
            .then((path) => {
                home = path
            })
            .catch((error: unknown) => {
                log.debug('No home folder for the prompt: {error}', { error })
            })
        return () => {
            clearTimeout(tabTimer)
            announceHint.cancel()
            setCommandLineFocused(false)
        }
    })

    /** Puts history text in the line: the walk goes on from here. */
    function showHistoryText(next: string): void {
        text = next
        options = []
        submitted = false
    }

    /** An edit that isn't typing (a completion, an accepted suggestion) is new text: it ends any history walk. */
    function editText(next: string): void {
        showHistoryText(next)
        draft = undefined
        getCommandLineHistory().resetCursor()
    }

    function handleInput(): void {
        options = []
        submitted = false
        draft = undefined
        getCommandLineHistory().resetCursor()
    }

    function showOlder(): void {
        const older = getCommandLineHistory().older()
        if (older === undefined) return
        draft ??= text
        showHistoryText(older)
    }

    function showNewer(): void {
        if (draft === undefined) return
        const newer = getCommandLineHistory().newer()
        if (newer !== undefined) {
            showHistoryText(newer)
            return
        }
        showHistoryText(draft)
        draft = undefined
    }

    function isCdLine(line: string): boolean {
        return /^cd(\s|$)/i.test(line.trimStart())
    }

    function handleTab(): void {
        if (isCdLine(text)) {
            scheduleCompletion(text)
            return
        }
        if (parsed.kind === 'refused' && parsed.suggestion) editText(acceptSuggestion(parsed.suggestion))
    }

    /**
     * One completion at a time, for the text Tab was pressed on: a hung mount can't pile up backend
     * lookups, and typing after the Tab cancels it.
     */
    function scheduleCompletion(requested: string): void {
        if (completing) return
        clearTimeout(tabTimer)
        tabTimer = setTimeout(() => {
            if (text === requested) void complete(requested)
        }, TAB_DEBOUNCE_MS)
    }

    async function complete(requested: string): Promise<void> {
        completing = true
        try {
            const result = await completeCd(requested.trimStart(), getFocusedPanePath(), completeGoToPath)
            // Typing moved on while the backend looked: its answer is for a line that's gone.
            if (text !== requested) return
            editText(result.text)
            options = result.options.length > 1 ? result.options : []
        } catch (error) {
            log.warn("Couldn't complete the cd path: {error}", { error })
        } finally {
            completing = false
        }
    }

    async function submit(): Promise<void> {
        if (running) return
        const line = parsed
        submitted = true
        if (line.kind !== 'cd' && line.kind !== 'command') return
        running = true
        try {
            const outcome = await runCommandLine(line, {
                goToPath,
                explorer,
                // Close first, so focus is home before the command opens its dialog or moves it.
                execute: (commandId) => {
                    closeCommandLine()
                    return onExecute(commandId as CommandId)
                },
            })
            if (outcome !== 'done') return
            const entry = historyTextFor(line)
            if (entry !== undefined) getCommandLineHistory().push(entry)
            closeCommandLine()
        } catch (error) {
            log.warn("Couldn't run the command line: {error}", { error })
        } finally {
            running = false
        }
    }

    /**
     * Whether a modifier combo stays in the input (native text editing only). It goes on to the app only
     * when its command may run over a dialog: app-wide ones (Settings, zoom) and the text-editing family
     * (cut, copy, paste, select all), whose handlers edit the text. Everything else, ⌘⌫ (Move to Trash in
     * the panes, "delete to line start" here) first, stays put. The page's dialog gate counts the focused
     * bar as in the way, which stops the same commands arriving as native-menu accelerators.
     */
    function keepsInInput(e: KeyboardEvent): boolean {
        const commandId = lookupCommand(formatKeyCombo(e))
        return commandId === undefined || whileDialogOpenFor(commandId).runs === 'never'
    }

    function handleKeyDown(e: KeyboardEvent): void {
        if (eventMatchesCommand(e, 'pane.commandLine')) {
            claimKey(e)
            closeCommandLine()
            return
        }
        if (e.metaKey || e.ctrlKey || e.altKey) {
            if (keepsInInput(e)) e.stopPropagation()
            return
        }
        switch (e.key) {
            case 'Escape':
                claimKey(e)
                closeCommandLine()
                return
            case 'Enter':
                claimKey(e)
                void submit()
                return
            case 'Tab':
                if (e.shiftKey) return
                claimKey(e)
                handleTab()
                return
            case 'ArrowUp':
                claimKey(e)
                showOlder()
                return
            case 'ArrowDown':
                claimKey(e)
                showNewer()
                return
        }
    }
</script>

<div
    class="command-line"
    onfocusin={() => {
        setCommandLineFocused(true)
    }}
    onfocusout={(e: FocusEvent) => {
        if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null)) setCommandLineFocused(false)
    }}
>
    <div class="hint" id={HINT_ID}>{hintText}</div>
    <div class="row">
        <span class="prompt">{prompt}</span>
        <TextInput
            bind:inputElement
            bind:value={text}
            oninput={handleInput}
            onkeydown={handleKeyDown}
            variant="chromeless"
            mono
            ariaLabel={tString('fileExplorer.commandLine.ariaLabel')}
            aria-describedby={HINT_ID}
            placeholder={tString('fileExplorer.commandLine.placeholder')}
            spellcheck={false}
            autocomplete="off"
            autocapitalize="off"
            containerStyle="flex: 1; min-width: 0"
        />
    </div>
    <LiveAnnouncer bind:this={announcer} />
</div>

<style>
    .command-line {
        display: flex;
        flex-direction: column;
        flex-shrink: 0;
        padding: var(--spacing-xs) var(--spacing-sm);
        border-top: 1px solid var(--color-border-subtle);
        background: var(--color-bg-secondary);
    }

    .hint {
        min-height: 1lh;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        font-size: var(--font-size-sm);
        color: var(--color-text-secondary);
    }

    .row {
        display: flex;
        align-items: center;
        gap: var(--spacing-xs);
    }

    .prompt {
        flex-shrink: 1;
        min-width: 0;
        max-width: 40%;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        font-family: var(--font-mono);
        color: var(--color-text-secondary);
    }
</style>
