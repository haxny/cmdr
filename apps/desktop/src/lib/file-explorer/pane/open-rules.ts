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
