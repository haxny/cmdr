/**
 * What a pane does when the user opens an entry: Enter, ⌘↓, a double-click, or
 * a choice from the Enter-behavior popup. One decision chain, in order:
 *
 * 1. `redirectToPath` (a backend-marked virtual entry: git worktree / submodule
 *    working dirs) browses to the target instead of the entry's own path;
 * 2. the archive / bundle Enter policy (`browse` / `open` / `ask`), skipped once
 *    the PANE itself is inside an archive;
 * 3. a directory or archive file browses in place;
 * 4. a file inside an archive goes to the viewer (its inner path doesn't exist
 *    on disk, so the OS open would be a silent no-op);
 * 5. anything else goes to its default app, with a short "Opening…" toast
 *    (`opening-toast.ts`).
 *
 * On a search-results pane every arm that would browse or launch instead LEAVES
 * the snapshot volume first: `resolveLocationOrToast` resolves the row's real
 * volume, and the parent's `navigate()` switches to it. Skipping that leaves the
 * pane on `search-results://` with a real path, which renders as "Search results
 * no longer available".
 */

import { openFile, openFileWithApp } from '#lib/tauri-commands/index.js'
import type { FileEntry } from '../types'
import type { Location } from '#lib/tauri-commands/index.js'
import { getSetting } from '#lib/settings/index.js'
import { basenameOf, type CanonicalPath } from '#lib/path/canonical.js'
import { pathCrossesArchiveBoundary, pathInsideArchive } from './archive-paths'
import { resolveEnterPolicy, enterBehaviorFromSettings } from './archive-enter-policy'
import { openFileViewer } from '#lib/file-viewer/open-viewer.js'
import { resolveLocationOrToast } from '../navigation/navigate-and-select'
import type { LoadDirectoryArgs } from './types'
import { announceOpening } from './opening-toast'
import { ruleFor } from './open-rules'
import { openRulesNow } from './open-rules-setting'
import { addToast } from '#lib/ui/toast/index.js'
import { tString } from '#lib/intl/messages.svelte.js'

/** Extensions whose "pinned app is gone" toast already showed this session. */
const missingAppToastShown = new Set<string>()

export interface EntryActivationDeps {
  getCurrentPath: () => string
  setCurrentPath: (path: string) => void
  /** `currentPath` with `~` expanded, for the folder-we-came-from lookup. */
  getCanonicalPath: () => CanonicalPath | null
  /** The pane's DRIVE volume id (an archive pane keeps its parent drive's id). */
  getVolumeId: () => string
  getIsSearchResultsView: () => boolean
  loadDirectory: (args: LoadDirectoryArgs) => Promise<void> | void
  /** Show the Browse | Open | Configure popup for an entry set to Ask. */
  openEnterMenu: (entry: FileEntry) => void
  /** Bubble a resolved location so the parent's `navigate()` switches volumes. */
  onGoToLocation: (location: Location) => void
}

export interface EntryActivation {
  /** Open an entry: the full decision chain above. */
  handleNavigate: (entry: FileEntry) => Promise<void>
  /** Step into a folder / archive / bundle. Also the popup's Browse choice. */
  browseIntoEntry: (entry: FileEntry) => Promise<void>
  /** Hand an entry to its default app. Also the popup's Open choice. */
  openEntryExternally: (entry: FileEntry) => Promise<void>
}

export function createEntryActivation(deps: EntryActivationDeps): EntryActivation {
  /**
   * Step into a folder / archive / bundle: commit the path and load its listing.
   * When going up (`..`), remember the folder we came from so it lands selected.
   */
  async function browseIntoEntry(entry: FileEntry): Promise<void> {
    const isGoingUp = entry.name === '..'
    const canonical = deps.getCanonicalPath()
    // The `..` row carries the PARENT of the current path, which `FilePane` can
    // only work out once the pane's path canonicalizes. Until it does the row
    // falls back to the empty path, and the empty path is how the backend spells
    // "this volume's root" — so navigating it would silently leap the whole way
    // up instead of one level. Going nowhere is the honest answer, and it matches
    // what Backspace does in the same state (`listing-loader.ts`).
    if (isGoingUp && !entry.path) return
    const currentFolderName = isGoingUp && canonical ? basenameOf(canonical) : undefined
    deps.setCurrentPath(entry.path)
    // Note: onPathChange is called in the listing-complete handler after a successful load.
    await deps.loadDirectory({ path: entry.path, selectName: currentFolderName })
  }

  function tellPinnedAppIsGone(entry: FileEntry, extension: string, appName: string): void {
    if (missingAppToastShown.has(extension)) return
    missingAppToastShown.add(extension)
    addToast(tString('fileExplorer.openRules.appMissing', { appName, fileName: entry.name }), {
      id: `open-rule-app-missing-${extension}`,
      dismissal: 'transient',
      timeoutMs: 8000,
    })
  }

  /**
   * Hand an entry to its app: the one pinned by an open rule for its extension
   * (read live, so a change applies at once), else the default via LaunchServices:
   * a `.zip` opens in the OS archive tool, a `.app`/`.bundle` launches, any other
   * file opens normally. A rule wins over LaunchServices; if nothing launched for
   * it (not opened, or the IPC threw), fall back to the plain open so Enter is never a silent no-op.
   */
  async function openEntryExternally(entry: FileEntry): Promise<void> {
    // Side by side with the launch, never in front of it: the toast is the
    // feedback a slow share otherwise lacks.
    void announceOpening(entry)
    try {
      const rule = entry.isDirectory ? null : ruleFor(entry.name, openRulesNow())
      if (rule) {
        let outcome: Awaited<ReturnType<typeof openFileWithApp>>
        try {
          outcome = await openFileWithApp(entry.path, rule.appChoice)
        } catch {
          // The IPC itself failed: nothing launched, so the plain open is safe.
          await openFile(entry.path)
          return
        }
        // `timedOut` means the launch may still land, so a second opener would double-open the file.
        if (outcome === 'notOpened') {
          await openFile(entry.path)
        } else if (typeof outcome === 'object') {
          tellPinnedAppIsGone(entry, rule.extension, outcome.appMissingOpenedDefault.appLabel)
        }
        return
      }
      await openFile(entry.path)
    } catch {
      // Silently fail - file open errors are expected sometimes
    }
  }

  /**
   * Leave the search-results pane for a real entry: resolve `realPath` to a
   * `Location` (volume id + path), then bubble it via `onGoToLocation` so
   * `navigate()` switches to the real volume before loading the path. An
   * unresolvable path (its drive is gone) shows the shared friendly toast rather
   * than navigating to the wrong volume.
   */
  async function goToRealEntry(realPath: string): Promise<void> {
    const location = await resolveLocationOrToast(realPath)
    if (!location) return
    deps.onGoToLocation(location)
  }

  async function handleNavigate(entry: FileEntry): Promise<void> {
    // `redirectToPath` is set by the backend on virtual entries that
    // should open elsewhere (worktree and submodule working dirs).
    if (entry.redirectToPath) {
      if (deps.getIsSearchResultsView()) {
        await goToRealEntry(entry.redirectToPath)
        return
      }
      deps.setCurrentPath(entry.redirectToPath)
      await deps.loadDirectory({ path: entry.redirectToPath })
      return
    }
    // Enter-behavior policy for archives (`.zip`), OOXML documents (`.docx`), and
    // macOS bundles (`.app` etc.). Gate on the PANE's path, not the entry's, and
    // with the WIDE check: a pane sitting AT `/a/foo.zip` is already showing the
    // archive's contents, so the policy has had its say and the entries below are
    // inner items, which keep the viewer interim below. Gating on the entry
    // instead would skip the very archive we want the popup for. `browse` falls
    // through to the folder-browse arm; `open` launches; `ask` shows the
    // Browse | Open | Configure popup.
    if (!pathCrossesArchiveBoundary(deps.getCurrentPath())) {
      const action = resolveEnterPolicy(entry, enterBehaviorFromSettings(getSetting))
      if (action) {
        // From search results, opening any real entry must switch to its real
        // volume first (no popup on the snapshot pane — mirrors the arms below).
        if (deps.getIsSearchResultsView()) {
          await goToRealEntry(entry.path)
          return
        }
        if (action === 'ask') {
          deps.openEnterMenu(entry)
          return
        }
        if (action === 'open') {
          await openEntryExternally(entry)
          return
        }
        // action === 'browse': fall through to the folder-browse arm.
      }
    }
    // An archive file (`.zip`) browses like a folder: Enter navigates INTO it,
    // same-volume in-place (the tab keeps the parent-drive id; the backend
    // `resolve` routes the `…/foo.zip/…` path to the read-only ArchiveVolume).
    // `isDirectory` stays false on an archive, so it's an explicit second arm.
    if (entry.isDirectory || entry.isArchive) {
      // Same as the redirect branch: a real directory opened from the
      // search-results rows switches to its real volume first.
      if (deps.getIsSearchResultsView()) {
        await goToRealEntry(entry.path)
        return
      }
      await browseIntoEntry(entry)
    } else if (pathInsideArchive(entry.path)) {
      // The NARROW check: only a path with a real inner part is unopenable. An
      // archive FILE reaching here would be openable, though it never does — the
      // `isArchive` arm above catches it first.
      // A file INSIDE an archive can't be opened by the OS default app: the
      // inner path doesn't exist on disk, so `openFile` is a silent no-op.
      // Route to the viewer (bounded temp-extract, same as F3) — the honest
      // interim until extract-then-launch lands, which needs its own
      // extract-and-persist lifecycle (`crates/cmdr-archive/DETAILS.md` §
      // "Left for later").
      // Pass the pane's DRIVE volume id (an archive pane keeps its parent
      // drive's id) so a remote-hosted zip previews through that volume.
      void openFileViewer(entry.path, deps.getVolumeId())
    } else {
      await openEntryExternally(entry)
    }
  }

  return { handleNavigate, browseIntoEntry, openEntryExternally }
}
