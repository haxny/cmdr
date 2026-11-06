/**
 * Open rules: "always open this file type in that app". The setting
 * `behavior.fileAssociations` maps a lowercased extension (no dot, `tar.gz` for
 * a compound one) to an app choice (a bundle id or an absolute `.app` path, the
 * same format as `behavior.textEditorApp`).
 */

export interface OpenRule {
  extension: string
  appChoice: string
}

/**
 * The rule that applies to a file name: the longest matching suffix wins, so
 * `a.tar.gz` prefers a `tar.gz` rule over a `gz` one. A leading dot is part of
 * the name, not an extension (`.zshrc` has none), and so is a name without a dot.
 */
export function ruleFor(fileName: string, rules: Readonly<Record<string, string>>): OpenRule | null {
  const lower = fileName.toLowerCase()
  // Skip the first character so a leading dot never starts a suffix.
  let dot = lower.indexOf('.', 1)
  while (dot !== -1 && dot < lower.length - 1) {
    const extension = lower.slice(dot + 1)
    const appChoice = Object.hasOwn(rules, extension) ? rules[extension] : undefined
    if (appChoice) return { extension, appChoice }
    dot = lower.indexOf('.', dot + 1)
  }
  return null
}

/** Clean user input into a rule key: trimmed, no leading dots, lowercase. `null` when unusable. */
export function normalizeExtension(input: string): string | null {
  const cleaned = input.trim().replace(/^\.+/, '').toLowerCase()
  if (cleaned === '' || cleaned.includes('/') || /\s/.test(cleaned)) return null
  return cleaned
}

/**
 * The app choice stored for a file name's LAST extension, the one the file context menu's
 * "Always open .{ext} files with" names (Rust's `extension_cache_key`). Unlike
 * {@link ruleFor}, a compound `tar.gz` rule doesn't count here: it stays Settings-only.
 */
export function lastExtensionRuleApp(fileName: string, rules: Readonly<Record<string, string>>): string | null {
  const dot = fileName.lastIndexOf('.')
  if (dot <= 0 || dot === fileName.length - 1) return null
  const extension = fileName.slice(dot + 1).toLowerCase()
  const appChoice = Object.hasOwn(rules, extension) ? rules[extension] : undefined
  return appChoice ? appChoice : null
}

/** `rules` with `extension` set to `appChoice`, or without it for `null`. Always a new object. */
export function withRule(
  rules: Readonly<Record<string, string>>,
  extension: string,
  appChoice: string | null,
): Record<string, string> {
  if (appChoice !== null) return { ...rules, [extension]: appChoice }
  return Object.fromEntries(Object.entries(rules).filter(([key]) => key !== extension))
}
