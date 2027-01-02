/** A part saved with the document: its name, and where it is kept when several have that name. */
export type PartName = { name: string; gallery?: string; category?: string }

/** The parts of a `quickPart.insert` answer without values, each one of several with one name apart. */
export function savedParts(saved: { parts?: string[]; sharedNames?: PartName[] } | null): PartName[] {
  const shared = saved?.sharedNames ?? []
  return [...(saved?.parts ?? []).filter((name) => !shared.some((part) => part.name === name)).map((name) => ({ name })), ...shared]
}
