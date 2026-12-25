<script lang="ts">
    /**
     * The Tags window's content: two panes like the main window's file panes, Album (the tags the files share, then
     * the cover) | Tracks (selected like files; the tools work on the selection), a one-line status, and the
     * function-key bar (`TagsFunctionKeyBar`). Every tool and the write open in a dialog over the panes
     * (`TagToolDialogs`, `WriteDialog`), so nothing ever pushes or resizes the panes. `runCommand` runs a `Tags window`
     * command, from the bar or from the window's keydown (`TagsWindow.svelte`). Tab switches the panes
     * (`tags-panes.svelte.ts`). ⌘X / ⌘C / ⌘V from the native menu act on the field under the cursor (`clipboard`).
     * ⌘⏎ and ⌘S write at once and say in the status line how many files (`writeAtOnce`); ⇧⌘S opens the Write dialog,
     * the change list first. ⌘F filters the Tracks pane: with nothing selected, the tools and the Album pane then work
     * on the tracks it shows, named by path (`ToolScope` `shown`), never on hidden ones.
     * It opens the tag session when it mounts.
     */
    import { onDestroy, onMount, untrack } from 'svelte'
    import { tString } from '#lib/intl/messages.svelte.js'
    import { formatInteger } from '#lib/intl/number-format.js'
    import type { MessageKey } from '#lib/intl/keys.gen.js'
    import type { TagField, TagTool, TrackSort } from '#lib/ipc/bindings.js'
    import {
        chooseTagPlayer,
        openTagsInPlayer,
        tagPlayerChoices,
        type TagApplyReport,
        type TagEdit,
        type TagsClipboardAction,
    } from '#lib/tauri-commands/index.js'
    import { getSetting, setSetting } from '#lib/settings/index.js'
    import { tooltip } from '#lib/tooltip/tooltip.js'
    import Button from '#lib/ui/Button.svelte'
    import Icon from '#lib/ui/Icon.svelte'
    import Menu from '#lib/ui/Menu.svelte'
    import ModalDialog from '#lib/ui/ModalDialog.svelte'
    import { joinSentences } from '#lib/intl/sentence-join.js'
    import AlbumPane from './AlbumPane.svelte'
    import { followViewScope, scopedAlbumEdits } from './album-scope.svelte'
    import { fileNameOf } from './apply-outcome'
    import { createWriteNowStatus } from './write-now-status.svelte'
    import CoverPanel from './CoverPanel.svelte'
    import CoverViewer from './CoverViewer.svelte'
    import { COVER_ERROR_KEYS, type CoverShown } from './cover-choices'
    import { createTagsClipboard, cursorTracks, readablePathsOf } from './tags-clipboard'
    import TagsFunctionKeyBar from './TagsFunctionKeyBar.svelte'
    import TagToolDialogs from './TagToolDialogs.svelte'
    import TracksPane from './TracksPane.svelte'
    import WouldDropDialog from './WouldDropDialog.svelte'
    import WriteDialog from './WriteDialog.svelte'
    import type { RunScoped, TagToolId } from './tag-tools'
    import {
        createTagsKeyEcho,
        enabledTagsCommands,
        type TagsBarCommandId,
        type TagsCommandId,
        type TagsKeyRoad,
    } from './tags-function-keys'
    import { createTagsPanes, type TagsPaneId } from './tags-panes.svelte'
    import { dialogIsOpen, type TrackCell } from './typed-key'
    import { createTrackSelection, type ToolScope } from './track-selection.svelte'
    import { shownTrackIndices } from './track-filter'
    import PlayerBar from './PlayerBar.svelte'
    import { handToRename } from './switch-to-rename'
    import { createTrackPlayer } from './track-player.svelte'
    import { createTagPlayer } from './tag-player.svelte'
    import type { TagEditorState, TagStateError } from './tag-editor-state.svelte'
    import { createEditsComing } from './edits-coming'
    import { createTagProgress } from './tag-progress.svelte'

    interface Props {
        state: TagEditorState
        /** The files went back to Multi-Rename: the window has nothing left to do. */
        onHandedToRename?: () => void
        /** Show these files beside the other pane's (`CompareView`). */
        onCompare?: () => void
        /** The other side is being read for the compare view: what to say meanwhile. */
        compareStatus?: string | null
    }

    const { state: tags, onHandedToRename, onCompare, compareStatus = null }: Props = $props()

    /** The selected tracks; the tools work on these alone. Created once per mount, synced on every view change. */
    const selection = createTrackSelection()
    const allPaths = $derived(tags.view?.tracks.map((track) => track.path) ?? [])
    /** The Tracks filter's text (⌘F; `null` while closed) and the rows it shows (view indices; `null`: no filter). */
    let filter = $state<string | null>(null)
    const shown = $derived(shownTrackIndices(tags.view?.tracks ?? [], filter))
    /** Changes with the scoped tracks and the track list: a file-name preview is only good for the tracks it listed. */
    const scopeKey = $derived(JSON.stringify([[...selection.scoped].sort(), allPaths]))
    /** Tracks the filter hides (a cover still goes to them). */
    const hiddenByFilter = $derived(shown === null ? 0 : allPaths.length - shown.length)
    /** No track selected and the filter on: the tools and the Album pane work on the shown tracks. */
    const filtering = $derived(shown !== null && selection.count === 0)

    let selectionGone = $state(false)
    // Converges: `sync` writes only when the list of paths changed.
    $effect(() => {
        selection.sync(allPaths)
    })
    // The shown paths reach the selection per view, and at once on a filter change (no tick where the scope lags).
    const shownPathsOf = (rows: number[] | null): string[] | null => (rows === null ? null : rows.map((index) => allPaths[index]))
    $effect(() => {
        selection.setShown(shownPathsOf(shown))
    })
    const changeFilter = (text: string | null): void => {
        filter = text
        selection.setShown(shownPathsOf(shown))
    }

    // The Album pane sums up the selected tracks, else the shown ones (every track while neither narrows it).
    const viewScope = followViewScope({
        selected: () => selection.scoped,
        shownCount: () => tags.view?.scopeCount,
        settled: () => tags.settled(),
        setViewScope: (paths) => tags.setViewScope(paths),
    })

    // Selecting again answers the "no longer here" notice.
    $effect(() => {
        if (selection.count > 0) selectionGone = false
    })

    let albumPane = $state<{ focus: () => void; editAtCursor: () => void; settleEditor: () => boolean }>()
    let tracksPane = $state<{
        focus: () => void
        editAtCursor: (field?: TrackCell) => void
        playAtCursor: () => void
        activeField: () => TrackCell
        settleEditor: () => boolean
        openFilter: () => Promise<void>
    }>()
    /** One key press by both roads (keydown and the native menu's accelerator) acts once. */
    const isEcho = createTagsKeyEcho()
    const panes = createTagsPanes({
        focus: (pane) => {
            ;(pane === 'album' ? albumPane : tracksPane)?.focus()
        },
    })

    // The cursor stays on its track when a sort (or any reorder) moves it, instead of on the same row number.
    let listedPaths: string[] = []
    $effect(() => {
        const paths = allPaths
        const cursorPath = listedPaths.at(untrack(() => panes.tracksCursor))
        listedPaths = paths
        const moved = cursorPath === undefined ? -1 : paths.indexOf(cursorPath)
        if (moved >= 0 && moved !== untrack(() => panes.tracksCursor)) panes.tracksCursor = moved
    })

    // A filter that hides the cursor row moves the cursor to the next shown row (the last one when none follows).
    $effect(() => {
        const rows = shown
        const cursor = untrack(() => panes.tracksCursor)
        if (rows === null || rows.length === 0 || rows.includes(cursor)) return
        panes.tracksCursor = rows.find((index) => index > cursor) ?? rows[rows.length - 1]
    })

    // The window opens with the Album pane focused, as the main window opens with a file pane focused.
    let focusedOnce = false
    $effect(() => {
        if (focusedOnce || albumPane === undefined) return
        focusedOnce = true
        albumPane.focus()
    })

    /** ⌘A from the native menu (`TagsWindow`): every track, as in a file pane; the shown ones under a filter. */
    export function selectAllTracks(): void {
        selection.selectAll()
    }

    /** ⌘⇧A from the native menu (`TagsWindow`): no track selected. */
    export function deselectAllTracks(): void {
        selection.deselectAll()
    }

    /** Focus is inside one of the panes (not the tools bar, the cover, or Write): only then a pane draws as focused. */
    let inPanes = $state(false)

    onMount(() => {
        void tags.open()
    })

    /**
     * The tracks play here, one at a time. Closing the window unmounts this component: playback stops and its URL is
     * released.
     */
    const player = createTrackPlayer(tags.sessionId)
    const progress = createTagProgress(tags.sessionId)
    onMount(() => progress.listen())
    onDestroy(() => {
        player.stop()
    })

    /** Why the last Open in player failed (or fell back to the default app), when it did. */
    let playerError = $state<MessageKey | null>(null)

    /** The "Open in <app>" menu: the default app, the others, Choose…; a pick is remembered and opens. */
    const tagPlayer = createTagPlayer({
        choices: (chosen) => tagPlayerChoices(tags.sessionId, chosen),
        choose: () => chooseTagPlayer(),
        getPlayer: () => getSetting('multiRename.tagEditor.player'),
        setPlayer: (player) => { setSetting('multiRename.tagEditor.player', player) },
        open: openInPlayer,
    })
    // The apps are listed from the session's tracks, which exist once the tags are read: ask then, not at mount.
    const hasView = $derived(tags.view !== null)
    $effect(() => {
        if (hasView) untrack(() => void tagPlayer.load())
    })
    onDestroy(() => {
        tagPlayer.menu.destroy()
    })
    let playerMenuButton = $state<HTMLElement | undefined>()
    const openInLabel = $derived(
        tagPlayer.appName === null
            ? tString('multiRename.tags.play.openInPlayer')
            : tString('multiRename.tags.play.openInApp', { app: tagPlayer.appName }),
    )

    /**
     * Opens the selected tracks (every track when none is selected) in the remembered player: the app the user chose,
     * else each file in its default app. A chosen app that's gone opens the default and says so.
     */
    async function openInPlayer(): Promise<void> {
        playerError = null
        // Unreadable tracks are not the session's tracks for the backend (it refuses the call for one), so they never go.
        const readable = new Set(tags.view?.tracks.filter((track) => track.readError === null).map((track) => track.path))
        const res = await runScoped(async (scope) => {
            const paths = (scope ?? allPaths).filter((path) => readable.has(path))
            if (paths.length === 0) return 'nothingReadable' as const
            return await openTagsInPlayer(tags.sessionId, paths, getSetting('multiRename.tagEditor.player'))
        })
        if (res === undefined) return
        if (res === 'nothingReadable') {
            playerError = 'multiRename.tags.play.nothingReadable'
            return
        }
        if (res.ok) {
            if (res.value.fellBack) playerError = 'multiRename.tags.play.playerMissing'
            return
        }
        playerError =
            res.error.kind === 'playerUnavailable' ? 'multiRename.tags.play.playerUnavailable' : 'multiRename.tags.play.openFailed'
    }

    /** What a failed edit or cover pick says; a failure to read the tags at all is worded where there is no view. */
    function editErrorKey(error: TagStateError): MessageKey | null {
        switch (error.kind) {
            // The text tools' panels word these where the user typed them.
            case 'badRegex':
            case 'badMask':
            case 'badPattern':
                return null
            case 'undo':
            case 'noAppDataDir':
                return 'multiRename.tags.undoStoreUnavailable'
            default:
                return COVER_ERROR_KEYS[error.kind] ?? 'multiRename.tags.editFailed'
        }
    }

    /**
     * The field the user is on: the Album pane's cursor row while that pane is active, the Tracks pane's active cell
     * (#, Disc or Title) while that one is, none otherwise (focus on the cover, or out of the window). A tool takes it when it opens (Case, Replace,
     * Clear); the bar never takes focus, so a press on it keeps the pane.
     */
    const focusedField = $derived.by((): TagField | null => {
        if (panes.active === 'tracks') return tracksPane?.activeField() ?? 'title'
        if (panes.active !== 'album') return null
        const shared = tags.view?.shared ?? []
        return shared.at(Math.max(0, Math.min(panes.albumCursor, shared.length - 1)))?.field ?? null
    })

    function followFocus(target: EventTarget | null): void {
        const slot = target instanceof Element ? target.closest<HTMLElement>('[data-pane]') : null
        const inCover = target instanceof Element && target.closest('.cover-group') !== null
        inPanes = slot !== null && !inCover
        panes.noteFocus(inPanes && slot !== null ? (slot.dataset.pane as TagsPaneId) : null)
    }

    /**
     * A tool works on what the files hold now, so an edit a box just sent lands first, and on the selected tracks
     * alone (`null` for all). Resolves `undefined` without calling when the selected tracks are gone.
     */
    const runScoped: RunScoped = (call) => runScopedFrom(undefined, call)

    /**
     * «Change…» in a value list: the value `from` becomes `to` in `field`, on the files that hold it, in the scope Replace
     * works in. The Replace tool with the whole value as the search: one ordinary pending edit, undone with ⌘Z.
     */
    async function replaceValue({ field, from, to }: { field: TagField; from: string; to: string }): Promise<void> {
        await runScoped((scope) =>
            tags
                .textTool(
                    {
                        kind: 'replace',
                        fields: [field],
                        search: `^${from.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`,
                        // `$` is a group reference in a regex replacement: `$$` is a literal one.
                        replace: to.replaceAll('$', '$$$$'),
                        caseSensitive: true,
                        firstOnly: false,
                        regex: true,
                        stripTrailingDot: false,
                        padNumbers: null,
                    },
                    scope,
                )
                .then(() => true),
        )
    }

    /**
     * [`runScoped`] on `taken`, the scope read when the edit started (an Album box's commit), so a click that blurs
     * the box and changes the selection in the same event never redirects the value; `undefined` reads it now. A
     * selection that vanished meanwhile still refuses.
     */
    async function runScopedFrom<T>(
        taken: ToolScope | undefined,
        call: (scope: string[] | null) => Promise<T>,
    ): Promise<T | undefined> {
        await tags.settled()
        const live = selection.scope()
        const scope = taken === undefined || live.kind === 'gone' ? live : taken
        if (scope.kind === 'gone') {
            // The selected tracks are gone: never widen to every track. The next run takes them all.
            selection.clearGone()
            selectionGone = true
            return undefined
        }
        selectionGone = false
        if (scope.kind === 'shown' && scope.paths.length === 0) {
            // The filter shows nothing: never widen to every track.
            notice = 'multiRename.tags.filter.noneShown'
            return undefined
        }
        return await call(scope.kind === 'all' ? null : scope.paths)
    }

    async function runTool(tool: TagTool): Promise<void> {
        const discsBefore = discsOf()
        const ran = await runScoped((scope) => tags.tool(tool, scope).then(() => true))
        // A Disc tool that left every disc as it was (a flat book has no folders to tell discs apart) says so.
        const isDiscTool = tool.kind === 'discFromFolder' || tool.kind === 'discNumberOnly'
        if (ran === true && isDiscTool && tags.error === null && discsOf() === discsBefore) {
            notice = 'multiRename.tags.tools.discUnchanged'
        }
    }

    /** Every track's Disc as one string, to tell whether a tool changed any. */
    const discsOf = (): string => JSON.stringify(tags.view?.tracks.map((track) => track.disc) ?? [])

    /** The paths of the tracks whose tags were read: an edit can name only these. */
    const readablePaths = (): Set<string> => readablePathsOf(tags.view)

    /** An Album pane edit (typing, a pick, Clear, Delete, paste, cut): on the selected readable tracks, else all. */
    function editAlbum(edits: TagEdit[]): Promise<void> {
        return editComing(editAlbumNow(edits))
    }

    async function editAlbumNow(edits: TagEdit[]): Promise<void> {
        // Read before any await: the scope the pane showed when the edit started, not one a click changes after.
        const taken = selection.scope()
        const flushing = viewScope.flush() // The pane shows the scope an edit goes to before it goes.
        if (flushing !== null) await flushing
        await runScopedFrom(taken, (scope) => tags.edit(scopedAlbumEdits(edits, scope, readablePaths())))
    }

    /** Sets `field` to `values` on the selected tracks (the readable ones), or on every file when none is selected. */
    async function setFieldScoped(field: TagField, values: string[]): Promise<void> {
        await editAlbum([{ kind: 'setAll', field, values }])
    }

    /** Empties `field` on the selected tracks (the readable ones), or on every file when none is selected. */
    async function clearField(field: TagField): Promise<void> {
        await setFieldScoped(field, [])
    }

    /**
     * Delete / Backspace in a pane, with no confirmation: the Album pane (`path` null) empties the field in Clear's
     * scope; the Tracks pane empties it on the cursor row, or on every selected row when it is one (`cursorTracks`).
     */
    async function clearTarget(target: { field: TagField; path: string | null }): Promise<void> {
        if (target.path === null) {
            await clearField(target.field)
            return
        }
        const { field, path } = target
        const paths = cursorTracks(selection, tags.view, { path, index: allPaths.indexOf(path) })
        if (paths.length > 0) await tags.edit(paths.map((one) => ({ kind: 'setOne', path: one, field, values: [] })))
    }

    /** ⌘X / ⌘C / ⌘V from the native menu (`TagsWindow`): the field under the cursor (`tags-clipboard.ts`). */
    const clipboardNow = createTagsClipboard({
        tags,
        panes,
        activeTrackField: () => tracksPane?.activeField() ?? 'title',
        cursorShown: () => shown === null || shown.includes(panes.tracksCursor),
        selection,
        setFieldScoped,
        runScoped,
        clearTarget,
        hasDialog: () => hasDialog(),
        say: (key) => {
            notice = key
        },
    })
    export function clipboard(action: TagsClipboardAction): Promise<void> {
        return editComing(clipboardNow(action))
    }

    /** The tool dialog showing, with the field the user was on when it opened. */
    let tool = $state<{ id: TagToolId; field: TagField | null } | null>(null)
    /** The Write dialog showing: listing and writing (⌘⇧S), or undoing the last write (⌘Z). */
    let writeMode = $state<'write' | 'undo' | null>(null)
    /** The ⌘⏎ applies the Write dialog's list continues (`openReview`). */
    let reviewContinues: TagApplyReport[] = []
    /** The window was asked to close while a write ran: the Write dialog says to wait until it's done. */
    let closeWaits = $state(false)
    /** The cover opened large (`CoverViewer`), from a click on its thumbnail. */
    let viewing = $state<CoverShown | null>(null)
    /** A key's answer that has nowhere else to go ("There's no tag write to undo."); the next command clears it. */
    let notice = $state<MessageKey | null>(null)

    /** Album and clipboard edits on their way: ⌘⏎ and ⌘Z wait for them (`edits-coming.ts`). */
    const coming = createEditsComing()
    function editComing<T>(run: Promise<T>): Promise<T> {
        return coming.track(run)
    }
    const editsSent = (): Promise<boolean> => coming.sent()

    /** ⌘⏎ / ⌘S: the write at once and what the status line says of it (`write-now-status.svelte.ts`). */
    const writeNow = createWriteNowStatus({
        tags,
        stopPlayer: () => {
            player.stop()
        },
        openReview: (continuing) => {
            openReview(continuing)
        },
        say: (key) => {
            notice = key
        },
        editsSent,
    })
    onDestroy(() => {
        writeNow.destroy()
    })

    /** A dialog is over the panes: the cover section takes no paste or drop meanwhile. */
    const dialogOpen = $derived(tool !== null || writeMode !== null || viewing !== null || writeNow.dropChoice !== null || writeNow.failure !== null)

    /** The bar's commands that can act now (`enabledTagsCommands`). */
    const enabledCommands = $derived(enabledTagsCommands(tags.view))

    function openTool(id: TagToolId): void {
        tool = { id, field: focusedField }
    }

    /**
     * ⌘Z: the last pending edit at once; with none, the last write (asks first). The choice waits for the edits still
     * out, so a Delete just pressed is the edit ⌘Z takes back, never the write.
     */
    async function undoLast(): Promise<void> {
        if (!(await editsSent())) return
        await tags.settled()
        if (tags.view?.canUndoEdit === true) {
            if (await tags.undoEdit()) notice = 'multiRename.tags.undo.editUndone'
        } else if (tags.undoable === null) notice = 'multiRename.tags.undo.nothing'
        else writeMode = 'undo'
    }

    /** ⇧⌘Z: the last undone edit again. Nothing to redo says nothing. */
    async function redoLast(): Promise<void> {
        if (!(await editsSent())) return
        await tags.settled()
        if (tags.view?.canRedoEdit !== true) return
        if (await tags.redoEdit()) notice = 'multiRename.tags.undo.editRedone'
    }

    /** ⌘⇧S: the Write dialog, the change list first; `continuing`: the applies of a ⌘⏎ press it continues. */
    function openReview(continuing: TagApplyReport[] = []): void {
        reviewContinues = continuing
        writeMode = 'write'
    }

    /** ⌃M: the same files in Multi-Rename. Unwritten changes come first, since a rename would strand them. */
    async function toRename(): Promise<void> {
        if (tags.view?.dirty === true) {
            notice = 'multiRename.tags.toRename.writeFirst'
            openReview()
            return
        }
        if (await handToRename(tags.sessionId)) onHandedToRename?.()
        else notice = 'multiRename.tags.toRename.failed'
    }

    const COMMANDS: Record<TagsCommandId, () => void> = {
        'tags.editValue': () => {
            if (panes.active === 'tracks') tracksPane?.editAtCursor()
            else albumPane?.editAtCursor()
        },
        'tags.editNumber': () => tracksPane?.editAtCursor('track'),
        'tags.play': () => tracksPane?.playAtCursor(),
        'tags.openInPlayer': () => void openInPlayer(),
        'tags.replace': () => { openTool('replace') },
        'tags.case': () => { openTool('case') },
        'tags.format': () => { openTool('format') },
        'tags.cleanUp': () => { openTool('cleanUp') },
        'tags.fromName': () => { openTool('fromName') },
        'tags.number': () => { openTool('number') },
        'tags.clearField': () => { openTool('clearField') },
        'tags.removeExtras': () => { openTool('extras') },
        'tags.write': () => void writeNow.writeAtOnce(),
        'tags.review': () => { openReview() },
        'tags.undo': () => void undoLast(),
        'tags.redo': () => void redoLast(),
        'tags.filter': () => void tracksPane?.openFilter(),
        'tags.toRename': () => void toRename(),
    }

    /** Whether `id` can act on the tags as they are now. */
    function canRun(id: TagsCommandId): boolean {
        // A write on its way (seconds on a share): its answer may open a dialog, so nothing else opens one meanwhile.
        if (writeNow.writingNow || tags.writing) return id === 'tags.play' || id === 'tags.filter'
        if (id === 'tags.filter') return tags.view !== null
        if (id === 'tags.toRename') return tags.view !== null
        if (id === 'tags.undo' || id === 'tags.redo') return tags.view?.editable === true
        return enabledCommands.has(id)
    }

    /**
     * Runs a `Tags window` command: from the bar (no `road`), or from a key (`road`: the window's keydown, or the
     * native menu's accelerator, `TagsMenuKey`). A key that is the echo of the same press by the other road does
     * nothing. An open value box is settled first (its text sent, as a click away does); when its text can't be sent
     * the box keeps it with its hint and the command doesn't run. Returns whether it acted; a command that can't act
     * now (tags still being read, read-only, no extras, a dialog open) does nothing, and the status line or the
     * reading notice already says why.
     */
    export function runCommand(id: TagsCommandId, road?: TagsKeyRoad): boolean {
        if (hasDialog() || !canRun(id)) return false
        if (road !== undefined && isEcho(id, road)) return false
        const settled = (albumPane?.settleEditor() ?? true) && (tracksPane?.settleEditor() ?? true)
        if (!settled) return false
        notice = null
        COMMANDS[id]()
        return true
    }

    /** A tool, Write, a popover, or the "Open in" menu is open: it owns the keys (every road), and Esc closes it. */
    export function hasDialog(): boolean {
        return dialogOpen || dialogIsOpen() || tagPlayer.menu.isOpen
    }

    /**
     * The Write dialog closed. Its per-file report goes with it, so when files were left unwritten the status line
     * keeps saying so; Write lists their changes again.
     */
    function closeWrite(notWritten: number): void {
        writeMode = null
        reviewContinues = []
        closeWaits = false
        if (notWritten > 0) notice = 'multiRename.tags.write.someLeft'
    }

    /**
     * The window was asked to close while a write or an undo is on its way (`TagsWindow`'s discard guard): the Write
     * dialog, which shows it, says to wait; its outcome follows once it's done.
     */
    export function waitForWrite(): void {
        closeWaits = true
        if (writeMode === null) notice = 'multiRename.tags.window.closeWaits'
    }

    /** The Album heading's scope: the view's narrowed count, "(filtered)" when the filter narrows it; `null` for all. */
    function albumScope(scopeCount: number | null, total: number): { count: number; total: number; filtered: boolean } | null {
        if (filtering && shown?.length === 0) return { count: 0, total, filtered: true }
        return scopeCount === null ? null : { count: scopeCount, total, filtered: filtering }
    }

    async function listCandidates() {
        const res = await tags.coverCandidates()
        return res.ok ? res.value : null
    }
</script>

<div
    class="tags-content"
    onfocusin={(e) => { followFocus(e.target) }}
    onfocusout={(e) => { if (!(e.relatedTarget instanceof Node) || !e.currentTarget.contains(e.relatedTarget)) { inPanes = false; panes.noteFocus(null) } }}
>
    {#if tags.view === null}
        {#if tags.error !== null}
            <p class="opening" role="alert">
                {tString(tags.error.kind === 'readTimedOut' ? 'multiRename.tags.readTimedOut' : 'multiRename.tags.error')}
            </p>
        {:else}
            <p class="opening" role="status">{progress.text ?? tString('multiRename.tags.reading')}</p>
        {/if}
    {:else}
        {@const view = tags.view}
        <div class="panes">
            <div class="pane-slot album" data-pane="album">
                <AlbumPane
                    bind:this={albumPane}
                    rows={filtering && shown?.length === 0 ? [] : view.shared}
                    editable={view.editable}
                    badDates={view.badDates}
                    scope={albumScope(view.scopeCount, view.tracks.length)}
                    focused={inPanes && panes.active === 'album'}
                    cursor={panes.albumCursor}
                    onCursorChange={(index: number) => { panes.albumCursor = index }}
                    onEdit={(edits: TagEdit[]) => editAlbum(edits)}
                    onClear={(target: { field: TagField; path: string | null }) => void clearTarget(target)}
                    onSwitchPane={() => { panes.switchPane() }}
                    onReplaceValue={(change: { field: TagField; from: string; to: string }) => void replaceValue(change)}
                    isEcho={(id: TagsCommandId) => isEcho(id, 'keyboard')}
                    cover={coverGroup}
                />
            </div>
            <div class="divider" aria-hidden="true"></div>
            <div class="pane-slot tracks" data-pane="tracks">
                <TracksPane
                    bind:this={tracksPane}
                    tracks={view.tracks}
                    emptyReason={view.emptyReason}
                    editable={view.editable}
                    focused={inPanes && panes.active === 'tracks'}
                    cursor={panes.tracksCursor}
                    onCursorChange={(index: number) => { panes.tracksCursor = index }}
                    {selection}
                    playing={player.playing}
                    onPlay={(path: string) => void player.toggle(path)}
                    onEdit={(edits: TagEdit[]) => tags.edit(edits)}
                    onClear={(target: { field: TagField; path: string | null }) => void clearTarget(target)}
                    onSwitchPane={() => { panes.switchPane() }}
                    sort={view.sort}
                    onSort={(sort: TrackSort) => void tags.sortTracks(sort)}
                    isEcho={(id: TagsCommandId) => isEcho(id, 'keyboard')}
                    footer={tracksFooter}
                    {filter}
                    {shown}
                    onFilterChange={changeFilter}
                />
            </div>
        </div>
        {#if player.playing !== null}
            {@const track = view.tracks.find((row) => row.path === player.playing)}
            <PlayerBar
                fileName={track?.fileName ?? ''}
                position={player.position}
                duration={player.duration}
                readDurationMs={track?.durationMs ?? null}
                onSeek={(seconds: number) => { player.seek(seconds) }}
                onStop={() => { player.stop() }}
            />
        {/if}
        <div class="to-rename">
            {#if onCompare}
                <Button size="mini" disabled={compareStatus !== null} onclick={onCompare}>{tString('multiRename.tags.compare.open')}</Button>
            {/if}
            <Button size="mini" onclick={() => { runCommand('tags.toRename') }}>{tString('multiRename.tags.toRename.button')}</Button>
        </div>
        <!-- One line, always there, so a notice coming or going never moves the panes. -->
        <div class="status">
            <!-- eslint-disable @typescript-eslint/no-confusing-void-expression -- Svelte {@render} syntax -->
            {#if !view.editable}
                {@render line('multiRename.tags.readOnly', 'status')}
            {/if}
            {#if view.editable && view.damagedCovers > 0}
                {@render textLine(
                    tString('multiRename.tags.damagedCoversNotice', {
                        count: view.damagedCovers,
                        countText: formatInteger(view.damagedCovers),
                    }),
                    'status',
                )}
            {/if}
            {#if tags.error !== null}
                {@const errorKey = editErrorKey(tags.error)}
                {#if errorKey !== null}{@render line(errorKey, 'alert')}{/if}
            {/if}
            {#if player.failed}
                {@render line('multiRename.tags.play.failed', 'alert')}
            {/if}
            {#if playerError !== null}
                {@render line(playerError, 'alert')}
            {/if}
            {#if selectionGone}
                {@render line('multiRename.tags.selectionGone', 'status')}
            {/if}
            {#if notice !== null}
                {@render line(notice, 'status')}
            {/if}
            {#if compareStatus !== null}
                {@render textLine(compareStatus, 'status')}
            {/if}
            {#if view.drafts > 0}
                <div class="drafts">
                    {@render textLine(tString('multiRename.tags.drafts.offer', { count: formatInteger(view.drafts) }), 'alert')}
                    <Button size="mini" onclick={() => void tags.restoreDrafts()}>{tString('multiRename.tags.drafts.restore')}</Button>
                    <Button size="mini" onclick={() => void tags.discardDrafts()}>{tString('multiRename.tags.drafts.discard')}</Button>
                </div>
            {/if}
            {#if progress.text !== null}
                {@render textLine(progress.text, 'status')}
            {:else if writeNow.writingNow}
                {@render line('multiRename.tags.write.writing', 'status')}
            {:else if writeNow.shownSummary !== null}
                {@const shown = writeNow.shownSummary}
                {@render textLine(joinSentences(shown.parts.map((part) => tString(part.key, part.params))), shown.role)}
            {/if}
            <!-- eslint-enable @typescript-eslint/no-confusing-void-expression -->
        </div>
    {/if}
    <TagsFunctionKeyBar enabled={enabledCommands} playerName={tagPlayer.appName} onCommand={(id: TagsBarCommandId) => { runCommand(id) }} />
</div>

{#if tool !== null && tags.view !== null}
    <TagToolDialogs
        open={tool.id}
        field={tool.field}
        trackCount={tags.view.tracks.length}
        selectedCount={selection.count}
        shownCount={filtering ? (shown?.length ?? 0) : null}
        extras={tags.view.extras}
        state={tags}
        {runScoped}
        {scopeKey}
        onTool={(chosen: TagTool) => void runTool(chosen)}
        onClear={(field: TagField) => void clearField(field)}
        onClose={() => { tool = null }}
    />
{/if}
{#if viewing !== null && tags.view !== null}
    {@const shown = viewing}
    <CoverViewer
        choice={shown.choice}
        total={shown.total}
        loadImage={() => tags.coverImage(shown.choice.key)}
        editable={tags.view.editable}
        hidden={hiddenByFilter}
        onUseForAll={(key: string) => {
            viewing = null
            void tags.useCoverForAll(key)
        }}
        onClose={() => { viewing = null }}
    />
{/if}
{#if writeMode !== null}
    <WriteDialog {tags} mode={writeMode} {closeWaits} continuing={reviewContinues} onWriting={() => { player.stop() }} onClose={closeWrite} />
{/if}

{#if writeNow.dropChoice !== null}
    {@const choice = writeNow.dropChoice}
    <ModalDialog
        titleId="tag-write-now-title"
        containerStyle="width: 520px; max-width: 90vw"
        growDownward
        onclose={choice.answering ? undefined : () => { writeNow.skipDropped(choice) }}
    >
        {#snippet title()}{tString('multiRename.tags.dialog.write')}{/snippet}
        <WouldDropDialog
            rows={choice.reports.at(-1)?.wouldDrop ?? []}
            nameOf={(path: string) => tags.view?.tracks.find((track) => track.path === path)?.fileName ?? fileNameOf(path)}
            busy={choice.answering}
            onWriteAnyway={() => void writeNow.writeAnyway(choice)}
            onSkip={() => { writeNow.skipDropped(choice) }}
        />
    </ModalDialog>
{/if}

{#if writeNow.failure !== null && writeNow.dropChoice === null}
    <ModalDialog
        titleId="tag-write-failed-title"
        containerStyle="width: 520px; max-width: 90vw"
        growDownward
        onclose={() => { writeNow.dismissFailure() }}
    >
        {#snippet title()}{tString('multiRename.tags.writeFailed.title')}{/snippet}
        <div class="write-failed" role="alert">
            {#each writeNow.failure as part, index (index)}
                <p>{tString(part.key, part.params)}</p>
            {/each}
            <p>{tString('multiRename.tags.writeFailed.kept')}</p>
            <div class="write-failed-actions">
                <Button onclick={() => void writeNow.writeAtOnce()}>{tString('multiRename.tags.writeFailed.retry')}</Button>
                <Button onclick={() => { writeNow.dismissFailure(); openReview() }}>
                    {tString('multiRename.tags.writeFailed.show')}
                </Button>
                <Button variant="primary" onclick={() => { writeNow.dismissFailure() }}>
                    {tString('multiRename.tags.writeFailed.close')}
                </Button>
            </div>
        </div>
    </ModalDialog>
{/if}

{#snippet line(key: MessageKey, role: 'status' | 'alert')}
    <!-- eslint-disable-next-line @typescript-eslint/no-confusing-void-expression -- Svelte {@render} syntax -->
    {@render textLine(tString(key), role)}
{/snippet}

{#snippet textLine(text: string, role: 'status' | 'alert')}
    <p class="notice" {role} use:tooltip={{ text, overflowOnly: true }}>{text}</p>
{/snippet}

{#snippet coverGroup()}
    {#if tags.view !== null}
        <CoverPanel
            cover={tags.view.cover}
            editable={tags.view.editable && !dialogOpen}
            revision={tags.view}
            listChoices={() => tags.coverChoices()}
            loadThumbnail={(key: string) => tags.coverThumbnail(key)}
            {listCandidates}
            {hiddenByFilter}
            onView={(shown: CoverShown) => { viewing = shown }}
            onPick={(fileName: string) => void tags.coverFromFile(fileName)}
            onEdit={(edits: TagEdit[]) => tags.edit(edits)}
            onPaste={(data: Uint8Array) => void tags.coverFromBytes(data)}
            onDrop={(path: string) => void tags.coverFromPath(path)}
            onUseForAll={(key: string) => void tags.useCoverForAll(key)}
        />
    {/if}
{/snippet}

{#snippet tracksFooter()}
    <span class="open-in">
        <Button size="mini" onclick={() => void openInPlayer()}>{openInLabel}</Button>
        <span bind:this={playerMenuButton}>
            <Button
                size="mini"
                aria-label={tString('multiRename.tags.play.chooseApp')}
                aria-haspopup="menu"
                aria-expanded={tagPlayer.menu.isOpen}
                tooltipContent={tString('multiRename.tags.play.chooseApp')}
                onclick={() => { if (playerMenuButton) void tagPlayer.openMenu(playerMenuButton) }}
            >
                <Icon name="chevron-down" size={12} />
            </Button>
        </span>
    </span>
    <Menu menu={tagPlayer.menu} ariaLabel={tString('multiRename.tags.play.menu')} minWidth={200} />
{/snippet}

<style>
    .to-rename {
        display: flex;
        justify-content: flex-end;
        gap: var(--spacing-sm);
        padding: 0 var(--spacing-sm);
    }

    .open-in {
        display: inline-flex;
        gap: 1px;
    }

    /* Panes, status line, function-key bar: edge to edge, as in the main window. Only the panes flex. */
    .tags-content {
        display: flex;
        flex-direction: column;
        flex: 1;
        min-height: 0;
        padding-top: var(--spacing-sm);
        color: var(--color-text-primary);
    }

    .opening {
        flex: 1;
        margin: 0;
        padding: var(--spacing-sm) var(--spacing-md);
    }

    /* Album | Tracks, split like the main window's panes: a 1px divider in `--color-border` (`PaneResizer`). */
    .panes {
        display: flex;
        flex: 1;
        min-height: 0;
        border-top: 1px solid var(--color-border);
    }

    .pane-slot {
        display: flex;
        flex-direction: column;
        min-width: 0;
        min-height: 0;
    }

    .pane-slot.album {
        flex: 45 1 0;
    }

    .pane-slot.tracks {
        flex: 55 1 0;
    }

    .divider {
        width: 1px;
        flex-shrink: 0;
        background: var(--color-border);
    }

    /* A fixed line: its notices sit side by side and cut with a tooltip rather than wrap. */
    .drafts {
        display: flex;
        align-items: center;
        gap: var(--spacing-sm);
    }

    .status {
        display: flex;
        gap: var(--spacing-md);
        flex-shrink: 0;
        min-height: calc(var(--font-size-sm) * 2);
        align-items: center;
        padding: 0 var(--spacing-md);
        overflow: hidden;
        font-size: var(--font-size-sm); /* allowed-typography: Tags editor compact text, kept hand-rolled until it moves to .type-* classes */
    }

    .write-failed {
        display: flex;
        flex-direction: column;
        gap: var(--spacing-sm);
        padding: var(--spacing-sm);
        overflow-wrap: anywhere;
    }

    .write-failed p {
        margin: 0;
    }

    .write-failed-actions {
        display: flex;
        flex-wrap: wrap;
        gap: var(--spacing-xs);
    }

    .notice {
        min-width: 0;
        margin: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        color: var(--color-text-secondary);
    }
</style>
