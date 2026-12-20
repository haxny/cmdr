/**
 * Review Focus 1: a kept (committed) pattern survives a refresh of the same listing (a re-read, a file
 * added while committed) and goes with a new listing. FilePane wires this effect on its `listingId`;
 * a refresh re-reads the SAME listing id, so only a new id resets.
 */
import { describe, it, expect, vi } from 'vitest'
import { flushSync } from 'svelte'
import { resetQuickFilterOnNewListing } from './quick-filter-listing.svelte'

function setup() {
  const state = $state({ listingId: 'l1', loading: false })
  const onNewListing = vi.fn()
  const stop = $effect.root(() => {
    resetQuickFilterOnNewListing({
      getListingId: () => state.listingId,
      onNewListing,
    })
  })
  flushSync()
  onNewListing.mockClear() // the mount's own run
  return { state, onNewListing, stop }
}

describe('resetQuickFilterOnNewListing', () => {
  it('a refresh of the same listing keeps the pattern', () => {
    const { state, onNewListing, stop } = setup()
    state.loading = true
    flushSync()
    state.listingId = 'l1'
    state.loading = false
    flushSync()
    expect(onNewListing).not.toHaveBeenCalled()
    stop()
  })

  it('a new listing drops it', () => {
    const { state, onNewListing, stop } = setup()
    state.listingId = 'l2'
    flushSync()
    expect(onNewListing).toHaveBeenCalledOnce()
    stop()
  })
})
