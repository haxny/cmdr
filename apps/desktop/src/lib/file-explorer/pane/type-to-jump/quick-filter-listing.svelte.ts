/**
 * A quick-filter pattern belongs to its listing. A refresh re-reads the SAME listing (the id stays, a file
 * added while the pattern is kept arrives as a diff), so the pattern and its committed state survive it;
 * a new listing starts unfiltered. A share list is a listing too, so a new server's shares get a new id.
 */
import { untrack } from 'svelte'
import { dependOn } from '#lib/utils/reactivity.js'

export interface QuickFilterListingDeps {
  getListingId: () => string
  /** Drops the pattern and ends the ⌃S session. */
  onNewListing: () => void
}

/** Call from a component's setup: an effect that runs `onNewListing` when the listing changes. */
export function resetQuickFilterOnNewListing(deps: QuickFilterListingDeps): void {
  $effect(() => {
    dependOn(deps.getListingId())
    untrack(deps.onNewListing)
  })
}
