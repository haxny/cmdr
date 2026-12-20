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
    import { goToPathReporting } from '#lib/go-to-path/go-to-path.js'
    import { completeGoToPath } from '#lib/tauri-commands/index.js'
    import { paletteConditionHolds } from '#lib/command-palette/palette-conditions.js'
    import { getFocusedPanePath, getFocusedPaneVolumeId } from '#lib/file-explorer/pane/focused-pane-reads.js'
    import { capabilitiesForPane, type VolumeKind } from '#lib/file-explorer/pane/volume/volume-capabilities.js'
    import { focusHome } from '#lib/ui/focus-restore.js'
    // eslint-disable-next-line cmdr/no-raw-shortcut-text -- The shell hint's key is a `{shortcut}` param in 13 locales' copy, so a ShortcutChip needs the message re-translated first (docs/guides/i18n-translation.md). Live keys only, with the keyless `shellNoShortcut` sibling, as the rule asks.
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
    import { hintFor, type CommandLineHint, type CommandLineNotice } from './command-line-hint'
    import {
        closeCommandLine,
        commandLineHistoryReady,
        getCommandLineFocusRequest,
        getCommandLineGeneration,
        getCommandLineHistory,
        promptPath,
        setCommandLineFocused,
    } from './command-line-state.svelte'

    /** Tab waits this long before asking the backend, so a burst of Tabs costs one lookup on a slow mount. */
    const TAB_DEBOUNCE_MS = 150
    /** How long typing must pause before a changed hint is said, so a word typed is one message. */
    const ANNOUNCE_DELAY_MS = 500
    /** WebKit's keyCode for a keydown an input method is processing (`isComposing` can lag on the first key). */
    const IME_PROCESS_KEY_CODE = 229
    const HINT_ID = 'command-line-hint'
    /**
     * Pane kinds whose folders are on this Mac, so the backend's local `read_dir` sees what the pane shows.
     * A mounted SMB share is a real mount; servers, phones, buckets, and archive insides aren't.
     */
    const LOCAL_FOLDER_KINDS: ReadonlySet<VolumeKind> = new Set(['local', 'smb'])
    /** Running this from the line would only reopen the line it came from. */
    const OPEN_COMMAND_LINE: CommandId = 'pane.commandLine'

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
    let notice = $state<CommandLineNotice | undefined>()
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
    const hint = $derived(hintFor({ parsed, submitted, options, notice }))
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
            case 'notice':
                return noticeText(h.notice)
        }
    }

    function noticeText(n: CommandLineNotice): string {
        switch (n) {
            case 'commandRefused':
                return tString('fileExplorer.commandLine.hint.commandRefused')
            case 'cdFailed':
                return tString('fileExplorer.commandLine.hint.cdFailed')
            case 'notLocal':
                return tString('fileExplorer.commandLine.hint.notLocal')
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
        notice = undefined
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
        notice = undefined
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
        return /^cd(\s|$|[./~])/i.test(line.trimStart())
    }

    /** The backend completes from this Mac's disk, so only a pane on it gets candidates. */
    function completesOnFocusedPane(): boolean {
        return LOCAL_FOLDER_KINDS.has(capabilitiesForPane(getFocusedPaneVolumeId(), getFocusedPanePath()).kind)
    }

    function handleTab(): void {
        if (isCdLine(text)) {
            if (completesOnFocusedPane()) scheduleCompletion(text)
            else notice = 'notLocal'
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
        notice = undefined
        if (line.kind !== 'cd' && line.kind !== 'command') return
        if (line.kind === 'command' && line.commandId === OPEN_COMMAND_LINE) return
        const opening = getCommandLineGeneration()
        running = true
        try {
            const outcome = await runCommandLine(line, {
                goToPath: async (target, input) => (await goToPathReporting(target, input)).navigated,
                explorer,
                execute: (commandId) => runCommand(commandId as CommandId),
            })
            // A slow run that lands after Esc and a new ⌘L belongs to a line that's gone.
            if (opening !== getCommandLineGeneration()) return
            if (outcome !== 'done') {
                notice = line.kind === 'cd' ? 'cdFailed' : 'commandRefused'
                inputElement?.focus()
                return
            }
            const entry = historyTextFor(line)
            if (entry !== undefined) getCommandLineHistory().push(entry)
            closeCommandLine(opening)
        } catch (error) {
            log.warn("Couldn't run the command line: {error}", { error })
            // A throw (a rejected IPC) is a refusal the person should see, for this opening only.
            if (opening === getCommandLineGeneration()) {
                notice = line.kind === 'cd' ? 'cdFailed' : 'commandRefused'
                inputElement?.focus()
            }
        } finally {
            running = false
        }
    }

    /**
     * Runs a command with focus on the pane, not in the line: the dialog gate counts a focused line as in
     * the way, and a dialog the command opens must remember the pane as where focus goes back. The line
     * stays open until the command ran, so a refusal keeps its text.
     */
    function runCommand(commandId: CommandId): Promise<boolean> {
        focusHome()
        return onExecute(commandId)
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
        // An input method composing a candidate owns Enter, Esc, Tab, and the arrows.
        // eslint-disable-next-line @typescript-eslint/no-deprecated -- WebKit sends the key that starts a composition with isComposing false and keyCode 229; no other field says so
        if (e.isComposing || e.keyCode === IME_PROCESS_KEY_CODE) return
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
        // Bare keys too (F5, F8, Delete): typing keys never dispatch from an input, but F-keys do.
        if (keepsInInput(e)) e.stopPropagation()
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
        /* The same band as the readout above and the function-key bar below: their inset, their size,
           their system font (the typed text and the prompt stay mono, below). */
        padding: var(--spacing-sm) var(--spacing-md);
        border-top: 1px solid var(--color-border-subtle);
        background: var(--color-bg-secondary);
        font-family: var(--font-system), sans-serif;
        font-size: calc(var(--font-size-sm) * 0.95); /* allowed-typography: the command line's input is sized just under the body size on purpose */
    }

    .hint {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        color: var(--color-text-secondary);
    }

    /* No hint, no row: an empty line would make the whole band a line taller than its neighbours. The element
       stays in the tree, since the input's aria-describedby names it. */
    .hint:empty {
        display: none;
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
