import type { HTMLAttributes } from 'svelte/elements'

/**
 * Tag values and patterns are names, titles, and regexes, not prose: WebKit's macOS "capitalise words
 * automatically", autocorrect, spellcheck, and inline word prediction would rewrite them while the user types.
 * Spread onto every free-text field that takes tag text or a pattern.
 */
export const PLAIN_TEXT_ATTRS = {
  autocapitalize: 'off',
  autocorrect: 'off',
  spellcheck: false,
  // The string, so the attribute renders as `="false"` rather than dropping out.
  writingsuggestions: 'false',
} as const satisfies HTMLAttributes<HTMLElement>
